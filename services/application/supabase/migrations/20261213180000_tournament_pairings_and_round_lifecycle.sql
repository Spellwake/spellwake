-- End-to-end tournament pairing, match provisioning, result propagation,
-- round advancement, and payout finalization for unified multi-round events
-- (Swiss, Single Elimination, Round Robin, Commander Pods — Constructed & Limited,
-- both system-scheduled and player-hosted).

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Additive schema columns, indexes, and grants
-- ---------------------------------------------------------------------------
ALTER TABLE app.event_pairing
  ADD COLUMN IF NOT EXISTS a_game_wins smallint NOT NULL DEFAULT 0 CHECK (a_game_wins >= 0),
  ADD COLUMN IF NOT EXISTS b_game_wins smallint NOT NULL DEFAULT 0 CHECK (b_game_wins >= 0),
  ADD COLUMN IF NOT EXISTS is_draw boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS backing_room_id uuid REFERENCES app.room(id) ON DELETE RESTRICT;

GRANT SELECT (a_game_wins, b_game_wins, is_draw, backing_room_id)
  ON app.event_pairing TO authenticated;
GRANT SELECT ON app.event_pairing TO service_role;

CREATE INDEX IF NOT EXISTS event_pairing_event_round_idx
  ON app.event_pairing (event_id, round_number, table_number);
CREATE INDEX IF NOT EXISTS event_pairing_match_idx
  ON app.event_pairing (match_id)
  WHERE match_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS event_pairing_backing_room_idx
  ON app.event_pairing (backing_room_id)
  WHERE backing_room_id IS NOT NULL;

ALTER TABLE app.event_pod_seat
  ADD COLUMN IF NOT EXISTS state text NOT NULL DEFAULT 'pending'
    CHECK (state IN ('pending', 'checkin', 'active', 'completed', 'canceled')),
  ADD COLUMN IF NOT EXISTS backing_room_id uuid REFERENCES app.room(id) ON DELETE RESTRICT,
  ADD COLUMN IF NOT EXISTS winner_participant_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  ADD COLUMN IF NOT EXISTS is_draw boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS completed_at timestamptz;

GRANT SELECT (state, backing_room_id, winner_participant_id, is_draw, completed_at)
  ON app.event_pod_seat TO authenticated;
GRANT SELECT ON app.event_pod_seat TO service_role;

CREATE INDEX IF NOT EXISTS event_pod_seat_event_round_idx
  ON app.event_pod_seat (event_id, round_number, pod_number, seat_position);
CREATE INDEX IF NOT EXISTS event_pod_seat_match_idx
  ON app.event_pod_seat (match_id)
  WHERE match_id IS NOT NULL;

-- Multi-room linkage for player-hosted multi-round events without relaxing
-- scheduled_event_id competitive/ranked guards or unique launch_event_id.
ALTER TABLE app.room
  ADD COLUMN IF NOT EXISTS tournament_event_id uuid REFERENCES app.event(id) ON DELETE RESTRICT;

CREATE INDEX IF NOT EXISTS room_tournament_event_idx
  ON app.room (tournament_event_id)
  WHERE tournament_event_id IS NOT NULL;

-- Keep tournament_event_id immutable alongside scheduled_event_id.
CREATE OR REPLACE FUNCTION app.guard_room_claim_identity()
RETURNS trigger
LANGUAGE plpgsql
SET search_path TO ''
AS $function$
BEGIN
  IF (NEW.queue_claim_receipt_id, NEW.target_seat_count, NEW.scheduled_event_id, NEW.tournament_event_id)
     IS DISTINCT FROM
     (OLD.queue_claim_receipt_id, OLD.target_seat_count, OLD.scheduled_event_id, OLD.tournament_event_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'room claim and selected seat count are immutable';
  END IF;
  IF (OLD.scheduled_event_id IS NOT NULL OR OLD.tournament_event_id IS NOT NULL) AND (
    (NEW.format_id, NEW.profile_id, NEW.mode, NEW.visibility, NEW.competitive, NEW.structure,
     NEW.allow_custom_cards, NEW.share_host_decks, NEW.planechase_enabled, NEW.range_of_influence)
    IS DISTINCT FROM
    (OLD.format_id, OLD.profile_id, OLD.mode, OLD.visibility, OLD.competitive, OLD.structure,
     OLD.allow_custom_cards, OLD.share_host_decks, OLD.planechase_enabled, OLD.range_of_influence)
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'scheduled event room terms are immutable';
  END IF;
  RETURN NEW;
END $function$;

-- Propagate tournament_event_id into app.match.event_id and AI event recognition.
DO $patch_start_room_match_tournament$
DECLARE
  src text := replace(
    pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
BEGIN
  IF position('COALESCE(lobby.launch_event_id, lobby.scheduled_event_id, lobby.tournament_event_id)' IN src) = 0 THEN
    src := replace(
      src,
      'COALESCE(lobby.launch_event_id, lobby.scheduled_event_id)',
      'COALESCE(lobby.launch_event_id, lobby.scheduled_event_id, lobby.tournament_event_id)'
    );
    IF position('lobby.tournament_event_id' IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice tournament_event_id into app.start_room_match';
    END IF;
    EXECUTE src;
  END IF;
END $patch_start_room_match_tournament$;

DO $patch_policy_tournament$
DECLARE
  src text := replace(
    pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
BEGIN
  IF position('COALESCE(room.launch_event_id, room.scheduled_event_id, room.tournament_event_id)' IN src) = 0 THEN
    src := replace(
      src,
      'COALESCE(room.launch_event_id, room.scheduled_event_id)',
      'COALESCE(room.launch_event_id, room.scheduled_event_id, room.tournament_event_id)'
    );
    EXECUTE src;
  END IF;
END $patch_policy_tournament$;

-- ---------------------------------------------------------------------------
-- 2. Generate pairings / pod seats for the current round of a unified event
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.generate_event_round_pairings(
  p_event_id uuid
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  ev app.event;
  v_round smallint;
  v_total_rounds smallint;
  v_active uuid[];
  v_active_count integer;
  v_remaining uuid[];
  v_existing integer := 0;
  v_created integer := 0;
  v_tbl smallint := 0;
  v_seat_a uuid;
  v_seat_b uuid;
  v_bye_id uuid;
  v_cand uuid;
  v_cand_idx integer;
  v_chosen_idx integer;
  v_bracket_size integer;
  v_byes integer;
  v_pairs integer;
  v_idx integer;
  v_prev_winners uuid[];
  v_rr_list uuid[];
  v_rr_m integer;
  v_rr_rot integer;
  v_rr_slot uuid[];
  v_pod_rec record;
  v_pod_num smallint := 0;
  v_last_pod_idx integer := -1;
  v_seat_pos smallint := 0;
  v_a_dropped boolean;
  v_b_dropped boolean;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'not_found'));
  END IF;
  IF ev.state <> 'running' OR ev.tournament_structure = 'single_match' THEN
    RETURN jsonb_build_object('status', 'skipped', 'reason', 'not_running_multi_round');
  END IF;

  v_round := greatest(coalesce(ev.current_round, 1), 1)::smallint;
  IF ev.current_round < 1 THEN
    UPDATE app.event SET current_round = v_round WHERE id = p_event_id;
  END IF;

  -- Idempotency check.
  IF ev.tournament_structure = 'multiplayer_pods' THEN
    SELECT count(*)::integer INTO v_existing
    FROM app.event_pod_seat
    WHERE event_id = p_event_id AND round_number = v_round;
    IF v_existing > 0 THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'alreadyGenerated', true, 'round', v_round, 'count', v_existing
      ));
    END IF;
  ELSE
    SELECT count(*)::integer INTO v_existing
    FROM app.event_pairing
    WHERE event_id = p_event_id AND round_number = v_round;
    IF v_existing > 0 THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'alreadyGenerated', true, 'round', v_round, 'count', v_existing
      ));
    END IF;
  END IF;

  -- Active non-dropped participants.
  SELECT array_agg(ep.id ORDER BY ep.match_points DESC, ep.game_wins DESC, ep.game_losses ASC, ep.seat_index ASC, ep.id ASC)
  INTO v_active
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id AND NOT ep.dropped;

  v_active_count := coalesce(cardinality(v_active), 0);
  IF v_active_count = 0 THEN
    RETURN jsonb_build_object('status', 'skipped', 'reason', 'no_active_participants');
  END IF;

  -- Normalize total_rounds on Round 1 if left at default 1 for multi-round events.
  v_total_rounds := ev.total_rounds;
  IF v_round = 1 AND v_total_rounds <= 1 AND v_active_count > 2 THEN
    v_total_rounds := CASE ev.tournament_structure
      WHEN 'swiss' THEN least(greatest(ceil(log(2.0, v_active_count::numeric))::integer, 1), 9)::smallint
      WHEN 'single_elimination' THEN least(greatest(ceil(log(2.0, v_active_count::numeric))::integer, 1), 16)::smallint
      WHEN 'round_robin' THEN least(CASE WHEN mod(v_active_count, 2) = 0 THEN v_active_count - 1 ELSE v_active_count END, 16)::smallint
      ELSE greatest(v_total_rounds, 1)
    END;
    UPDATE app.event SET total_rounds = v_total_rounds WHERE id = p_event_id;
  END IF;

  -- -------------------------------------------------------------------------
  -- Structure 1: Commander Pods (multiplayer_pods)
  -- -------------------------------------------------------------------------
  IF ev.tournament_structure = 'multiplayer_pods' THEN
    FOR v_pod_rec IN
      SELECT ep.id, coalesce(ep.pod_index, 0) AS p_idx
      FROM app.event_participant ep
      WHERE ep.event_id = p_event_id AND NOT ep.dropped
      ORDER BY coalesce(ep.pod_index, 0) ASC, ep.seat_index ASC, ep.id ASC
    LOOP
      IF v_pod_rec.p_idx <> v_last_pod_idx THEN
        v_pod_num := v_pod_num + 1;
        v_seat_pos := 0;
        v_last_pod_idx := v_pod_rec.p_idx;
      ELSE
        v_seat_pos := v_seat_pos + 1;
      END IF;
      INSERT INTO app.event_pod_seat (
        event_id, round_number, pod_number, seat_position, participant_id, state
      ) VALUES (
        p_event_id, v_round, v_pod_num, v_seat_pos, v_pod_rec.id, 'pending'
      );
      v_created := v_created + 1;
    END LOOP;

    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'round', v_round, 'pods', v_pod_num, 'seats', v_created
    ));
  END IF;

  -- -------------------------------------------------------------------------
  -- Structure 2: Single Elimination
  -- -------------------------------------------------------------------------
  IF ev.tournament_structure = 'single_elimination' THEN
    IF v_round = 1 THEN
      SELECT array_agg(ep.id ORDER BY ep.seat_index ASC, ep.id ASC)
      INTO v_active
      FROM app.event_participant ep
      WHERE ep.event_id = p_event_id AND NOT ep.dropped;
      v_active_count := coalesce(cardinality(v_active), 0);

      v_bracket_size := 1;
      WHILE v_bracket_size < v_active_count LOOP
        v_bracket_size := v_bracket_size * 2;
      END LOOP;
      v_byes := v_bracket_size - v_active_count;
      v_pairs := (v_active_count - v_byes) / 2;

      -- Top seeds receive Round 1 byes.
      FOR v_idx IN 1..v_byes LOOP
        v_tbl := v_tbl + 1;
        v_bye_id := v_active[v_idx];
        INSERT INTO app.event_pairing (
          event_id, round_number, table_number,
          participant_a_id, participant_b_id, is_bye,
          state, winner_participant_id, a_game_wins, b_game_wins, completed_at
        ) VALUES (
          p_event_id, v_round, v_tbl,
          v_bye_id, NULL, true,
          'completed', v_bye_id, 2, 0, clock_timestamp()
        );
        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2
        WHERE id = v_bye_id;
        v_created := v_created + 1;
      END LOOP;

      -- Remaining seeds pair high vs low.
      FOR v_idx IN 1..v_pairs LOOP
        v_tbl := v_tbl + 1;
        v_seat_a := v_active[v_byes + v_idx];
        v_seat_b := v_active[v_active_count - v_idx + 1];
        INSERT INTO app.event_pairing (
          event_id, round_number, table_number,
          participant_a_id, participant_b_id, is_bye, state
        ) VALUES (
          p_event_id, v_round, v_tbl,
          v_seat_a, v_seat_b, false, 'pending'
        );
        v_created := v_created + 1;
      END LOOP;
    ELSE
      -- Round r > 1: pair adjacent Round (r-1) winners in bracket order.
      SELECT array_agg(p.winner_participant_id ORDER BY p.table_number ASC)
      INTO v_prev_winners
      FROM app.event_pairing p
      WHERE p.event_id = p_event_id
        AND p.round_number = v_round - 1
        AND p.winner_participant_id IS NOT NULL;

      IF v_prev_winners IS NULL OR cardinality(v_prev_winners) < 2 THEN
        RETURN jsonb_build_object('status', 'skipped', 'reason', 'bracket_decided');
      END IF;

      v_idx := 1;
      WHILE v_idx <= cardinality(v_prev_winners) LOOP
        v_tbl := v_tbl + 1;
        v_seat_a := v_prev_winners[v_idx];
        v_seat_b := CASE WHEN v_idx + 1 <= cardinality(v_prev_winners) THEN v_prev_winners[v_idx + 1] ELSE NULL END;

        SELECT dropped INTO v_a_dropped FROM app.event_participant WHERE id = v_seat_a;
        IF v_seat_b IS NOT NULL THEN
          SELECT dropped INTO v_b_dropped FROM app.event_participant WHERE id = v_seat_b;
        ELSE
          v_b_dropped := true;
        END IF;

        IF v_seat_b IS NULL OR (NOT coalesce(v_a_dropped, false) AND coalesce(v_b_dropped, false)) THEN
          INSERT INTO app.event_pairing (
            event_id, round_number, table_number,
            participant_a_id, participant_b_id, is_bye,
            state, winner_participant_id, a_game_wins, b_game_wins, completed_at
          ) VALUES (
            p_event_id, v_round, v_tbl,
            v_seat_a, v_seat_b, (v_seat_b IS NULL),
            'completed', v_seat_a, 2, 0, clock_timestamp()
          );
          UPDATE app.event_participant
          SET match_points = match_points + 3,
              matches_played = matches_played + 1,
              game_wins = game_wins + 2
          WHERE id = v_seat_a;
        ELSIF coalesce(v_a_dropped, false) AND NOT coalesce(v_b_dropped, false) THEN
          INSERT INTO app.event_pairing (
            event_id, round_number, table_number,
            participant_a_id, participant_b_id, is_bye,
            state, winner_participant_id, a_game_wins, b_game_wins, completed_at
          ) VALUES (
            p_event_id, v_round, v_tbl,
            v_seat_a, v_seat_b, false,
            'completed', v_seat_b, 0, 2, clock_timestamp()
          );
          UPDATE app.event_participant
          SET match_points = match_points + 3,
              matches_played = matches_played + 1,
              game_wins = game_wins + 2
          WHERE id = v_seat_b;
        ELSIF coalesce(v_a_dropped, false) AND coalesce(v_b_dropped, false) THEN
          INSERT INTO app.event_pairing (
            event_id, round_number, table_number,
            participant_a_id, participant_b_id, is_bye,
            state, is_draw, completed_at
          ) VALUES (
            p_event_id, v_round, v_tbl,
            v_seat_a, v_seat_b, false,
            'completed', true, clock_timestamp()
          );
        ELSE
          INSERT INTO app.event_pairing (
            event_id, round_number, table_number,
            participant_a_id, participant_b_id, is_bye, state
          ) VALUES (
            p_event_id, v_round, v_tbl,
            v_seat_a, v_seat_b, false, 'pending'
          );
        END IF;
        v_created := v_created + 1;
        v_idx := v_idx + 2;
      END LOOP;
    END IF;

    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'round', v_round, 'pairings', v_created
    ));
  END IF;

  -- -------------------------------------------------------------------------
  -- Structure 3: Round Robin (deterministic circle method)
  -- -------------------------------------------------------------------------
  IF ev.tournament_structure = 'round_robin' THEN
    SELECT array_agg(ep.id ORDER BY ep.seat_index ASC, ep.id ASC)
    INTO v_rr_list
    FROM app.event_participant ep
    WHERE ep.event_id = p_event_id;

    v_rr_m := coalesce(cardinality(v_rr_list), 0);
    IF v_rr_m < 2 THEN
      RETURN jsonb_build_object('status', 'skipped', 'reason', 'insufficient_participants');
    END IF;
    IF mod(v_rr_m, 2) = 1 THEN
      v_rr_list := array_append(v_rr_list, NULL::uuid);
      v_rr_m := v_rr_m + 1;
    END IF;

    -- Build rotated slot order for v_round: slot[1] stays fixed, slots 2..M rotate.
    v_rr_rot := mod(v_round - 1, v_rr_m - 1);
    v_rr_slot := ARRAY[v_rr_list[1]];
    FOR v_idx IN 2..v_rr_m LOOP
      -- 0-based position in rotating ring of size (M-1)
      v_rr_slot := array_append(
        v_rr_slot,
        v_rr_list[2 + mod((v_idx - 2) + v_rr_rot, v_rr_m - 1)]
      );
    END LOOP;

    FOR v_idx IN 1..(v_rr_m / 2) LOOP
      v_seat_a := v_rr_slot[v_idx];
      v_seat_b := v_rr_slot[v_rr_m - v_idx + 1];
      IF v_seat_a IS NULL AND v_seat_b IS NULL THEN
        CONTINUE;
      END IF;
      IF v_seat_a IS NULL THEN
        v_seat_a := v_seat_b;
        v_seat_b := NULL;
      END IF;

      SELECT dropped INTO v_a_dropped FROM app.event_participant WHERE id = v_seat_a;
      IF v_seat_b IS NOT NULL THEN
        SELECT dropped INTO v_b_dropped FROM app.event_participant WHERE id = v_seat_b;
      ELSE
        v_b_dropped := true;
      END IF;

      IF coalesce(v_a_dropped, false) AND (v_seat_b IS NULL OR coalesce(v_b_dropped, false)) THEN
        CONTINUE;
      END IF;

      v_tbl := v_tbl + 1;
      IF v_seat_b IS NULL OR (NOT coalesce(v_a_dropped, false) AND coalesce(v_b_dropped, false)) THEN
        INSERT INTO app.event_pairing (
          event_id, round_number, table_number,
          participant_a_id, participant_b_id, is_bye,
          state, winner_participant_id, a_game_wins, b_game_wins, completed_at
        ) VALUES (
          p_event_id, v_round, v_tbl,
          v_seat_a, v_seat_b, (v_seat_b IS NULL),
          'completed', v_seat_a, 2, 0, clock_timestamp()
        );
        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2
        WHERE id = v_seat_a;
      ELSIF coalesce(v_a_dropped, false) AND NOT coalesce(v_b_dropped, false) THEN
        INSERT INTO app.event_pairing (
          event_id, round_number, table_number,
          participant_a_id, participant_b_id, is_bye,
          state, winner_participant_id, a_game_wins, b_game_wins, completed_at
        ) VALUES (
          p_event_id, v_round, v_tbl,
          v_seat_a, v_seat_b, false,
          'completed', v_seat_b, 0, 2, clock_timestamp()
        );
        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2
        WHERE id = v_seat_b;
      ELSE
        INSERT INTO app.event_pairing (
          event_id, round_number, table_number,
          participant_a_id, participant_b_id, is_bye, state
        ) VALUES (
          p_event_id, v_round, v_tbl,
          v_seat_a, v_seat_b, false, 'pending'
        );
      END IF;
      v_created := v_created + 1;
    END LOOP;

    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'round', v_round, 'pairings', v_created
    ));
  END IF;

  -- -------------------------------------------------------------------------
  -- Structure 4: Swiss (standings-ordered, no-rematch greedy + lowest-seed bye)
  -- -------------------------------------------------------------------------
  v_remaining := v_active;
  v_bye_id := NULL;
  IF mod(cardinality(v_remaining), 2) = 1 THEN
    FOR v_idx IN REVERSE cardinality(v_remaining)..1 LOOP
      IF NOT EXISTS (
        SELECT 1 FROM app.event_pairing ep
        WHERE ep.event_id = p_event_id
          AND ep.is_bye
          AND ep.participant_a_id = v_remaining[v_idx]
      ) THEN
        v_bye_id := v_remaining[v_idx];
        v_remaining := v_remaining[1:v_idx-1] || v_remaining[v_idx+1:cardinality(v_remaining)];
        EXIT;
      END IF;
    END LOOP;
    IF v_bye_id IS NULL THEN
      v_bye_id := v_remaining[cardinality(v_remaining)];
      v_remaining := v_remaining[1:cardinality(v_remaining)-1];
    END IF;
  END IF;

  WHILE cardinality(v_remaining) >= 2 LOOP
    v_seat_a := v_remaining[1];
    v_chosen_idx := 2;

    FOR v_cand_idx IN 2..cardinality(v_remaining) LOOP
      v_cand := v_remaining[v_cand_idx];
      IF NOT EXISTS (
        SELECT 1 FROM app.event_pairing ep
        WHERE ep.event_id = p_event_id
          AND NOT ep.is_bye
          AND (
            (ep.participant_a_id = v_seat_a AND ep.participant_b_id = v_cand)
            OR (ep.participant_a_id = v_cand AND ep.participant_b_id = v_seat_a)
          )
      ) THEN
        v_chosen_idx := v_cand_idx;
        EXIT;
      END IF;
    END LOOP;

    v_seat_b := v_remaining[v_chosen_idx];
    v_remaining := v_remaining[2:v_chosen_idx-1] || v_remaining[v_chosen_idx+1:cardinality(v_remaining)];

    v_tbl := v_tbl + 1;
    INSERT INTO app.event_pairing (
      event_id, round_number, table_number,
      participant_a_id, participant_b_id, is_bye, state
    ) VALUES (
      p_event_id, v_round, v_tbl,
      v_seat_a, v_seat_b, false, 'pending'
    );
    v_created := v_created + 1;
  END LOOP;

  IF v_bye_id IS NOT NULL THEN
    v_tbl := v_tbl + 1;
    INSERT INTO app.event_pairing (
      event_id, round_number, table_number,
      participant_a_id, participant_b_id, is_bye,
      state, winner_participant_id, a_game_wins, b_game_wins, completed_at
    ) VALUES (
      p_event_id, v_round, v_tbl,
      v_bye_id, NULL, true,
      'completed', v_bye_id, 2, 0, clock_timestamp()
    );
    UPDATE app.event_participant
    SET match_points = match_points + 3,
        matches_played = matches_played + 1,
        game_wins = game_wins + 2
    WHERE id = v_bye_id;
    v_created := v_created + 1;
  END IF;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'round', v_round, 'pairings', v_created
  ));
END $$;

REVOKE ALL ON FUNCTION app.generate_event_round_pairings(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.generate_event_round_pairings(uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 3. Automatic Round 1 pairing trigger & general Limited deckbuilding transition
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trg_generate_round1_pairings_on_start()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  IF NEW.state = 'running'
     AND OLD.state IS DISTINCT FROM 'running'
     AND NEW.tournament_structure <> 'single_match' THEN
    PERFORM app.generate_event_round_pairings(NEW.id);
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.trg_generate_round1_pairings_on_start()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DROP TRIGGER IF EXISTS event_generate_round1_pairings ON app.event;
CREATE TRIGGER event_generate_round1_pairings
  AFTER UPDATE OF state ON app.event
  FOR EACH ROW
  WHEN (OLD.state IS DISTINCT FROM 'running' AND NEW.state = 'running' AND NEW.tournament_structure <> 'single_match')
  EXECUTE FUNCTION app.trg_generate_round1_pairings_on_start();

-- Transition any Limited event in deckbuilding -> running once all non-dropped
-- participants have submitted a deck (generalizing start_ready_phantom).
CREATE OR REPLACE FUNCTION app.trg_start_ready_limited_event()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  UPDATE app.event e
  SET state = 'running',
      current_round = greatest(coalesce(e.current_round, 0), 1),
      started_at = coalesce(e.started_at, clock_timestamp())
  WHERE e.id = NEW.event_id
    AND e.state = 'deckbuilding'
    AND e.card_source IN ('booster_draft', 'cube_draft', 'sealed_deck', 'prerelease_sealed', 'cube_sealed')
    AND NOT EXISTS (
      SELECT 1 FROM app.event_participant p
      WHERE p.event_id = e.id
        AND NOT p.dropped
        AND p.deck_revision_id IS NULL
    );
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.trg_start_ready_limited_event()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DROP TRIGGER IF EXISTS event_limited_decks_ready ON app.event_participant;
CREATE TRIGGER event_limited_decks_ready
  AFTER UPDATE OF deck_revision_id ON app.event_participant
  FOR EACH ROW
  WHEN (OLD.deck_revision_id IS NULL AND NEW.deck_revision_id IS NOT NULL)
  EXECUTE FUNCTION app.trg_start_ready_limited_event();

-- ---------------------------------------------------------------------------
-- 4. Pending pairing / pod discovery and room provisioning for the supervisor
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_pending_event_pairings_to_launch(
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  WITH clamped AS (
    SELECT least(greatest(coalesce(p_limit, 32), 1), 64) AS lim
  ),
  pairings AS (
    SELECT
      ep.event_id,
      ep.id AS pairing_id,
      NULL::smallint AS pod_number,
      ep.round_number,
      coalesce(f.key, '') AS format_key,
      e.play_mode,
      e.origin,
      e.is_ranked,
      (pa.controller_kind <> 'human' OR pb.controller_kind <> 'human') AS has_ai,
      ep.created_at,
      ep.id AS sort_id
    FROM app.event_pairing ep
    JOIN app.event e ON e.id = ep.event_id
    LEFT JOIN app.format f ON f.id = e.format_id
    JOIN app.event_participant pa ON pa.id = ep.participant_a_id
    JOIN app.event_participant pb ON pb.id = ep.participant_b_id
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
      AND ep.round_number = e.current_round
      AND NOT ep.is_bye
      AND ep.match_id IS NULL
      AND ep.state IN ('pending', 'checkin')
      AND NOT pa.dropped
      AND NOT pb.dropped
      AND (pa.controller_kind = 'human' OR pb.controller_kind = 'human')
  ),
  pods AS (
    SELECT
      ps.event_id,
      NULL::uuid AS pairing_id,
      ps.pod_number,
      ps.round_number,
      coalesce(f.key, '') AS format_key,
      e.play_mode,
      e.origin,
      e.is_ranked,
      bool_or(p.controller_kind <> 'human') AS has_ai,
      min(ps.created_at) AS created_at,
      min(ps.id::text)::uuid AS sort_id
    FROM app.event_pod_seat ps
    JOIN app.event e ON e.id = ps.event_id
    LEFT JOIN app.format f ON f.id = e.format_id
    JOIN app.event_participant p ON p.id = ps.participant_id
    WHERE e.state = 'running'
      AND e.tournament_structure = 'multiplayer_pods'
      AND ps.round_number = e.current_round
      AND ps.match_id IS NULL
      AND ps.state IN ('pending', 'checkin')
      AND NOT p.dropped
    GROUP BY ps.event_id, ps.pod_number, ps.round_number, f.key, e.play_mode, e.origin, e.is_ranked
    HAVING count(*) >= 2
       AND bool_or(p.controller_kind = 'human')
  ),
  combined AS (
    SELECT * FROM pairings
    UNION ALL
    SELECT * FROM pods
  )
  SELECT jsonb_build_object(
    'items',
    coalesce(
      (
        SELECT jsonb_agg(jsonb_build_object(
          'eventId', c.event_id,
          'pairingId', c.pairing_id,
          'podNumber', c.pod_number,
          'roundNumber', c.round_number,
          'formatKey', c.format_key,
          'playMode', c.play_mode,
          'origin', c.origin,
          'isRanked', c.is_ranked,
          'hasAi', c.has_ai
        ) ORDER BY c.created_at ASC, c.sort_id ASC)
        FROM (
          SELECT * FROM combined
          ORDER BY created_at ASC, sort_id ASC
          LIMIT (SELECT lim FROM clamped)
        ) c
      ),
      '[]'::jsonb
    )
  );
$$;

REVOKE ALL ON FUNCTION app.read_pending_event_pairings_to_launch(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_pending_event_pairings_to_launch(integer) TO service_role;

CREATE OR REPLACE FUNCTION app.provision_event_pairing_room(
  p_event_id uuid,
  p_pairing_id uuid DEFAULT NULL,
  p_pod_number smallint DEFAULT NULL,
  p_profile_id uuid DEFAULT NULL,
  p_legality uuid DEFAULT NULL,
  p_release uuid DEFAULT NULL,
  p_structure text DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  ev app.event;
  v_format_key text;
  v_pairing app.event_pairing;
  v_seat_ids uuid[];
  v_seat_count integer;
  v_ai_count integer := 0;
  v_distinct_humans integer := 0;
  v_has_teams boolean := false;
  v_all_human boolean := false;
  v_host_id uuid;
  v_room_id uuid;
  v_lobby app.room;
  v_launched app.match;
  v_profile app.table_profile_revision;
  v_profile_id uuid;
  v_structure text;
  v_competitive boolean := false;
  v_pid uuid;
  v_ep app.event_participant;
  v_idx integer := 0;
  v_bot app.room_slot;
  v_selected uuid;
  v_target_bracket integer;
  v_used_revs uuid[];
  v_used_cmds uuid[];
  v_pool_pick jsonb;
  v_res jsonb;
  v_human_slot record;
  v_pool_counts jsonb;
BEGIN
  IF p_event_id IS NULL OR ((p_pairing_id IS NULL) = (p_pod_number IS NULL)) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'pairing_or_pod_required'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure = 'single_match' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;
  IF ev.format_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('format', 'missing'));
  END IF;
  SELECT key INTO v_format_key FROM app.format WHERE id = ev.format_id;

  IF p_pairing_id IS NOT NULL THEN
    SELECT * INTO v_pairing
    FROM app.event_pairing
    WHERE id = p_pairing_id AND event_id = p_event_id
    FOR UPDATE;
    IF NOT FOUND OR v_pairing.is_bye OR v_pairing.state IN ('completed', 'canceled') THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'completed'));
    END IF;
    IF v_pairing.match_id IS NOT NULL THEN
      SELECT * INTO v_launched FROM app.match WHERE id = v_pairing.match_id;
      IF FOUND THEN
        IF v_launched.state = 'active' AND v_launched.current_game_id IS NOT NULL THEN
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
            'phase', 'active', 'matchId', v_launched.id, 'gameId', v_launched.current_game_id
          ));
        ELSIF v_launched.state = 'ready' AND v_launched.reserved_game_id IS NOT NULL THEN
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
            'phase', 'reserved', 'matchId', v_launched.id, 'gameId', v_launched.reserved_game_id
          ));
        ELSE
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'completed'));
        END IF;
      END IF;
    END IF;
    v_seat_ids := ARRAY[v_pairing.participant_a_id, v_pairing.participant_b_id];
    v_room_id := v_pairing.backing_room_id;
  ELSE
    SELECT
      array_agg(ps.participant_id ORDER BY ps.seat_position ASC),
      max(ps.match_id::text)::uuid,
      max(ps.backing_room_id::text)::uuid
    INTO v_seat_ids, v_launched.id, v_room_id
    FROM app.event_pod_seat ps
    WHERE ps.event_id = p_event_id
      AND ps.round_number = ev.current_round
      AND ps.pod_number = p_pod_number
      AND ps.state NOT IN ('completed', 'canceled');

    IF v_seat_ids IS NULL OR cardinality(v_seat_ids) < 2 THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'completed'));
    END IF;
    IF v_launched.id IS NOT NULL THEN
      SELECT * INTO v_launched FROM app.match WHERE id = v_launched.id;
      IF FOUND THEN
        IF v_launched.state = 'active' AND v_launched.current_game_id IS NOT NULL THEN
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
            'phase', 'active', 'matchId', v_launched.id, 'gameId', v_launched.current_game_id
          ));
        ELSIF v_launched.state = 'ready' AND v_launched.reserved_game_id IS NOT NULL THEN
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
            'phase', 'reserved', 'matchId', v_launched.id, 'gameId', v_launched.reserved_game_id
          ));
        ELSE
          RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'completed'));
        END IF;
      END IF;
    END IF;
  END IF;

  v_seat_count := cardinality(v_seat_ids);
  SELECT
    count(*) FILTER (WHERE ep.controller_kind <> 'human')::integer,
    count(DISTINCT ep.account_id) FILTER (WHERE ep.controller_kind = 'human' AND ep.account_id IS NOT NULL)::integer,
    coalesce(bool_or(ep.team_ref IS NOT NULL), false)
  INTO v_ai_count, v_distinct_humans, v_has_teams
  FROM app.event_participant ep
  WHERE ep.event_id = ev.id
    AND ep.id = ANY(v_seat_ids)
    AND NOT ep.dropped;

  IF v_distinct_humans = 0 THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'all_ai'));
  END IF;

  SELECT ep.account_id INTO v_host_id
  FROM unnest(v_seat_ids) WITH ORDINALITY AS u(pid, ord)
  JOIN app.event_participant ep ON ep.id = u.pid
  WHERE ep.controller_kind = 'human' AND ep.account_id IS NOT NULL
  ORDER BY u.ord ASC
  LIMIT 1;

  v_all_human := (v_ai_count = 0 AND v_distinct_humans = v_seat_count);

  -- Choose match structure.
  IF p_structure IN ('bo1', 'bo3') THEN
    v_structure := p_structure;
  ELSIF v_format_key = 'commander' OR v_seat_count > 2 THEN
    v_structure := 'bo1';
  ELSE
    -- Prefer BO1 when any AI is present or in casual/single-game profiles; BO3 for competitive 2p if profile supports it.
    SELECT CASE
      WHEN tpr.revision_ref LIKE '%bo3%' THEN 'bo3'
      ELSE 'bo1'
    END INTO v_structure
    FROM app.table_profile_revision tpr
    WHERE tpr.id = coalesce(p_profile_id, ev.table_profile_revision_id);
    v_structure := coalesce(v_structure, 'bo1');
  END IF;
  IF v_seat_count <> 2 THEN
    v_structure := 'bo1';
  END IF;

  -- Resolve profile.
  v_profile_id := coalesce(p_profile_id, ev.table_profile_revision_id);
  IF p_profile_id IS NULL THEN
    IF v_format_key = 'commander' THEN
      IF ev.origin = 'system_scheduled' AND ev.play_mode = 'collection' AND ev.is_ranked
         AND v_all_human AND v_seat_count = 4 AND NOT v_has_teams THEN
        SELECT tpr.id INTO v_profile_id
        FROM app.table_profile_revision tpr
        WHERE tpr.key = 'commander_ffa'
          AND tpr.revision_ref = 'commander-ranked-bo1-v1'
          AND tpr.minimum_seats = 4 AND tpr.seat_capacity = 4
        LIMIT 1;
      ELSE
        SELECT tpr.id INTO v_profile_id
        FROM app.table_profile_revision tpr
        WHERE tpr.key = 'commander_ffa'
          AND tpr.revision_ref <> 'commander-ranked-bo1-v1'
          AND tpr.admission_qualification_ref IS NOT NULL
          AND v_seat_count BETWEEN tpr.minimum_seats AND tpr.seat_capacity
        ORDER BY (tpr.id = ev.table_profile_revision_id) DESC, tpr.id ASC
        LIMIT 1;
      END IF;
    ELSIF v_seat_count = 2 THEN
      SELECT tpr.id INTO v_profile_id
      FROM app.table_profile_revision tpr
      WHERE tpr.key = 'duel_1v1'
        AND tpr.admission_qualification_ref IS NOT NULL
        AND (
          tpr.revision_ref = v_format_key || '-ranked-' || v_structure || '-v1'
          OR tpr.id = ev.table_profile_revision_id
        )
      ORDER BY (tpr.revision_ref = v_format_key || '-ranked-' || v_structure || '-v1') DESC,
               (tpr.id = ev.table_profile_revision_id) DESC,
               tpr.id ASC
      LIMIT 1;
      v_profile_id := coalesce(v_profile_id, ev.table_profile_revision_id);
    END IF;
  END IF;

  SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'unavailable'));
  END IF;

  v_competitive := (
    ev.origin = 'system_scheduled'
    AND ev.play_mode = 'collection'
    AND ev.is_ranked
    AND v_all_human
    AND (
      v_format_key <> 'commander'
      OR (v_seat_count = 4 AND NOT v_has_teams AND v_profile.revision_ref = 'commander-ranked-bo1-v1')
    )
  );

  -- Create or reload backing room.
  IF v_room_id IS NOT NULL THEN
    SELECT * INTO v_lobby FROM app.room WHERE id = v_room_id FOR NO KEY UPDATE;
    SELECT * INTO v_launched FROM app.match WHERE room_id = v_lobby.id LIMIT 1;
    IF FOUND THEN
      IF v_launched.state = 'active' AND v_launched.current_game_id IS NOT NULL THEN
        RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
          'phase', 'active', 'matchId', v_launched.id, 'gameId', v_launched.current_game_id
        ));
      ELSIF v_launched.state = 'ready' AND v_launched.reserved_game_id IS NOT NULL THEN
        RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
          'phase', 'reserved', 'matchId', v_launched.id, 'gameId', v_launched.reserved_game_id
        ));
      ELSE
        RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'completed'));
      END IF;
    END IF;
  END IF;

  IF v_lobby.id IS NULL THEN
    INSERT INTO app.room (
      scheduled_event_id,
      tournament_event_id,
      host_id,
      format_id,
      profile_id,
      mode,
      visibility,
      competitive,
      structure,
      state,
      revision,
      target_seat_count,
      allow_custom_cards,
      share_host_decks
    ) VALUES (
      CASE WHEN ev.origin = 'system_scheduled' THEN ev.id ELSE NULL END,
      CASE WHEN ev.origin <> 'system_scheduled' THEN ev.id ELSE NULL END,
      v_host_id,
      ev.format_id,
      v_profile.id,
      ev.play_mode,
      'private',
      v_competitive,
      v_structure,
      'lobby',
      0,
      v_seat_count,
      (ev.allow_custom_cards AND ev.play_mode = 'open' AND NOT v_competitive),
      (ev.share_host_decks AND ev.play_mode = 'open' AND NOT v_competitive)
    )
    RETURNING * INTO v_lobby;

    v_idx := 0;
    FOREACH v_pid IN ARRAY v_seat_ids LOOP
      SELECT * INTO STRICT v_ep FROM app.event_participant WHERE id = v_pid;
      INSERT INTO app.room_slot (
        room_id,
        seat_index,
        account_id,
        sponsor_id,
        controller_kind,
        ai_tier,
        team_ref,
        deck_revision_id,
        ready
      ) VALUES (
        v_lobby.id,
        v_idx,
        CASE WHEN v_ep.controller_kind = 'human' THEN v_ep.account_id ELSE NULL END,
        CASE WHEN v_ep.controller_kind = 'ai' THEN v_host_id ELSE NULL END,
        v_ep.controller_kind,
        CASE WHEN v_ep.controller_kind = 'ai' THEN coalesce(v_ep.ai_tier, 'advanced') ELSE 'normal' END,
        v_ep.team_ref,
        v_ep.deck_revision_id,
        (v_ep.controller_kind = 'human')
      );
      v_idx := v_idx + 1;
    END LOOP;

    IF p_pairing_id IS NOT NULL THEN
      UPDATE app.event_pairing
      SET backing_room_id = v_lobby.id,
          state = CASE WHEN state = 'pending' THEN 'checkin' ELSE state END
      WHERE id = p_pairing_id;
    ELSE
      UPDATE app.event_pod_seat
      SET backing_room_id = v_lobby.id,
          state = CASE WHEN state = 'pending' THEN 'checkin' ELSE state END
      WHERE event_id = p_event_id
        AND round_number = ev.current_round
        AND pod_number = p_pod_number;
    END IF;
  END IF;

  -- Seal Limited seat pools from app.event_card_pool when launching Limited rounds.
  IF v_format_key IN ('draft', 'sealed', 'cube') AND p_release IS NOT NULL THEN
    FOR v_human_slot IN
      SELECT rs.id AS slot_id, rs.account_id, rs.deck_revision_id, ep.id AS participant_id
      FROM app.room_slot rs
      JOIN app.event_participant ep
        ON ep.event_id = ev.id
       AND ep.account_id = rs.account_id
       AND NOT ep.dropped
      WHERE rs.room_id = v_lobby.id
        AND rs.retired_at IS NULL
        AND rs.controller_kind = 'human'
        AND rs.deck_revision_id IS NOT NULL
        AND NOT EXISTS (
          SELECT 1 FROM app.limited_match_seat_pool lp
          WHERE lp.room_id = v_lobby.id AND lp.account_id = rs.account_id
        )
    LOOP
      SELECT jsonb_object_agg(printing_id::text, total_qty::text)
      INTO v_pool_counts
      FROM (
        SELECT cp.printing_id, sum(cp.quantity)::integer AS total_qty
        FROM app.event_card_pool cp
        WHERE cp.event_id = ev.id
          AND cp.participant_id = v_human_slot.participant_id
          AND cp.printing_id IS NOT NULL
        GROUP BY cp.printing_id
      ) q;

      IF v_pool_counts IS NOT NULL AND v_pool_counts <> '{}'::jsonb THEN
        BEGIN
          PERFORM app.seal_limited_match_seat_pool(
            v_lobby.id,
            v_human_slot.slot_id,
            v_human_slot.deck_revision_id,
            p_release,
            v_pool_counts
          );
        EXCEPTION WHEN OTHERS THEN
          -- Non-pilot Open Play Limited rooms or partial catalog pools degrade safely.
          NULL;
        END;
      END IF;
    END LOOP;
  END IF;

  -- Bootstrap AI seats if any are present in this room.
  IF v_format_key = 'commander' THEN
    SELECT coalesce(ev.commander_bracket, round(avg(greatest(a.deterministic_floor, a.assessed_bracket))), 2)::int
      INTO v_target_bracket
    FROM app.room_slot s
    JOIN app.deck_bracket_assessment a ON a.deck_revision_id = s.deck_revision_id
    WHERE s.room_id = v_lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'human';
  ELSE
    v_target_bracket := NULL;
  END IF;

  FOR v_bot IN
    SELECT s.*
    FROM app.room_slot s
    WHERE s.room_id = v_lobby.id
      AND s.retired_at IS NULL
      AND s.controller_kind = 'ai'
    ORDER BY s.seat_index ASC
  LOOP
    IF EXISTS (
      SELECT 1 FROM app.ai_runner_binding b
      WHERE b.room_slot_id = v_bot.id AND b.desired_state = 'running'
    ) THEN
      CONTINUE;
    END IF;

    v_selected := v_bot.deck_revision_id;
    IF v_selected IS NULL THEN
      SELECT coalesce(array_agg(DISTINCT other.deck_revision_id), ARRAY[]::uuid[])
      INTO v_used_revs
      FROM app.room_slot other
      WHERE other.room_id = v_lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      SELECT coalesce(array_agg(DISTINCT cmd.definition_id), ARRAY[]::uuid[])
      INTO v_used_cmds
      FROM app.room_slot other
      JOIN app.deck_entry cmd ON cmd.revision_id = other.deck_revision_id AND cmd.section = 'commander'
      WHERE other.room_id = v_lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      v_pool_pick := app.select_ai_pool_deck(jsonb_build_object(
        'formatId', ev.format_id,
        'playMode', ev.play_mode,
        'legalityRevisionId', p_legality,
        'releaseId', p_release,
        'targetBracket', v_target_bracket,
        'exactBracket', (v_format_key = 'commander' AND ev.commander_bracket IS NOT NULL),
        'excludeRevisionIds', to_jsonb(v_used_revs),
        'excludeCommanderDefinitionIds', to_jsonb(v_used_cmds)
      ));
      IF coalesce((v_pool_pick->>'found')::boolean, false) THEN
        v_selected := (v_pool_pick->>'deckRevisionId')::uuid;
      END IF;
    END IF;

    IF v_selected IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('botDeck', 'unavailable'));
    END IF;

    v_res := app.bootstrap_ai_slot(v_lobby.host_id, v_bot.id, v_lobby.revision, v_selected, gen_random_uuid());
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN
      RETURN v_res;
    END IF;
    SELECT * INTO v_lobby FROM app.room WHERE id = v_lobby.id;
  END LOOP;

  IF EXISTS (
    SELECT 1 FROM app.room_slot s
    WHERE s.room_id = v_lobby.id
      AND s.retired_at IS NULL
      AND s.controller_kind = 'ai'
      AND NOT app.ai_slot_ready(s.id)
  ) THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'preparing'));
  END IF;

  -- Check all seats have a deck before moving to countdown.
  IF EXISTS (
    SELECT 1 FROM app.room_slot s
    WHERE s.room_id = v_lobby.id
      AND s.retired_at IS NULL
      AND s.deck_revision_id IS NULL
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'missing_deck_revision'));
  END IF;

  IF v_lobby.state = 'lobby' THEN
    UPDATE app.room_slot
    SET ready = true
    WHERE room_id = v_lobby.id AND retired_at IS NULL AND controller_kind = 'human';

    UPDATE app.room
    SET state = 'countdown',
        countdown_at = clock_timestamp(),
        revision = revision + 1
    WHERE id = v_lobby.id
    RETURNING * INTO v_lobby;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'phase', 'ready',
      'roomId', v_lobby.id,
      'revision', v_lobby.revision::text,
      'formatKey', v_format_key,
      'structure', v_lobby.structure,
      'competitive', v_lobby.competitive,
      'profileId', v_lobby.profile_id
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.provision_event_pairing_room(uuid, uuid, smallint, uuid, uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.provision_event_pairing_room(uuid, uuid, smallint, uuid, uuid, uuid, text)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 5. Finalize a reserved tournament match (link match <-> pairing/pod + opening)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.finalize_event_pairing_match(
  p_event_id uuid,
  p_match_id uuid,
  p_game_id uuid,
  p_pairing_id uuid DEFAULT NULL,
  p_pod_number smallint DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  ev app.event;
  selection app.native_opening_selection;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  UPDATE app.match m
  SET event_id = p_event_id,
      event_pairing_id = coalesce(p_pairing_id, m.event_pairing_id)
  WHERE m.id = p_match_id
    AND (m.event_id IS NULL OR m.event_id = p_event_id)
    AND EXISTS (SELECT 1 FROM app.game g WHERE g.id = p_game_id AND g.match_id = m.id);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  IF p_pairing_id IS NOT NULL THEN
    UPDATE app.event_pairing
    SET match_id = p_match_id,
        state = CASE WHEN state IN ('pending', 'checkin') THEN 'active' ELSE state END
    WHERE id = p_pairing_id
      AND event_id = p_event_id
      AND (match_id IS NULL OR match_id = p_match_id);
  ELSIF p_pod_number IS NOT NULL THEN
    UPDATE app.event_pod_seat
    SET match_id = p_match_id,
        state = CASE WHEN state IN ('pending', 'checkin') THEN 'active' ELSE state END
    WHERE event_id = p_event_id
      AND round_number = ev.current_round
      AND pod_number = p_pod_number
      AND (match_id IS NULL OR match_id = p_match_id);
  END IF;

  INSERT INTO app.match_spectator_policy (
    match_id, allow_spectators, delay_seconds, organizer_zero_delay,
    reveal_hands_after_delay, broadcast_overlay_enabled
  ) VALUES (
    p_match_id,
    true,
    CASE
      WHEN ev.host_is_spectator OR ev.organizer_zero_delay THEN 0
      ELSE greatest(coalesce(ev.spectator_delay_seconds, 180), 180)
    END,
    (ev.host_is_spectator OR ev.organizer_zero_delay),
    true,
    true
  )
  ON CONFLICT (match_id) DO NOTHING;

  selection := app.ensure_native_opening_selection(p_game_id);
  IF selection.game_id IS NOT NULL AND selection.first_id IS NULL AND EXISTS (
    SELECT 1 FROM app.match_seat WHERE id = selection.chooser_id AND controller_kind = 'ai'
  ) THEN
    PERFORM app.native_opening_seat_choice(selection.chooser_id, p_game_id, true, NULL, NULL);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('matchId', p_match_id, 'gameId', p_game_id)
  );
END $$;

REVOKE ALL ON FUNCTION app.finalize_event_pairing_match(uuid, uuid, uuid, uuid, smallint)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.finalize_event_pairing_match(uuid, uuid, uuid, uuid, smallint)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 6. Advance or finalize a multi-round tournament (round progression + payouts)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.advance_or_finalize_event(
  p_event_id uuid
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  ev app.event;
  v_pending_human integer := 0;
  v_ai_rec record;
  v_ai_pod record;
  v_a_wins boolean;
  v_winner_id uuid;
  v_loser_id uuid;
  v_loser_games smallint;
  v_pod_members uuid[];
  v_pod_pick_idx integer;
  v_pod_index integer;
  v_active_count integer := 0;
  v_elim_winners integer := 0;
  v_next_round smallint;
  v_rankings jsonb;
  v_paying_humans integer := 0;
  v_base_pool numeric(78,0) := 0;
  v_bonus_pool numeric(78,0) := 0;
  v_prize_pool numeric(78,0) := 0;
  v_weights integer[];
  v_human_rec record;
  v_h_idx integer := 0;
  v_award numeric(78,0);
  v_allocated numeric(78,0) := 0;
  v_first_human_rank smallint := NULL;
  v_remainder numeric(78,0) := 0;
  v_payout_res jsonb;
  v_occ app.collection_scheduled_occurrence;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'missing');
  END IF;
  IF ev.state <> 'running' OR ev.tournament_structure = 'single_match' THEN
    RETURN jsonb_build_object('status', 'skipped', 'state', ev.state);
  END IF;
  IF ev.current_round < 1 THEN
    PERFORM app.generate_event_round_pairings(p_event_id);
    SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  END IF;

  -- Check if any human-involving pairing / pod in current_round is still unfinished.
  IF ev.tournament_structure = 'multiplayer_pods' THEN
    SELECT count(DISTINCT ps.pod_number)::integer INTO v_pending_human
    FROM app.event_pod_seat ps
    WHERE ps.event_id = p_event_id
      AND ps.round_number = ev.current_round
      AND ps.state NOT IN ('completed', 'canceled')
      AND EXISTS (
        SELECT 1 FROM app.event_pod_seat ps2
        JOIN app.event_participant ep ON ep.id = ps2.participant_id
        WHERE ps2.event_id = p_event_id
          AND ps2.round_number = ev.current_round
          AND ps2.pod_number = ps.pod_number
          AND ep.controller_kind = 'human'
          AND NOT ep.dropped
      );
  ELSE
    SELECT count(*)::integer INTO v_pending_human
    FROM app.event_pairing p
    LEFT JOIN app.event_participant pa ON pa.id = p.participant_a_id
    LEFT JOIN app.event_participant pb ON pb.id = p.participant_b_id
    WHERE p.event_id = p_event_id
      AND p.round_number = ev.current_round
      AND p.state NOT IN ('completed', 'canceled')
      AND (
        (pa.id IS NOT NULL AND pa.controller_kind = 'human' AND NOT pa.dropped)
        OR (pb.id IS NOT NULL AND pb.controller_kind = 'human' AND NOT pb.dropped)
      );
  END IF;

  IF v_pending_human > 0 THEN
    RETURN jsonb_build_object('status', 'waiting', 'round', ev.current_round, 'pendingHumanMatches', v_pending_human);
  END IF;

  -- All human matches in this round are finished: deterministically resolve any
  -- remaining all-AI pairings / pods so humans are never blocked by bot-vs-bot games.
  IF ev.tournament_structure = 'multiplayer_pods' THEN
    FOR v_ai_pod IN
      SELECT DISTINCT ps.pod_number
      FROM app.event_pod_seat ps
      WHERE ps.event_id = p_event_id
        AND ps.round_number = ev.current_round
        AND ps.state NOT IN ('completed', 'canceled')
      ORDER BY ps.pod_number ASC
    LOOP
      SELECT array_agg(ps.participant_id ORDER BY ps.seat_position ASC)
      INTO v_pod_members
      FROM app.event_pod_seat ps
      WHERE ps.event_id = p_event_id
        AND ps.round_number = ev.current_round
        AND ps.pod_number = v_ai_pod.pod_number;

      IF coalesce(cardinality(v_pod_members), 0) > 0 THEN
        v_pod_pick_idx := 1 + abs(mod(hashtext(p_event_id::text || ':' || ev.current_round::text || ':' || v_ai_pod.pod_number::text), cardinality(v_pod_members)));
        v_winner_id := v_pod_members[v_pod_pick_idx];

        UPDATE app.event_pod_seat
        SET state = 'completed',
            winner_participant_id = v_winner_id,
            is_draw = false,
            points_awarded = CASE WHEN participant_id = v_winner_id THEN 5 ELSE 0 END,
            completed_at = clock_timestamp()
        WHERE event_id = p_event_id
          AND round_number = ev.current_round
          AND pod_number = v_ai_pod.pod_number;

        SELECT ep.pod_index INTO v_pod_index
        FROM app.event_participant ep
        WHERE ep.id = v_winner_id;

        IF v_pod_index IS NOT NULL THEN
          PERFORM app.record_commander_pod_result(p_event_id, v_pod_index, v_winner_id);
        END IF;
      END IF;
    END LOOP;
  ELSE
    FOR v_ai_rec IN
      SELECT p.*
      FROM app.event_pairing p
      WHERE p.event_id = p_event_id
        AND p.round_number = ev.current_round
        AND p.state NOT IN ('completed', 'canceled')
      ORDER BY p.table_number ASC
    LOOP
      IF v_ai_rec.participant_b_id IS NULL THEN
        v_winner_id := v_ai_rec.participant_a_id;
        UPDATE app.event_pairing
        SET state = 'completed',
            winner_participant_id = v_winner_id,
            a_game_wins = 2, b_game_wins = 0, is_draw = false,
            completed_at = clock_timestamp()
        WHERE id = v_ai_rec.id;
        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2
        WHERE id = v_winner_id;
      ELSE
        v_a_wins := mod(abs(hashtext(v_ai_rec.id::text)), 2) = 0;
        v_loser_games := mod(abs(hashtext(v_ai_rec.id::text || ':g')), 2)::smallint;
        v_winner_id := CASE WHEN v_a_wins THEN v_ai_rec.participant_a_id ELSE v_ai_rec.participant_b_id END;
        v_loser_id := CASE WHEN v_a_wins THEN v_ai_rec.participant_b_id ELSE v_ai_rec.participant_a_id END;

        UPDATE app.event_pairing
        SET state = 'completed',
            winner_participant_id = v_winner_id,
            a_game_wins = CASE WHEN v_a_wins THEN 2 ELSE v_loser_games END,
            b_game_wins = CASE WHEN v_a_wins THEN v_loser_games ELSE 2 END,
            is_draw = false,
            completed_at = clock_timestamp()
        WHERE id = v_ai_rec.id;

        UPDATE app.event_participant
        SET match_points = match_points + 3,
            matches_played = matches_played + 1,
            game_wins = game_wins + 2,
            game_losses = game_losses + v_loser_games
        WHERE id = v_winner_id;

        UPDATE app.event_participant
        SET matches_played = matches_played + 1,
            game_wins = game_wins + v_loser_games,
            game_losses = game_losses + 2
        WHERE id = v_loser_id;
      END IF;
    END LOOP;
  END IF;

  -- Decide whether another round should begin.
  SELECT count(*)::integer INTO v_active_count
  FROM app.event_participant
  WHERE event_id = p_event_id AND NOT dropped;

  IF ev.tournament_structure = 'single_elimination' THEN
    SELECT count(*)::integer INTO v_elim_winners
    FROM app.event_pairing
    WHERE event_id = p_event_id
      AND round_number = ev.current_round
      AND winner_participant_id IS NOT NULL;
  END IF;

  IF ev.current_round < ev.total_rounds
     AND v_active_count >= 2
     AND (ev.tournament_structure <> 'single_elimination' OR v_elim_winners >= 2) THEN
    IF ev.tournament_structure = 'multiplayer_pods' THEN
      -- reseed_commander_pods_round increments current_round and assigns new pod_index values.
      PERFORM app.reseed_commander_pods_round(p_event_id);
      SELECT current_round INTO v_next_round FROM app.event WHERE id = p_event_id;
    ELSE
      v_next_round := ev.current_round + 1;
      UPDATE app.event
      SET current_round = v_next_round
      WHERE id = p_event_id;
    END IF;

    PERFORM app.generate_event_round_pairings(p_event_id);
    RETURN jsonb_build_object('status', 'advanced', 'round', v_next_round);
  END IF;

  -- Final round complete -> compute deterministic final rankings (MTR OMW% tiebreaker).
  WITH opp_records AS (
    SELECT
      ep.id AS participant_id,
      CASE
        WHEN ep.matches_played > 0 THEN greatest(0.3333::numeric, ep.match_points::numeric / (ep.matches_played::numeric * 3.0))
        ELSE 0.3333::numeric
      END AS mwp,
      CASE
        WHEN (ep.game_wins + ep.game_losses) > 0 THEN greatest(0.3333::numeric, ep.game_wins::numeric / (ep.game_wins + ep.game_losses)::numeric)
        ELSE 0.3333::numeric
      END AS gwp
    FROM app.event_participant ep
    WHERE ep.event_id = p_event_id
  ),
  opponents AS (
    SELECT participant_a_id AS pid, participant_b_id AS opp_id
    FROM app.event_pairing
    WHERE event_id = p_event_id AND NOT is_bye AND participant_b_id IS NOT NULL AND state = 'completed'
    UNION ALL
    SELECT participant_b_id AS pid, participant_a_id AS opp_id
    FROM app.event_pairing
    WHERE event_id = p_event_id AND NOT is_bye AND participant_b_id IS NOT NULL AND state = 'completed'
  ),
  omw AS (
    SELECT o.pid, coalesce(avg(r.mwp), 0.3333::numeric) AS omw_pct
    FROM opponents o
    JOIN opp_records r ON r.participant_id = o.opp_id
    GROUP BY o.pid
  ),
  elim_bonus AS (
    SELECT
      p.winner_participant_id AS pid,
      max(p.round_number) AS last_win_round
    FROM app.event_pairing p
    WHERE p.event_id = p_event_id AND p.winner_participant_id IS NOT NULL
    GROUP BY p.winner_participant_id
  ),
  ranked AS (
    SELECT
      ep.id AS participant_id,
      row_number() OVER (
        ORDER BY
          ep.dropped ASC,
          CASE WHEN ev.tournament_structure = 'single_elimination' THEN coalesce(eb.last_win_round, 0) ELSE 0 END DESC,
          ep.match_points DESC,
          coalesce(omw.omw_pct, 0.3333::numeric) DESC,
          r.gwp DESC,
          ep.game_wins DESC,
          ep.game_losses ASC,
          ep.seat_index ASC,
          ep.id ASC
      )::smallint AS final_rank
    FROM app.event_participant ep
    JOIN opp_records r ON r.participant_id = ep.id
    LEFT JOIN omw ON omw.pid = ep.id
    LEFT JOIN elim_bonus eb ON eb.pid = ep.id
    WHERE ep.event_id = p_event_id
  )
  SELECT jsonb_agg(jsonb_build_object(
    'participantId', ranked.participant_id,
    'finalRank', ranked.final_rank
  ) ORDER BY ranked.final_rank ASC)
  INTO v_rankings
  FROM ranked;

  -- For system_scheduled paid coin events without pre-created system_coin_pool slots,
  -- materialize exact human-only prize slots matching swiss_payout_weights_bps.
  IF ev.origin = 'system_scheduled'
     AND ev.play_mode = 'collection'
     AND (coalesce(ev.system_entry_coins, 0) > 0 OR coalesce(ev.system_house_bonus_coins, 0) > 0)
     AND NOT EXISTS (
       SELECT 1 FROM app.event_prize_slot ps
       WHERE ps.event_id = p_event_id AND ps.source_kind = 'system_coin_pool'
     ) THEN
    SELECT count(*)::integer INTO v_paying_humans
    FROM app.event_participant
    WHERE event_id = p_event_id
      AND controller_kind = 'human'
      AND account_id IS NOT NULL
      AND NOT is_system_ai_fill
      AND NOT dropped;

    v_base_pool := greatest(0, v_paying_humans::numeric * greatest(0, coalesce(ev.system_entry_coins, 0) - coalesce(ev.system_burn_coins, 0)));
    IF coalesce(ev.system_house_bonus_coins, 0) > 0
       AND v_active_count >= coalesce(ev.min_seats, 2)
       AND v_paying_humans > 0 THEN
      v_bonus_pool := least(v_paying_humans, coalesce(ev.system_house_bonus_max_players, 64))::numeric * ev.system_house_bonus_coins;
    END IF;
    v_prize_pool := v_base_pool + v_bonus_pool;

    IF v_prize_pool > 0 AND v_paying_humans > 0 THEN
      v_weights := app.swiss_payout_weights_bps(v_paying_humans);
      FOR v_human_rec IN
        SELECT (el->>'finalRank')::smallint AS final_rank
        FROM jsonb_array_elements(v_rankings) el
        JOIN app.event_participant ep ON ep.id = (el->>'participantId')::uuid
        WHERE ep.controller_kind = 'human'
          AND ep.account_id IS NOT NULL
          AND NOT ep.is_system_ai_fill
          AND NOT ep.dropped
        ORDER BY (el->>'finalRank')::smallint ASC
      LOOP
        v_h_idx := v_h_idx + 1;
        EXIT WHEN v_h_idx > cardinality(v_weights);
        v_award := floor((v_prize_pool * v_weights[v_h_idx]::numeric) / 10000.0);
        IF v_h_idx = 1 THEN
          v_first_human_rank := v_human_rec.final_rank;
        END IF;
        IF v_award > 0 THEN
          INSERT INTO app.event_prize_slot (event_id, target_rank, source_kind, quantity)
          VALUES (p_event_id, v_human_rec.final_rank, 'system_coin_pool', v_award::integer);
          v_allocated := v_allocated + v_award;
        END IF;
      END LOOP;

      v_remainder := v_prize_pool - v_allocated;
      IF v_remainder > 0 AND v_first_human_rank IS NOT NULL THEN
        UPDATE app.event_prize_slot
        SET quantity = quantity + v_remainder::integer
        WHERE id = (
          SELECT id FROM app.event_prize_slot
          WHERE event_id = p_event_id
            AND target_rank = v_first_human_rank
            AND source_kind = 'system_coin_pool'
          ORDER BY id ASC
          LIMIT 1
        );
      END IF;
    END IF;
  END IF;

  v_payout_res := app.complete_event_payouts(p_event_id, v_rankings);

  -- Keep scheduled occurrence and legacy swiss_tournament synchronized (preventing duplicate payouts).
  SELECT * INTO v_occ
  FROM app.collection_scheduled_occurrence
  WHERE unified_event_id = p_event_id
  LIMIT 1;
  IF FOUND THEN
    UPDATE app.collection_scheduled_occurrence
    SET state = 'completed'
    WHERE id = v_occ.id AND state <> 'completed';

    IF v_occ.swiss_tournament_id IS NOT NULL THEN
      UPDATE app.swiss_tournament
      SET state = 'completed', completed_at = coalesce(completed_at, clock_timestamp())
      WHERE id = v_occ.swiss_tournament_id AND state <> 'completed';
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'status', 'completed',
    'payout', v_payout_res
  );
END $$;

REVOKE ALL ON FUNCTION app.advance_or_finalize_event(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.advance_or_finalize_event(uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 7. Record a finished match result into event_pairing / event_pod_seat
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.record_event_match_result(
  p_match_id uuid
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  m app.match;
  mr app.match_result;
  ev app.event;
  v_pairing app.event_pairing;
  v_seat_a_id uuid;
  v_seat_b_id uuid;
  v_a_wins smallint := 0;
  v_b_wins smallint := 0;
  v_winner_pid uuid := NULL;
  v_is_draw boolean := false;
  v_pod_num smallint;
  v_pod_round smallint;
  v_pod_index integer;
  v_winner_seat_id uuid;
  v_winner_seat_idx bigint;
  v_adv jsonb;
BEGIN
  SELECT * INTO m FROM app.match WHERE id = p_match_id;
  IF NOT FOUND OR m.event_id IS NULL THEN
    RETURN jsonb_build_object('status', 'skipped', 'reason', 'not_event_match');
  END IF;

  SELECT * INTO mr FROM app.match_result WHERE match_id = p_match_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'waiting', 'reason', 'no_match_result');
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = m.event_id FOR UPDATE;
  IF NOT FOUND OR ev.tournament_structure = 'single_match' THEN
    RETURN jsonb_build_object('status', 'skipped', 'reason', 'single_match_or_missing');
  END IF;

  -- Branch A: 1v1 / 2HG event_pairing match
  IF m.event_pairing_id IS NOT NULL THEN
    SELECT * INTO v_pairing
    FROM app.event_pairing
    WHERE id = m.event_pairing_id
    FOR UPDATE;
  ELSE
    SELECT * INTO v_pairing
    FROM app.event_pairing
    WHERE match_id = p_match_id
    FOR UPDATE;
  END IF;

  IF v_pairing.id IS NOT NULL THEN
    IF v_pairing.state = 'completed' THEN
      RETURN jsonb_build_object('status', 'already_recorded', 'pairingId', v_pairing.id);
    END IF;

    -- Seat 0 corresponds to participant_a_id, Seat 1 to participant_b_id.
    SELECT id INTO v_seat_a_id FROM app.match_seat WHERE match_id = p_match_id AND seat_index = 0;
    SELECT id INTO v_seat_b_id FROM app.match_seat WHERE match_id = p_match_id AND seat_index = 1;

    SELECT
      count(*) FILTER (WHERE v_seat_a_id = ANY(gr.winner_seat_ids))::smallint,
      count(*) FILTER (WHERE v_seat_b_id = ANY(gr.winner_seat_ids))::smallint
    INTO v_a_wins, v_b_wins
    FROM app.game g
    JOIN app.game_result gr ON gr.game_id = g.id
    WHERE g.match_id = p_match_id;

    IF mr.outcome = 'win' AND mr.winner_seat_ids IS NOT NULL AND cardinality(mr.winner_seat_ids) >= 1 THEN
      IF v_seat_a_id = ANY(mr.winner_seat_ids) THEN
        v_winner_pid := v_pairing.participant_a_id;
        v_a_wins := greatest(v_a_wins, 1);
      ELSIF v_seat_b_id = ANY(mr.winner_seat_ids) THEN
        v_winner_pid := v_pairing.participant_b_id;
        v_b_wins := greatest(v_b_wins, 1);
      ELSE
        v_is_draw := true;
      END IF;
    ELSE
      v_is_draw := true;
    END IF;

    UPDATE app.event_pairing
    SET state = 'completed',
        winner_participant_id = v_winner_pid,
        a_game_wins = v_a_wins,
        b_game_wins = v_b_wins,
        is_draw = v_is_draw,
        completed_at = clock_timestamp()
    WHERE id = v_pairing.id;

    IF v_is_draw THEN
      UPDATE app.event_participant
      SET match_points = match_points + 1,
          matches_played = matches_played + 1,
          game_wins = game_wins + CASE WHEN id = v_pairing.participant_a_id THEN v_a_wins ELSE v_b_wins END,
          game_losses = game_losses + CASE WHEN id = v_pairing.participant_a_id THEN v_b_wins ELSE v_a_wins END
      WHERE id IN (v_pairing.participant_a_id, v_pairing.participant_b_id);
    ELSE
      UPDATE app.event_participant
      SET match_points = match_points + CASE WHEN id = v_winner_pid THEN 3 ELSE 0 END,
          matches_played = matches_played + 1,
          game_wins = game_wins + CASE WHEN id = v_pairing.participant_a_id THEN v_a_wins ELSE v_b_wins END,
          game_losses = game_losses + CASE WHEN id = v_pairing.participant_a_id THEN v_b_wins ELSE v_a_wins END
      WHERE id IN (v_pairing.participant_a_id, v_pairing.participant_b_id);
    END IF;

    v_adv := app.advance_or_finalize_event(ev.id);
    RETURN jsonb_build_object(
      'status', 'recorded',
      'pairingId', v_pairing.id,
      'winnerParticipantId', v_winner_pid,
      'isDraw', v_is_draw,
      'advance', v_adv
    );
  END IF;

  -- Branch B: Commander Pod (app.event_pod_seat)
  SELECT ps.round_number, ps.pod_number
  INTO v_pod_round, v_pod_num
  FROM app.event_pod_seat ps
  WHERE ps.event_id = ev.id AND ps.match_id = p_match_id
  LIMIT 1;

  IF v_pod_num IS NOT NULL THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.event_pod_seat
      WHERE event_id = ev.id AND round_number = v_pod_round AND pod_number = v_pod_num
        AND state <> 'completed'
    ) THEN
      RETURN jsonb_build_object('status', 'already_recorded', 'podNumber', v_pod_num);
    END IF;

    IF mr.outcome = 'win' AND mr.winner_seat_ids IS NOT NULL AND cardinality(mr.winner_seat_ids) = 1 THEN
      v_winner_seat_id := mr.winner_seat_ids[1];
      SELECT seat_index INTO v_winner_seat_idx FROM app.match_seat WHERE id = v_winner_seat_id;
      SELECT participant_id INTO v_winner_pid
      FROM app.event_pod_seat
      WHERE event_id = ev.id AND round_number = v_pod_round AND pod_number = v_pod_num
        AND seat_position = v_winner_seat_idx;
    END IF;
    v_is_draw := (v_winner_pid IS NULL);

    UPDATE app.event_pod_seat
    SET state = 'completed',
        winner_participant_id = v_winner_pid,
        is_draw = v_is_draw,
        points_awarded = CASE
          WHEN v_is_draw THEN 1
          WHEN participant_id = v_winner_pid THEN 5
          ELSE 0
        END,
        completed_at = clock_timestamp()
    WHERE event_id = ev.id AND round_number = v_pod_round AND pod_number = v_pod_num;

    SELECT ep.pod_index INTO v_pod_index
    FROM app.event_pod_seat ps
    JOIN app.event_participant ep ON ep.id = ps.participant_id
    WHERE ps.event_id = ev.id AND ps.round_number = v_pod_round AND ps.pod_number = v_pod_num
    LIMIT 1;

    IF v_pod_index IS NOT NULL THEN
      PERFORM app.record_commander_pod_result(ev.id, v_pod_index, v_winner_pid);
    END IF;

    v_adv := app.advance_or_finalize_event(ev.id);
    RETURN jsonb_build_object(
      'status', 'recorded',
      'podNumber', v_pod_num,
      'winnerParticipantId', v_winner_pid,
      'isDraw', v_is_draw,
      'advance', v_adv
    );
  END IF;

  RETURN jsonb_build_object('status', 'skipped', 'reason', 'no_linked_pairing_or_pod');
END $$;

REVOKE ALL ON FUNCTION app.record_event_match_result(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.record_event_match_result(uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 8. Hook match settlement handoff & player drops into tournament lifecycle
-- ---------------------------------------------------------------------------
DO $patch_handoff_tournament$
DECLARE
  src text := replace(
    pg_get_functiondef('app.deliver_native_match_handoff(uuid)'::regprocedure),
    chr(13),
    ''
  );
  anchor text := 'END LOOP;' || E'\n' || ' END IF;';
  replacement text := 'END LOOP;' || E'\n' ||
    '  IF EXISTS (SELECT 1 FROM app.match em WHERE em.id=h.match_id AND em.event_id IS NOT NULL) THEN' || E'\n' ||
    '   PERFORM app.record_event_match_result(h.match_id);' || E'\n' ||
    '  END IF;' || E'\n' ||
    ' END IF;';
BEGIN
  IF position('app.record_event_match_result' IN src) = 0 THEN
    IF position(anchor IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice record_event_match_result into app.deliver_native_match_handoff';
    END IF;
    src := replace(src, anchor, replacement);
    EXECUTE src;
  END IF;
END $patch_handoff_tournament$;

-- Update drop_from_event so dropping during an active pairing awards the opponent
-- a clean forfeit win and advances the round if it was the last pending match.
CREATE OR REPLACE FUNCTION app.drop_from_event(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  v_pair app.event_pairing;
  v_opp_id uuid;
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
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'dropped', true)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 9. Self-healing tournament lifecycle sweep (reconciles results & rounds)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_tournament_lifecycle()
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_match_id uuid;
  v_ev_id uuid;
  v_recorded integer := 0;
  v_advanced integer := 0;
  v_completed integer := 0;
  v_res jsonb;
BEGIN
  -- 1. Reconcile any finished tournament matches not yet reflected in pairings / pods.
  FOR v_match_id IN
    SELECT DISTINCT m.id
    FROM app.match m
    JOIN app.match_result mr ON mr.match_id = m.id
    JOIN app.event e ON e.id = m.event_id
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
      AND (
        EXISTS (
          SELECT 1 FROM app.event_pairing ep
          WHERE ep.event_id = e.id AND ep.match_id = m.id AND ep.state <> 'completed'
        )
        OR EXISTS (
          SELECT 1 FROM app.event_pod_seat ps
          WHERE ps.event_id = e.id AND ps.match_id = m.id AND ps.state <> 'completed'
        )
      )
    ORDER BY m.id ASC
    LIMIT 64
  LOOP
    v_res := app.record_event_match_result(v_match_id);
    IF v_res->>'status' = 'recorded' THEN
      v_recorded := v_recorded + 1;
    END IF;
  END LOOP;

  -- 2. Ensure every running multi-round event has current-round pairings and advances if ready.
  FOR v_ev_id IN
    SELECT e.id
    FROM app.event e
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
    ORDER BY e.started_at ASC NULLS LAST, e.id ASC
    LIMIT 64
  LOOP
    PERFORM app.generate_event_round_pairings(v_ev_id);
    v_res := app.advance_or_finalize_event(v_ev_id);
    IF v_res->>'status' = 'advanced' THEN
      v_advanced := v_advanced + 1;
    ELSIF v_res->>'status' = 'completed' THEN
      v_completed := v_completed + 1;
    END IF;
  END LOOP;

  RETURN jsonb_build_object(
    'recorded', v_recorded,
    'advanced', v_advanced,
    'completed', v_completed
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_tournament_lifecycle()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_tournament_lifecycle() TO service_role;

-- Wire sweep_tournament_lifecycle into sweep_scheduled_events_service so the
-- supervisor's scheduled sweep always reconciles active tournaments too.
DO $patch_sweep_service$
DECLARE
  src text := replace(
    pg_get_functiondef('app.sweep_scheduled_events_service(uuid,uuid)'::regprocedure),
    chr(13),
    ''
  );
BEGIN
  IF position('app.sweep_tournament_lifecycle' IN src) = 0 THEN
    src := replace(
      src,
      '  v_unified := app.sweep_unified_event_lifecycle();',
      '  v_unified := app.sweep_unified_event_lifecycle();' || E'\n' ||
      '  PERFORM app.sweep_tournament_lifecycle();'
    );
    IF position('app.sweep_tournament_lifecycle' IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice sweep_tournament_lifecycle into app.sweep_scheduled_events_service';
    END IF;
    EXECUTE src;
  END IF;
END $patch_sweep_service$;

NOTIFY pgrst, 'reload schema';

COMMIT;
