BEGIN;

-- When the last human drops from a running single_match event before a game
-- ever opens (e.g. a stalled "Preparing table" reservation), finalize the
-- never-opened match as no_contest and close the event so the player is not
-- permanently trapped in the "Rejoin active match" modal.
CREATE OR REPLACE FUNCTION app.drop_from_event(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  v_pair app.event_pairing;
  v_opp_id uuid;
  v_ready_match app.match;
  v_has_live_human boolean;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state NOT IN ('drafting', 'deckbuilding', 'running') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'active event unavailable'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE event_id = p_event_id AND account_id = actor AND NOT dropped
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'active participant seat not found'));
  END IF;

  UPDATE app.event_participant
  SET dropped = true,
      active_commitment = false,
      auto_pick_mode = (ev.state = 'drafting')
  WHERE id = part.id;

  IF ev.state = 'running' AND ev.tournament_structure <> 'single_match' AND ev.current_round >= 1 THEN
    SELECT * INTO v_pair
    FROM app.event_pairing
    WHERE event_id = p_event_id
      AND round_number = ev.current_round
      AND state NOT IN ('completed', 'canceled')
      AND (participant_a_id = part.id OR participant_b_id = part.id)
    FOR UPDATE
    LIMIT 1;

    IF FOUND THEN
      v_opp_id := CASE WHEN v_pair.participant_a_id = part.id THEN v_pair.participant_b_id ELSE v_pair.participant_a_id END;
      IF v_opp_id IS NOT NULL THEN
        UPDATE app.event_pairing
        SET state = 'completed',
            winner_participant_id = v_opp_id,
            a_game_wins = CASE WHEN participant_a_id = v_opp_id THEN 2 ELSE 0 END,
            b_game_wins = CASE WHEN participant_b_id = v_opp_id THEN 2 ELSE 0 END,
            is_draw = false,
            completed_at = clock_timestamp()
        WHERE id = v_pair.id;

        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2
        WHERE id = v_opp_id;

        UPDATE app.event_participant
        SET matches_played = matches_played + 1,
            game_losses = game_losses + 2
        WHERE id = part.id;
      ELSE
        UPDATE app.event_pairing
        SET state = 'canceled', completed_at = clock_timestamp()
        WHERE id = v_pair.id;
      END IF;
    END IF;

    PERFORM app.advance_or_finalize_event(p_event_id);
  ELSIF ev.state = 'running' AND ev.tournament_structure = 'single_match' THEN
    SELECT EXISTS (
      SELECT 1
      FROM app.event_participant ep
      WHERE ep.event_id = p_event_id
        AND ep.controller_kind = 'human'
        AND NOT ep.dropped
    ) INTO v_has_live_human;

    IF NOT v_has_live_human THEN
      SELECT * INTO v_ready_match
      FROM app.match
      WHERE event_id = p_event_id
        AND state = 'ready'
        AND current_game_id IS NULL
      ORDER BY started_at DESC NULLS LAST, id DESC
      LIMIT 1;

      IF FOUND THEN
        IF v_ready_match.availability = 'available' THEN
          PERFORM app.pause_match_between_games(
            v_ready_match.id,
            v_ready_match.revision,
            v_ready_match.availability_revision,
            clock_timestamp(),
            'server_process',
            'single_match_dropped_before_open',
            gen_random_uuid()
          );
          SELECT * INTO v_ready_match FROM app.match WHERE id = v_ready_match.id;
        END IF;
        IF v_ready_match.availability = 'recovering' AND v_ready_match.incident_receipt_id IS NOT NULL THEN
          PERFORM app.finalize_unrecoverable_match(
            v_ready_match.id,
            v_ready_match.revision,
            v_ready_match.availability_revision,
            v_ready_match.incident_receipt_id,
            'single_match_dropped_before_open'
          );
        END IF;
      ELSIF NOT EXISTS (
        SELECT 1
        FROM app.match m
        WHERE m.event_id = p_event_id
          AND m.state NOT IN ('completed', 'no_contest', 'canceled', 'abandoned', 'voided')
      ) THEN
        UPDATE app.event
        SET state = 'canceled',
            completed_at = clock_timestamp()
        WHERE id = p_event_id
          AND state = 'running';
      END IF;
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'dropped', true)
  );
END $function$;

COMMIT;
