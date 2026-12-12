BEGIN;

-- Keep the existing funding, hold and team checks in one writer. Old callers
-- can omit the index and still get the first vacancy. Selection takes place
-- under the existing event lock, before any inventory or ledger writes.
DO $migration$
DECLARE
  original text := pg_get_functiondef('app.add_event_ai_bot_seat(uuid,text,text,uuid)'::regprocedure);
  revised text;
BEGIN
  revised := replace(original, 'p_pool_id uuid DEFAULT NULL::uuid)',
    'p_pool_id uuid DEFAULT NULL::uuid, p_seat_index integer DEFAULT NULL::integer)');
  revised := replace(revised, 'WHERE NOT EXISTS (
    SELECT 1 FROM app.event_participant ep',
    'WHERE (p_seat_index IS NULL OR gs = p_seat_index) AND NOT EXISTS (
    SELECT 1 FROM app.event_participant ep');
  revised := replace(revised, '-- Host covers bot', $check$
  IF next_seat IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('seatIndex','That seat is no longer available.'));
  END IF;
  IF ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Table expired.'));
  END IF;
  IF ev.countdown_ends_at IS NOT NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','The table is starting.'));
  END IF;
  IF p_ai_tier = 'advanced' AND (app.read_my_ai_quota() #>> '{data,remainingToday}')::integer = 0 THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Daily Advanced Bot limit reached.'));
  END IF;

  -- Host covers bot$check$);
  IF position('p_seat_index integer' in revised) = 0 OR position('gs = p_seat_index' in revised) = 0
     OR position('IF next_seat IS NULL' in revised) = 0 OR position('FOR UPDATE' in revised) = 0 THEN
    RAISE EXCEPTION 'Unexpected add_event_ai_bot_seat definition';
  END IF;
  EXECUTE revised;
  DROP FUNCTION app.add_event_ai_bot_seat(uuid,text,text,uuid);
END $migration$;

-- Updating a tier never replaces a participant or rebooks a paid entry.
CREATE FUNCTION app.set_event_ai_bot_tier(p_event_id uuid, p_participant_id uuid, p_ai_tier text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  exhausted boolean;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
  END IF;
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor
     OR ev.lobby_expires_at <= clock_timestamp() OR NOT ev.allow_ai_bots OR ev.countdown_ends_at IS NOT NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Event lobby unavailable.'));
  END IF;
  IF p_ai_tier IS NULL OR p_ai_tier NOT IN ('normal','advanced') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Invalid bot tier.'));
  END IF;
  exhausted := coalesce((app.read_my_ai_quota() #>> '{data,remainingToday}')::integer = 0, false);
  IF exhausted AND p_ai_tier = 'advanced' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Daily Advanced Bot limit reached.'));
  END IF;
  IF NOT EXISTS (SELECT FROM app.event_participant WHERE id = p_participant_id
       AND event_id = ev.id AND controller_kind = 'ai' AND sponsor_account_id = actor AND NOT dropped) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('participant','Bot unavailable.'));
  END IF;
  -- A confirmed zero balance makes every Advanced seat ineligible together.
  UPDATE app.event_participant SET ai_tier = p_ai_tier
  WHERE event_id = ev.id AND controller_kind = 'ai' AND sponsor_account_id = actor AND NOT dropped
    AND (id = p_participant_id OR (exhausted AND ai_tier = 'advanced'));
  RETURN jsonb_build_object('status','success','data',
    jsonb_build_object('participantId',p_participant_id,'aiTier',p_ai_tier));
END $$;

REVOKE ALL ON FUNCTION app.add_event_ai_bot_seat(uuid,text,text,uuid,integer),
  app.set_event_ai_bot_tier(uuid,uuid,text) FROM PUBLIC, anon, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.add_event_ai_bot_seat(uuid,text,text,uuid,integer),
  app.set_event_ai_bot_tier(uuid,uuid,text) TO authenticated;
-- Check the existing admission policy before start_event consumes any holds.
-- Only start_room_match reserves usage, once per match.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker text := 'PERFORM app.consume_event_supply_reservations(p_event_id);';
BEGIN
  IF position(marker in source) = 0 THEN
    RAISE EXCEPTION 'Unexpected start_event definition';
  END IF;
  EXECUTE replace(source, marker, $guard$
  IF ev.tournament_structure = 'single_match' AND EXISTS (
    SELECT FROM app.ai_daily_quota_for_account(actor) policy
    CROSS JOIN LATERAL (
      SELECT count(*) AS seats FROM app.event_participant
      WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai' AND ai_tier = 'advanced'
    ) bots
    LEFT JOIN app.ai_usage_daily u ON u.account_id = actor
      AND u.usage_day = (clock_timestamp() AT TIME ZONE 'UTC')::date
    WHERE bots.seats > 0 AND (coalesce(u.used_matches,0) >= policy.daily_limit
      OR coalesce(u.used_advanced_seats,0) + bots.seats > policy.hard_cap)
  ) THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id;
    RETURN jsonb_build_object('status','fail','data',
      jsonb_build_object('aiQuota','Daily limit reached. Switch to Basic Bots to start.'));
  END IF;
  $guard$ || marker);
END $migration$;

-- Blind registration can expose occupancy without giving the client a list
-- of opponents' accounts, handles or other pods.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
  marker text := '''participants'', v_map';
BEGIN
  IF position(marker in source) = 0 THEN
    RAISE EXCEPTION 'Unexpected event handle response';
  END IF;
  EXECUTE replace(source, marker, $occupancy$
      'occupiedSeats', CASE WHEN v_is_blind THEN (
        SELECT jsonb_agg(ep.seat_index ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
      ) END,
      'allReady', CASE WHEN v_is_blind AND ev.state = 'lobby' AND ev.host_account_id = actor THEN NOT EXISTS (
        SELECT FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.controller_kind = 'human' AND NOT ep.is_ready
      ) END,
      'sponsoredBots', CASE WHEN v_is_blind AND ev.state = 'lobby' AND ev.host_account_id = actor THEN (
        SELECT jsonb_agg(jsonb_build_object('id',ep.id,'seat_index',ep.seat_index,
          'controller_kind','ai','ai_tier',ep.ai_tier) ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.controller_kind = 'ai' AND ep.sponsor_account_id = actor
      ) END,
      'ownPodSeats', CASE WHEN v_is_blind AND ev.state = 'drafting' THEN (
        SELECT jsonb_agg(ep.seat_index ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.pod_index = (SELECT mine.pod_index FROM app.event_participant mine
            WHERE mine.event_id = ev.id AND mine.account_id = actor AND NOT mine.dropped)
      ) END,
      'participants', v_map$occupancy$);
END $migration$;

COMMIT;
