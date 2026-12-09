-- Unified Table Lobby controls: live ready state, 5-second countdown,
-- deck selection, visibility toggle, kick/remove bot, team switching,
-- Open Play per-seat deck lending, and persisted room chat.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Additive columns on app.event and app.event_participant
-- ---------------------------------------------------------------------------
ALTER TABLE app.event
  ADD COLUMN IF NOT EXISTS countdown_ends_at timestamptz;

ALTER TABLE app.event_participant
  ADD COLUMN IF NOT EXISTS is_ready boolean NOT NULL DEFAULT false;

-- ---------------------------------------------------------------------------
-- 2. Per-seat Open Play lent decks (`app.event_lent_deck`)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.event_lent_deck (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE CASCADE,
  participant_id uuid NOT NULL REFERENCES app.event_participant(id) ON DELETE CASCADE,
  host_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  deck_id uuid NOT NULL REFERENCES app.deck(id) ON DELETE CASCADE,
  deck_revision_id uuid NOT NULL REFERENCES app.deck_revision(id) ON DELETE CASCADE,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, participant_id, deck_id)
);

CREATE INDEX IF NOT EXISTS idx_event_lent_deck_event_part
  ON app.event_lent_deck (event_id, participant_id);

ALTER TABLE app.event_lent_deck ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS event_lent_deck_select ON app.event_lent_deck;
CREATE POLICY event_lent_deck_select ON app.event_lent_deck
  FOR SELECT TO authenticated
  USING (
    host_account_id = app.current_account_id()
    OR EXISTS (
      SELECT 1 FROM app.event_participant ep
      WHERE ep.id = event_lent_deck.participant_id
        AND ep.account_id = app.current_account_id()
    )
  );

GRANT SELECT ON app.event_lent_deck TO authenticated;

-- ---------------------------------------------------------------------------
-- 3. Persisted table room chat (`app.event_chat_message`)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.event_chat_message (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE CASCADE,
  sender_account_id uuid REFERENCES app.account(id) ON DELETE SET NULL,
  kind text NOT NULL DEFAULT 'message' CHECK (kind IN ('message', 'system')),
  body text NOT NULL CHECK (char_length(btrim(body)) BETWEEN 1 AND 500),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX IF NOT EXISTS idx_event_chat_message_event_time
  ON app.event_chat_message (event_id, created_at ASC);

ALTER TABLE app.event_chat_message ENABLE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS event_chat_message_select ON app.event_chat_message;
CREATE POLICY event_chat_message_select ON app.event_chat_message
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.event ev
      WHERE ev.id = event_chat_message.event_id
        AND (
          ev.host_account_id = app.current_account_id()
          OR EXISTS (
            SELECT 1 FROM app.event_participant ep
            WHERE ep.event_id = ev.id
              AND ep.account_id = app.current_account_id()
          )
        )
    )
  );

GRANT SELECT ON app.event_chat_message TO authenticated;

-- ---------------------------------------------------------------------------
-- 4. Update visibility live (host only while in lobby)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.update_event_visibility(
  p_event_id uuid,
  p_visibility text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_visibility NOT IN ('open', 'friends_only', 'invite_only') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'invalid visibility'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'only the host can change table visibility'));
  END IF;

  UPDATE app.event
  SET visibility = p_visibility
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'visibility', p_visibility)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 5. Select deck in lobby (own deck or Open Play host-lent deck)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.select_event_deck(
  p_event_id uuid,
  p_deck_revision_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  is_valid boolean := false;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.card_source <> 'constructed' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'deck selection is only for constructed tables'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE event_id = p_event_id AND account_id = actor
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'not seated in this lobby'));
  END IF;

  IF p_deck_revision_id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1
      FROM app.deck_revision dr
      JOIN app.deck d ON d.id = dr.deck_id
      WHERE dr.id = p_deck_revision_id
        AND d.account_id = actor
        AND d.mode = ev.play_mode
        AND (ev.format_id IS NULL OR d.format_id = ev.format_id)
    ) INTO is_valid;

    IF NOT is_valid AND ev.play_mode = 'open' THEN
      SELECT EXISTS (
        SELECT 1
        FROM app.event_lent_deck ld
        WHERE ld.event_id = p_event_id
          AND ld.participant_id = part.id
          AND ld.deck_revision_id = p_deck_revision_id
      ) INTO is_valid;
    END IF;

    IF NOT is_valid THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'selected deck is not eligible for this table'));
    END IF;
  END IF;

  UPDATE app.event_participant
  SET deck_revision_id = p_deck_revision_id,
      is_ready = CASE WHEN p_deck_revision_id IS NULL THEN false ELSE is_ready END
  WHERE id = part.id;

  IF p_deck_revision_id IS NULL AND ev.countdown_ends_at IS NOT NULL THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = p_event_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'deckRevisionId', p_deck_revision_id)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 6. Toggle Ready state + automatic 5s countdown when full & all ready
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.set_event_ready(
  p_event_id uuid,
  p_ready boolean
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  total_seated integer;
  unready_humans integer;
  next_countdown timestamptz;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE event_id = p_event_id AND account_id = actor
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'not seated in this lobby'));
  END IF;

  IF p_ready AND ev.card_source = 'constructed' AND part.deck_revision_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'select a legal deck before readying up'));
  END IF;

  UPDATE app.event_participant
  SET is_ready = p_ready
  WHERE id = part.id;

  SELECT count(*), count(*) FILTER (WHERE controller_kind = 'human' AND NOT is_ready)
  INTO total_seated, unready_humans
  FROM app.event_participant
  WHERE event_id = p_event_id;

  next_countdown := ev.countdown_ends_at;
  IF NOT p_ready THEN
    next_countdown := NULL;
  ELSIF total_seated >= greatest(2, ev.target_seats) AND unready_humans = 0 THEN
    IF next_countdown IS NULL THEN
      next_countdown := clock_timestamp() + interval '5 seconds';
      INSERT INTO app.event_chat_message (event_id, sender_account_id, kind, body)
      VALUES (p_event_id, NULL, 'system', 'All players ready · Starting in 5s');
    END IF;
  END IF;

  IF next_countdown IS DISTINCT FROM ev.countdown_ends_at THEN
    UPDATE app.event SET countdown_ends_at = next_countdown WHERE id = p_event_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'isReady', p_ready,
      'countdownEndsAt', next_countdown
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 7. Host early-start 5s countdown (or cancel active countdown)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trigger_event_countdown(
  p_event_id uuid,
  p_cancel boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  total_seated integer;
  unready_humans integer;
  next_countdown timestamptz := NULL;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'only the host can start the countdown'));
  END IF;

  IF NOT p_cancel THEN
    SELECT count(*), count(*) FILTER (WHERE controller_kind = 'human' AND NOT is_ready)
    INTO total_seated, unready_humans
    FROM app.event_participant
    WHERE event_id = p_event_id;

    IF total_seated < 2 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'need at least one other player or bot to start'));
    END IF;
    IF total_seated < ev.min_seats THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'not enough seated players to start'));
    END IF;
    IF unready_humans > 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ready', 'all seated players must be ready first'));
    END IF;

    next_countdown := clock_timestamp() + interval '5 seconds';
    INSERT INTO app.event_chat_message (event_id, sender_account_id, kind, body)
    VALUES (p_event_id, NULL, 'system', 'Host started countdown · Starting in 5s');
  END IF;

  UPDATE app.event SET countdown_ends_at = next_countdown WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'countdownEndsAt', next_countdown
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 8. Host kick participant or remove AI bot (releases holds atomically)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.kick_event_participant(
  p_event_id uuid,
  p_participant_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'only the host can remove seated participants'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE id = p_participant_id AND event_id = p_event_id
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'participant not found'));
  END IF;
  IF part.account_id IS NOT NULL AND part.account_id = actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'host must cancel the lobby instead of kicking themselves'));
  END IF;

  -- Lock 2: Release supply reservations if human participant held them
  IF part.account_id IS NOT NULL THEN
    PERFORM app.release_event_supply_reservations(p_event_id, part.account_id);
  END IF;

  -- Lock 3: Release entry hold
  IF part.entry_hold_id IS NOT NULL THEN
    UPDATE app.asset_hold SET state = 'released' WHERE id = part.entry_hold_id AND state = 'held';
  END IF;

  DELETE FROM app.event_participant WHERE id = part.id;

  IF ev.countdown_ends_at IS NOT NULL THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = p_event_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'removedParticipantId', p_participant_id)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 9. Switch team in lobby (for team modes like 2HG / Emperor)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.switch_event_team(
  p_event_id uuid,
  p_team_ref text,
  p_participant_id uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  clean_team text := NULLIF(btrim(coalesce(p_team_ref, '')), '');
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF clean_team IS NULL OR char_length(clean_team) > 32 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('team', 'invalid team'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;

  IF p_participant_id IS NOT NULL THEN
    SELECT * INTO part FROM app.event_participant
    WHERE id = p_participant_id AND event_id = p_event_id
    FOR UPDATE;
  ELSE
    SELECT * INTO part FROM app.event_participant
    WHERE event_id = p_event_id AND account_id = actor
    FOR UPDATE;
  END IF;

  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'participant not found'));
  END IF;
  IF part.account_id IS DISTINCT FROM actor AND ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('team', 'cannot change another player team'));
  END IF;

  UPDATE app.event_participant SET team_ref = clean_team WHERE id = part.id;
  IF ev.countdown_ends_at IS NOT NULL THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = p_event_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'participantId', part.id, 'teamRef', clean_team)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 10. Host per-seat deck lending (Open Play Constructed only)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.set_event_lent_decks(
  p_event_id uuid,
  p_participant_id uuid,
  p_deck_ids uuid[]
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  v_deck_id uuid;
  v_rev_id uuid;
  kept_revs uuid[] := ARRAY[]::uuid[];
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'only the host can lend decks'));
  END IF;
  IF ev.play_mode <> 'open' OR ev.card_source <> 'constructed' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('lending', 'deck lending is only available in Open Play Constructed tables'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE id = p_participant_id AND event_id = p_event_id AND controller_kind = 'human'
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'human participant not found'));
  END IF;

  DELETE FROM app.event_lent_deck
  WHERE event_id = p_event_id AND participant_id = p_participant_id;

  IF p_deck_ids IS NOT NULL THEN
    FOREACH v_deck_id IN ARRAY p_deck_ids LOOP
      SELECT d.current_revision_id INTO v_rev_id
      FROM app.deck d
      WHERE d.id = v_deck_id
        AND d.account_id = actor
        AND d.mode = 'open'
        AND d.current_revision_id IS NOT NULL
        AND (ev.format_id IS NULL OR d.format_id = ev.format_id);

      IF v_rev_id IS NOT NULL THEN
        INSERT INTO app.event_lent_deck (
          event_id, participant_id, host_account_id, deck_id, deck_revision_id
        ) VALUES (
          p_event_id, p_participant_id, actor, v_deck_id, v_rev_id
        )
        ON CONFLICT (event_id, participant_id, deck_id) DO NOTHING;
        kept_revs := array_append(kept_revs, v_rev_id);
      END IF;
    END LOOP;
  END IF;

  -- If the guest had a previously lent deck selected that was revoked, clear their selection.
  IF part.deck_revision_id IS NOT NULL THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.deck_revision dr
      JOIN app.deck d ON d.id = dr.deck_id
      WHERE dr.id = part.deck_revision_id AND d.account_id = part.account_id
    ) AND NOT (part.deck_revision_id = ANY(kept_revs)) THEN
      UPDATE app.event_participant
      SET deck_revision_id = NULL, is_ready = false
      WHERE id = part.id;
      IF ev.countdown_ends_at IS NOT NULL THEN
        UPDATE app.event SET countdown_ends_at = NULL WHERE id = p_event_id;
      END IF;
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'participantId', p_participant_id,
      'lentCount', coalesce(array_length(kept_revs, 1), 0)
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 11. Send table room chat message
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.send_event_chat_message(
  p_event_id uuid,
  p_body text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  clean_body text := btrim(coalesce(p_body, ''));
  msg_id uuid;
  msg_time timestamptz;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF char_length(clean_body) < 1 OR char_length(clean_body) > 500 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('body', 'message must be 1 to 500 characters'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event unavailable'));
  END IF;

  IF ev.host_account_id IS DISTINCT FROM actor AND NOT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND ep.account_id = actor
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'must be seated in this table to chat'));
  END IF;

  INSERT INTO app.event_chat_message (event_id, sender_account_id, kind, body)
  VALUES (p_event_id, actor, 'message', clean_body)
  RETURNING id, created_at INTO msg_id, msg_time;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'id', msg_id,
      'eventId', p_event_id,
      'senderAccountId', actor,
      'kind', 'message',
      'body', clean_body,
      'createdAt', msg_time
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 12. Expose engine-supported table profiles to Host Table creation
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_table_profiles(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE actor uuid:=app.current_account_id();authority jsonb;items jsonb;cursor_id uuid;
BEGIN
 IF actor IS NULL THEN authority:=app.read_current_session();IF authority->>'status'='fail' THEN RETURN authority;END IF;RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));END IF;
 IF p_after='00000000-0000-0000-0000-000000000000'::uuid OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));END IF;
 SELECT coalesce(jsonb_agg(body ORDER BY id),'[]'::jsonb) INTO items FROM(
 SELECT id,jsonb_build_object(
   'id',id,
   'key',key,
   'minimumSeats',coalesce(minimum_seats,min_seats_per_match)::text,
   'seatCapacity',coalesce(seat_capacity,max_seats_per_match)::text,
   'hasMatchmaking',matchmaking_config IS NOT NULL
 ) body
 FROM app.table_profile_revision
 WHERE (admission_qualification_ref IS NOT NULL OR engine_supported = true)
   AND coalesce(minimum_seats,min_seats_per_match) IS NOT NULL
   AND coalesce(seat_capacity,max_seats_per_match) IS NOT NULL
   AND app.private_limited_profile_visible(id,actor)
   AND app.private_pilot_profile_visible(id,actor)
   AND (p_after IS NULL OR id>p_after)
 ORDER BY id LIMIT p_limit) page;
 IF jsonb_array_length(items)=p_limit THEN cursor_id:=(items->-1->>'id')::uuid;END IF;
 RETURN jsonb_build_object('status','success','data',jsonb_build_object('accountId',actor,'items',items,'nextCursor',cursor_id));
END $function$;

-- ---------------------------------------------------------------------------
-- 13. Grants
-- ---------------------------------------------------------------------------
REVOKE ALL ON FUNCTION app.update_event_visibility(uuid, text) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.select_event_deck(uuid, uuid) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.set_event_ready(uuid, boolean) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.trigger_event_countdown(uuid, boolean) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.kick_event_participant(uuid, uuid) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.switch_event_team(uuid, text, uuid) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.set_event_lent_decks(uuid, uuid, uuid[]) FROM PUBLIC, anon;
REVOKE ALL ON FUNCTION app.send_event_chat_message(uuid, text) FROM PUBLIC, anon;

GRANT EXECUTE ON FUNCTION app.update_event_visibility(uuid, text) TO authenticated;
GRANT EXECUTE ON FUNCTION app.select_event_deck(uuid, uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION app.set_event_ready(uuid, boolean) TO authenticated;
GRANT EXECUTE ON FUNCTION app.trigger_event_countdown(uuid, boolean) TO authenticated;
GRANT EXECUTE ON FUNCTION app.kick_event_participant(uuid, uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION app.switch_event_team(uuid, text, uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION app.set_event_lent_decks(uuid, uuid, uuid[]) TO authenticated;
GRANT EXECUTE ON FUNCTION app.send_event_chat_message(uuid, text) TO authenticated;

COMMIT;
