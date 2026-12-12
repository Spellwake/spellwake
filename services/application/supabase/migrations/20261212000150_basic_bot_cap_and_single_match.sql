-- Enforce a silent Patreon-tiered daily hard cap on Basic Bot matches per hosting
-- account (35 Free/Rank 1, 50 Rank 2, 75 Rank 3, 120 Rank 4, 250 Rank 5+ Benefactor;
-- never disclosing the numeric cap on the wire) and enforce the single active match
-- per account invariant directly in Postgres.
BEGIN;

-- 1. Track daily Basic Bot matches privately alongside Advanced AI usage.
ALTER TABLE app.ai_usage_daily
  ADD COLUMN IF NOT EXISTS used_basic_matches integer NOT NULL DEFAULT 0
  CHECK (used_basic_matches BETWEEN 0 AND 250);

-- Private server-only Basic Bot daily cap scaled by Patreon tier (never returned on the wire).
CREATE OR REPLACE FUNCTION app.basic_ai_daily_cap_for_account(p_account uuid)
RETURNS integer
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  active_tier_id uuid;
  tier_rank bigint;
BEGIN
  IF p_account IS NULL THEN
    RETURN 35;
  END IF;
  active_tier_id := app.active_supporter_tier(p_account);
  IF active_tier_id IS NULL THEN
    RETURN 35;
  END IF;
  SELECT t.rank INTO tier_rank FROM app.supporter_tier t WHERE t.id = active_tier_id;
  IF tier_rank IS NULL OR tier_rank <= 1 THEN
    RETURN 35;
  ELSIF tier_rank = 2 THEN
    RETURN 50;
  ELSIF tier_rank = 3 THEN
    RETURN 75;
  ELSIF tier_rank = 4 THEN
    RETURN 120;
  ELSE
    RETURN 250;
  END IF;
END $$;

REVOKE ALL ON FUNCTION app.basic_ai_daily_cap_for_account(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.basic_ai_daily_cap_for_account(uuid) TO postgres;

ALTER TABLE app.ai_usage_reservation
  ADD COLUMN IF NOT EXISTS basic_seats integer NOT NULL DEFAULT 0
  CHECK (basic_seats BETWEEN 0 AND 6);

DO $migration$
DECLARE
  con_name text;
BEGIN
  FOR con_name IN
    SELECT c.conname
    FROM pg_constraint c
    WHERE c.conrelid = 'app.ai_usage_reservation'::regclass
      AND c.contype = 'c'
      AND pg_get_constraintdef(c.oid) LIKE '%advanced_seats%'
  LOOP
    EXECUTE format('ALTER TABLE app.ai_usage_reservation DROP CONSTRAINT %I', con_name);
  END LOOP;
END $migration$;

ALTER TABLE app.ai_usage_reservation
  ADD CONSTRAINT ai_usage_reservation_advanced_seats_check
    CHECK (advanced_seats BETWEEN 0 AND 6),
  ADD CONSTRAINT ai_usage_reservation_any_ai_check
    CHECK (advanced_seats > 0 OR basic_seats > 0);

-- 2. Refund both Advanced and Basic bot reservations on pre-opening failure.
CREATE OR REPLACE FUNCTION app.restore_ai_usage_reservation(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  res app.ai_usage_reservation;
BEGIN
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid match identifier';
  END IF;
  SELECT * INTO res FROM app.ai_usage_reservation WHERE match_id = p_match FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('restored', false));
  END IF;
  IF res.state = 'restored' THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('restored', true));
  END IF;
  IF res.state <> 'reserved' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reservation', 'already consumed'));
  END IF;
  -- Guard against post-opening quota refunds: early-failure restore is strictly valid
  -- ONLY before any game in the match has opened or transitioned into active/terminal play.
  IF EXISTS (
       SELECT 1 FROM app.match m
       WHERE m.id = p_match
         AND m.state IN ('active', 'between_games', 'completed', 'no_contest')
     )
     OR EXISTS (
       SELECT 1
       FROM app.game g
       JOIN app.game_context gc ON gc.game_id = g.id
       WHERE g.match_id = p_match
     ) THEN
    UPDATE app.ai_usage_reservation
    SET state = 'consumed', updated_at = clock_timestamp()
    WHERE match_id = p_match;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reservation', 'already consumed'));
  END IF;
  UPDATE app.ai_usage_daily
  SET used_matches = CASE WHEN res.advanced_seats > 0 THEN GREATEST(0, used_matches - 1) ELSE used_matches END,
      used_advanced_seats = CASE WHEN res.advanced_seats > 0 THEN GREATEST(0, used_advanced_seats - res.advanced_seats) ELSE used_advanced_seats END,
      used_basic_matches = CASE WHEN res.basic_seats > 0 THEN GREATEST(0, used_basic_matches - 1) ELSE used_basic_matches END,
      updated_at = clock_timestamp()
  WHERE account_id = res.account_id AND usage_day = res.usage_day;
  UPDATE app.ai_usage_reservation
  SET state = 'restored', updated_at = clock_timestamp()
  WHERE match_id = p_match;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('restored', true, 'count', 1));
END $$;

-- 3. Authenticated read of daily AI allowance.
--    Never discloses the private Basic Bot daily cap or usage count; exposes
--    only `basicCooldown: true` once the silent daily cap is reached.
CREATE OR REPLACE FUNCTION app.read_my_ai_quota() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  policy record;
  utc_day date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  next_reset timestamptz := ((utc_day + 1)::timestamp AT TIME ZONE 'UTC');
  used_matches integer;
  used_advanced_seats integer;
  used_basic_matches integer;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO policy FROM app.ai_daily_quota_for_account(actor);
  SELECT u.used_matches, u.used_advanced_seats, u.used_basic_matches
  INTO used_matches, used_advanced_seats, used_basic_matches
  FROM app.ai_usage_daily u
  WHERE u.account_id = actor AND u.usage_day = utc_day;
  used_matches := COALESCE(used_matches, 0);
  used_advanced_seats := COALESCE(used_advanced_seats, 0);
  used_basic_matches := COALESCE(used_basic_matches, 0);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'tierName', policy.tier_name,
      'displayUnlimited', policy.display_unlimited,
      'dailyLimit', policy.daily_limit,
      'usedToday', used_matches,
      'remainingToday', CASE
        WHEN policy.display_unlimited AND used_advanced_seats < policy.hard_cap THEN NULL
        WHEN policy.display_unlimited THEN 0
        ELSE GREATEST(0, policy.daily_limit - used_matches)
      END,
      'normalUnlimited', true,
      'basicCooldown', used_basic_matches >= app.basic_ai_daily_cap_for_account(actor),
      'resetsAt', to_char(next_reset AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
END $$;

-- 4. Single active match per account invariant (enforced in Postgres).
CREATE OR REPLACE FUNCTION app.account_has_active_match(
  p_account uuid,
  p_exclude_match uuid DEFAULT NULL
) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT p_account IS NOT NULL AND EXISTS (
    SELECT 1
    FROM app.match_seat ms
    JOIN app.match m ON m.id = ms.match_id
    WHERE ms.account_id = p_account
      AND ms.controller_kind = 'human'
      AND (p_exclude_match IS NULL OR m.id <> p_exclude_match)
      AND m.state IN ('admitting', 'ready', 'active', 'between_games')
      AND NOT EXISTS (SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id)
  )
$$;

REVOKE ALL ON FUNCTION app.account_has_active_match(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.account_has_active_match(uuid, uuid) TO postgres;

CREATE OR REPLACE FUNCTION app.guard_one_active_match_per_account() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.controller_kind = 'human' AND NEW.account_id IS NOT NULL THEN
    PERFORM pg_advisory_xact_lock(hashtextextended('active_match_account:' || NEW.account_id::text, 0));
    IF app.account_has_active_match(NEW.account_id, NEW.match_id) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'account already in an active match';
    END IF;
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.guard_one_active_match_per_account()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.guard_one_active_match_per_account() TO postgres;

DROP TRIGGER IF EXISTS match_seat_one_active_match_per_account ON app.match_seat;
CREATE TRIGGER match_seat_one_active_match_per_account
  BEFORE INSERT ON app.match_seat
  FOR EACH ROW
  EXECUTE FUNCTION app.guard_one_active_match_per_account();

-- Cross-surface guard: an account in an active match cannot also open/join a sync event.
CREATE OR REPLACE FUNCTION app.account_has_active_sync_event(p_account uuid)
RETURNS boolean
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = '' AS $$
  SELECT app.account_has_active_match(p_account, NULL)
  OR EXISTS (
    SELECT 1
    FROM app.event_participant ep
    JOIN app.event e ON e.id = ep.event_id
    WHERE ep.account_id = p_account
      AND ep.active_commitment
      AND NOT ep.dropped
      AND e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
      AND NOT (
        e.state = 'lobby'
        AND e.lobby_expires_at IS NOT NULL
        AND e.lobby_expires_at <= clock_timestamp()
      )
  )
  OR EXISTS (
    SELECT 1
    FROM app.event e
    WHERE e.host_account_id = p_account
      AND e.host_is_spectator
      AND e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
      AND NOT (
        e.state = 'lobby'
        AND e.lobby_expires_at IS NOT NULL
        AND e.lobby_expires_at <= clock_timestamp()
      )
  )
$$;

-- Reject fresh matchmaking intents when the player is already in an active match.
CREATE OR REPLACE FUNCTION app.enqueue_matchmaking_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_mode text,
  p_competitive boolean,
  p_alternatives jsonb
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  player app.account;
  cooldown_remaining integer := 0;
  is_replay boolean := false;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  is_replay := EXISTS (
    SELECT 1 FROM app.command_receipt
    WHERE principal_key = 'human:' || player.id::text
      AND scope = 'queue_intent_v1'
      AND request_ref = p_request::text
  );

  IF NOT is_replay AND app.account_has_active_match(player.id, NULL) THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('match', 'already in an active match')
    );
  END IF;

  IF p_mode = 'collection' AND NOT is_replay THEN
    cooldown_remaining := app.rapid_concede_cooldown_seconds(player.id);
    IF cooldown_remaining > 0 THEN
      RETURN jsonb_build_object(
        'status', 'fail',
        'data', jsonb_build_object(
          'cooldown',
          format(
            'too many rapid early concessions; wait %s seconds before queuing Collection Play again',
            cooldown_remaining
          )
        )
      );
    END IF;
  END IF;

  RETURN app.enqueue_matchmaking_intent(player.id, p_mode, p_competitive, p_alternatives, p_request);
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN invalid_parameter_value THEN
    IF SQLERRM = 'queue intent exceeds command envelope' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('intent', 'invalid envelope'));
    END IF;
    RAISE;
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

-- 5. Update start_room_match to enforce:
--    a) single active match per seated human account
--    b) silent 35/day Basic Bot cap (skipped for system-hosted events)
--    c) existing Advanced Bot cap (skipped for system-hosted events)
CREATE OR REPLACE FUNCTION app.start_room_match(
  p_room uuid, p_expected numeric, p_release uuid, p_legality uuid, p_qualification text, p_inputs jsonb, p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt; lobby app.room; actors uuid[]; fingerprint text; reserved_match uuid; reserved_game uuid;
  item jsonb; slot app.room_slot; seat_id uuid; deck_inputs jsonb := '[]'; accepted jsonb; failure jsonb; rejected boolean := false; accepted_at timestamptz;
  advanced_ai_count integer := 0; basic_ai_count integer := 0; is_system_event boolean := false;
  quota_policy record; quota_day date; current_matches integer; current_advanced_seats integer; current_basic_matches integer;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'room start requires read committed retry'; END IF;
  IF p_room IS NULL OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$'
     OR p_release IS NULL OR p_legality IS NULL OR p_qualification IS NULL OR length(btrim(p_qualification)) NOT BETWEEN 1 AND 2048
     OR jsonb_typeof(p_inputs) IS DISTINCT FROM 'array' OR octet_length(p_inputs::text) > 1048576 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid room start envelope';
  END IF;
  fingerprint := encode(sha256(convert_to(jsonb_build_object('basis', p_expected::text, 'release', p_release, 'legality', p_legality, 'qualification', p_qualification, 'inputs', p_inputs)::text, 'UTF8')), 'hex');
  INSERT INTO app.command_receipt(principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref)
  VALUES ('room-start:' || p_room::text, p_request::text, 'room_start_v1', p_room::text, fingerprint, 'pending', '') ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt WHERE principal_key = 'room-start:' || p_room::text AND scope = 'room_start_v1' AND request_ref = p_request::text FOR UPDATE;
    IF receipt.payload_hash <> fingerprint OR receipt.target_ref <> p_room::text THEN RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'room start request terms conflict'; END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'room start disposition pending'; END IF;
    RETURN receipt.response_payload;
  END IF;
  SELECT array_agg(DISTINCT actor ORDER BY actor) INTO actors FROM (
    SELECT account_id actor FROM app.room_slot WHERE retired_at IS NULL AND room_id = p_room AND account_id IS NOT NULL
    UNION SELECT sponsor_id FROM app.room_slot WHERE retired_at IS NULL AND room_id = p_room AND sponsor_id IS NOT NULL
    UNION SELECT host_id FROM app.room WHERE id = p_room AND host_id IS NOT NULL
  ) roster;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  PERFORM id FROM app.queue_entry WHERE claimed_room_id = p_room ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO lobby FROM app.room WHERE id = p_room FOR NO KEY UPDATE;
  IF lobby.id IS NULL OR lobby.state <> 'countdown' OR lobby.revision <> p_expected OR lobby.countdown_at IS NULL OR lobby.countdown_at > clock_timestamp()
     OR EXISTS (SELECT 1 FROM app.match WHERE room_id = p_room) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('room', 'stale, not due or already reserved'));
  END IF;
  IF EXISTS (SELECT 1 FROM app.room_slot WHERE retired_at IS NULL AND room_id = p_room AND ((account_id IS NOT NULL AND NOT (account_id = ANY(COALESCE(actors, '{}'::uuid[])))) OR (sponsor_id IS NOT NULL AND NOT (sponsor_id = ANY(COALESCE(actors, '{}'::uuid[])))))) THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'room roster changed before account fence';
  END IF;
  IF EXISTS (SELECT 1 FROM unnest(actors) members(actor_id) WHERE NOT EXISTS (SELECT 1 FROM app.account a WHERE a.id = members.actor_id AND a.state = 'active')) THEN
    failure := jsonb_build_object('account', 'unavailable'); rejected := true;
  END IF;
  IF NOT rejected AND EXISTS (
    SELECT 1 FROM app.room_slot s
    WHERE s.retired_at IS NULL AND s.room_id = p_room AND s.controller_kind = 'human' AND s.account_id IS NOT NULL
      AND app.account_has_active_match(s.account_id, NULL)
  ) THEN
    failure := jsonb_build_object('match', 'already in an active match'); rejected := true;
  END IF;
  IF NOT rejected AND EXISTS (SELECT 1 FROM app.room_slot WHERE retired_at IS NULL AND room_id = p_room AND controller_kind = 'ai' AND NOT app.ai_slot_ready(id)) THEN
    failure := jsonb_build_object('ai', 'authenticated current-epoch readiness required'); rejected := true;
  END IF;

  SELECT EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.id = lobby.launch_event_id AND e.origin <> 'player'
  ) INTO is_system_event;

  IF NOT rejected AND NOT is_system_event AND lobby.host_id IS NOT NULL THEN
    SELECT
      count(*) FILTER (WHERE ai_tier = 'advanced')::integer,
      count(*) FILTER (WHERE ai_tier = 'normal')::integer
    INTO advanced_ai_count, basic_ai_count
    FROM app.room_slot
    WHERE retired_at IS NULL AND room_id = p_room AND controller_kind = 'ai';

    IF advanced_ai_count > 0 OR basic_ai_count > 0 THEN
      quota_day := (clock_timestamp() AT TIME ZONE 'UTC')::date;
      SELECT * INTO quota_policy FROM app.ai_daily_quota_for_account(lobby.host_id);
      INSERT INTO app.ai_usage_daily(account_id, usage_day) VALUES (lobby.host_id, quota_day) ON CONFLICT (account_id, usage_day) DO NOTHING;
      SELECT used_matches, used_advanced_seats, used_basic_matches
      INTO STRICT current_matches, current_advanced_seats, current_basic_matches
      FROM app.ai_usage_daily WHERE account_id = lobby.host_id AND usage_day = quota_day FOR UPDATE;

      IF advanced_ai_count > 0 AND (
        (quota_policy.daily_limit IS NOT NULL AND current_matches >= quota_policy.daily_limit)
        OR current_advanced_seats + advanced_ai_count > quota_policy.hard_cap
      ) THEN
        failure := jsonb_build_object('aiQuota', 'daily advanced AI limit reached'); rejected := true;
      ELSIF basic_ai_count > 0 AND current_basic_matches >= app.basic_ai_daily_cap_for_account(lobby.host_id) THEN
        failure := jsonb_build_object('basicAiQuota', 'Basic Bots are cooling down. Try again tomorrow.'); rejected := true;
      END IF;
    END IF;
  END IF;
  IF NOT rejected THEN
    IF jsonb_array_length(p_inputs) <> (SELECT count(*) FROM app.room_slot WHERE retired_at IS NULL AND room_id = p_room AND (account_id IS NOT NULL OR controller_kind = 'ai')) THEN
      failure := jsonb_build_object('inputs', 'complete occupied roster required'); rejected := true;
    END IF;
  END IF;
  IF NOT rejected AND lobby.queue_claim_receipt_id IS NOT NULL THEN PERFORM app.check_queue_claim(p_room); END IF;
  IF NOT rejected THEN
    BEGIN
      INSERT INTO app.match(
        room_id, format_id, profile_id, legality_revision_id, mode, competitive, structure,
        state, revision, allow_custom_cards, share_host_decks, host_id
      ) VALUES (
        p_room, lobby.format_id, lobby.profile_id, p_legality, lobby.mode, lobby.competitive, lobby.structure,
        'admitting', 0, lobby.allow_custom_cards, lobby.share_host_decks, lobby.host_id
      ) RETURNING id INTO reserved_match;

      FOR item IN SELECT * FROM jsonb_array_elements(p_inputs) LOOP
        IF jsonb_typeof(item) IS DISTINCT FROM 'object' OR jsonb_typeof(item->'slotId') IS DISTINCT FROM 'string' OR (item->>'slotId') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
           OR jsonb_typeof(item->'revisionId') IS DISTINCT FROM 'string' OR (item->>'revisionId') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
           OR jsonb_typeof(item->'snapshotRef') IS DISTINCT FROM 'string' OR length(btrim(item->>'snapshotRef')) NOT BETWEEN 1 AND 2048
           OR EXISTS (SELECT 1 FROM jsonb_object_keys(item) k WHERE k NOT IN ('slotId', 'revisionId', 'snapshotRef')) THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid room start seat artifact';
        END IF;
        SELECT * INTO slot FROM app.room_slot WHERE retired_at IS NULL AND id = (item->>'slotId')::uuid AND room_id = p_room AND (account_id IS NOT NULL OR controller_kind = 'ai') FOR NO KEY UPDATE;
        IF slot.id IS NULL OR slot.deck_revision_id IS DISTINCT FROM (item->>'revisionId')::uuid THEN
          failure := jsonb_build_object('deck', 'selected revision changed');
          RAISE EXCEPTION USING ERRCODE = 'SW001', MESSAGE = 'room admission rejected';
        END IF;
        INSERT INTO app.match_seat(match_id, account_id, sponsor_id, seat_index, team_ref, controller_kind, ai_tier)
        VALUES (reserved_match, slot.account_id, slot.sponsor_id, slot.seat_index, slot.team_ref, slot.controller_kind, slot.ai_tier) RETURNING id INTO seat_id;
        deck_inputs := deck_inputs || jsonb_build_array(jsonb_build_object('seatId', seat_id, 'revisionId', item->>'revisionId', 'snapshotRef', item->>'snapshotRef'));
      END LOOP;
      accepted := app.accept_match_decks(reserved_match, 0, p_release, p_qualification, deck_inputs, receipt.id);
      IF accepted->>'status' IS DISTINCT FROM 'success' THEN
        failure := accepted->'data';
        RAISE EXCEPTION USING ERRCODE = 'SW001', MESSAGE = 'room admission rejected';
      END IF;
      accepted_at := clock_timestamp();
      INSERT INTO app.game(match_id, game_index, state, accepted_revision) VALUES (reserved_match, 0, 'reserved', 0) RETURNING id INTO reserved_game;
      INSERT INTO app.match_clock(match_seat_id, remaining_ms, clock_revision, policy_ref, paused, last_accounted_at)
      SELECT seat.id, CASE WHEN lobby.structure = 'bo3' THEN 1800000 ELSE 0 END, 0, CASE WHEN lobby.structure = 'bo3' THEN 'bo3-overall-bank-v1' ELSE 'bo1-bank-inactive-v1' END, true, accepted_at FROM app.match_seat seat WHERE seat.match_id = reserved_match;
      UPDATE app.match m SET state = 'ready', started_at = accepted_at, reserved_game_id = reserved_game WHERE m.id = reserved_match;
      PERFORM app.adopt_room_ai(p_room, reserved_match, receipt.id);
      UPDATE app.ai_runner_binding b SET ai_tier = s.ai_tier FROM app.room_slot s WHERE b.room_slot_id = s.id AND b.desired_state = 'running' AND s.room_id = p_room;
      IF NOT is_system_event AND lobby.host_id IS NOT NULL AND (advanced_ai_count > 0 OR basic_ai_count > 0) THEN
        UPDATE app.ai_usage_daily
        SET used_matches = used_matches + CASE WHEN advanced_ai_count > 0 THEN 1 ELSE 0 END,
            used_advanced_seats = used_advanced_seats + advanced_ai_count,
            used_basic_matches = used_basic_matches + CASE WHEN basic_ai_count > 0 THEN 1 ELSE 0 END,
            updated_at = accepted_at
        WHERE account_id = lobby.host_id AND usage_day = quota_day;
        INSERT INTO app.ai_usage_reservation(match_id, account_id, usage_day, advanced_seats, basic_seats, state, created_at, updated_at)
        VALUES (reserved_match, lobby.host_id, quota_day, advanced_ai_count, basic_ai_count, 'reserved', accepted_at, accepted_at);
      END IF;
      PERFORM app.ensure_game_conversation(reserved_match);
      INSERT INTO app.durable_handoff(match_id, game_id, source_ref, destination, kind, state) VALUES (reserved_match, reserved_game, reserved_match::text, 'game_host', 'ready_match', 'pending');
    EXCEPTION
      WHEN SQLSTATE 'SW001' THEN rejected := true;
      WHEN check_violation THEN
        IF SQLERRM = 'account already in an active match' THEN
          failure := jsonb_build_object('match', 'already in an active match');
          rejected := true;
        ELSE
          RAISE;
        END IF;
    END;
  END IF;
  IF rejected THEN
    UPDATE app.room_slot SET ready = false WHERE retired_at IS NULL AND room_id = p_room;
    UPDATE app.room SET state = 'lobby', countdown_at = NULL, revision = revision + 1 WHERE id = p_room;
    RETURN app.finish_account_command(receipt.id, false, failure);
  END IF;
  UPDATE app.queue_entry SET state = 'reserved', reserved_match_id = reserved_match WHERE claimed_room_id = p_room AND state = 'claimed';
  UPDATE app.room SET state = 'started', countdown_at = NULL, revision = revision + 1 WHERE id = p_room;
  UPDATE app.invitation SET state = 'canceled' WHERE room_id = p_room AND state = 'active';
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', reserved_match, 'gameId', reserved_game));
END $$;

-- 6. Guard event bot seating, tier switching, and single-match start against
--    the silent Basic Bot daily cooldown without ever disclosing the cap.
DO $migration$
DECLARE
  original text := pg_get_functiondef('app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure);
  marker text := $m$IF p_ai_tier = 'advanced' AND (app.read_my_ai_quota() #>> '{data,remainingToday}')::integer = 0 THEN$m$;
  revised text;
BEGIN
  IF position('basicCooldown' IN original) = 0 THEN
    IF position(marker IN original) = 0 THEN
      RAISE EXCEPTION 'Unexpected add_event_ai_bot_seat definition';
    END IF;
    revised := replace(original, marker, $check$IF p_ai_tier = 'normal' AND coalesce((app.read_my_ai_quota() #>> '{data,basicCooldown}')::boolean, false) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Basic Bots are cooling down. Try again tomorrow.'));
  END IF;
  $check$ || marker);
    EXECUTE revised;
  END IF;
END $migration$;

CREATE OR REPLACE FUNCTION app.set_event_ai_bot_tier(p_event_id uuid, p_participant_id uuid, p_ai_tier text)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  quota_data jsonb;
  advanced_exhausted boolean;
  basic_cooling_down boolean;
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
  quota_data := app.read_my_ai_quota() -> 'data';
  advanced_exhausted := coalesce((quota_data->>'remainingToday')::integer = 0, false);
  basic_cooling_down := coalesce((quota_data->>'basicCooldown')::boolean, false);
  IF advanced_exhausted AND p_ai_tier = 'advanced' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Daily Advanced Bot limit reached.'));
  END IF;
  IF basic_cooling_down AND p_ai_tier = 'normal' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('aiTier','Basic Bots are cooling down. Try again tomorrow.'));
  END IF;
  IF NOT EXISTS (SELECT FROM app.event_participant WHERE id = p_participant_id
       AND event_id = ev.id AND controller_kind = 'ai' AND sponsor_account_id = actor AND NOT dropped) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('participant','Bot unavailable.'));
  END IF;
  UPDATE app.event_participant SET ai_tier = p_ai_tier
  WHERE event_id = ev.id AND controller_kind = 'ai' AND sponsor_account_id = actor AND NOT dropped
    AND (id = p_participant_id OR (advanced_exhausted AND NOT basic_cooling_down AND p_ai_tier = 'normal' AND ai_tier = 'advanced'));
  RETURN jsonb_build_object('status','success','data',
    jsonb_build_object('participantId',p_participant_id,'aiTier',p_ai_tier));
END $$;

DO $migration$
DECLARE
  source text := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker text := 'PERFORM app.consume_event_supply_reservations(p_event_id);';
BEGIN
  IF position('used_basic_matches' IN source) = 0 THEN
    IF position(marker IN source) = 0 THEN
      RAISE EXCEPTION 'Unexpected start_event definition';
    END IF;
    EXECUTE replace(source, marker, $guard$
  IF ev.tournament_structure = 'single_match' AND EXISTS (
    SELECT 1
    FROM app.event_participant ep
    JOIN app.ai_usage_daily u
      ON u.account_id = actor
     AND u.usage_day = (clock_timestamp() AT TIME ZONE 'UTC')::date
    WHERE ep.event_id = ev.id
      AND NOT ep.dropped
      AND ep.controller_kind = 'ai'
      AND ep.ai_tier = 'normal'
      AND u.used_basic_matches >= app.basic_ai_daily_cap_for_account(actor)
  ) THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id;
    RETURN jsonb_build_object('status','fail','data',
      jsonb_build_object('basicAiQuota','Basic Bots are cooling down. Try again tomorrow.'));
  END IF;
  $guard$ || marker);
  END IF;
END $migration$;

COMMIT;
