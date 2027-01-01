BEGIN;

-- A Limited host starts the draft/pool, then the last deck (possibly a bot's)
-- starts round one. There is no second host request to launch the match.
-- Share one event lock and one pairing between that transition and recovery.
CREATE FUNCTION app.ensure_limited_duel_pairings(p_event uuid) RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  WITH candidates AS (
    SELECT e.id, seats.ids
    FROM app.event e
    CROSS JOIN LATERAL (
      SELECT array_agg(p.id ORDER BY p.seat_index) ids
      FROM app.event_participant p
      WHERE p.event_id = e.id AND NOT p.dropped
      HAVING count(*) = 2 AND count(p.deck_revision_id) = 2
        AND bool_or(p.controller_kind = 'human')
        AND bool_and(p.controller_kind <> 'human' OR p.active_commitment)
    ) seats
    WHERE (p_event IS NULL OR e.id = p_event) AND e.min_seats = 2
      AND e.origin = 'player' AND e.state = 'running' AND e.current_round = 1
      AND e.tournament_structure = 'single_match' AND e.card_source <> 'constructed'
      AND NOT EXISTS (SELECT FROM app.event_pairing WHERE event_id = e.id)
      AND NOT EXISTS (SELECT FROM app.match WHERE event_id = e.id)
    ORDER BY e.started_at, e.id LIMIT 64 FOR UPDATE OF e SKIP LOCKED
  )
  INSERT INTO app.event_pairing(event_id, round_number, table_number, participant_a_id, participant_b_id)
  SELECT id, 1, 1, ids[1], ids[2] FROM candidates
  ON CONFLICT (event_id, round_number, table_number) DO NOTHING;
$$;
REVOKE ALL ON FUNCTION app.ensure_limited_duel_pairings(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Single-match settlement owns the standings and payouts. Mirror its result
-- without feeding these games through tournament scoring a second time.
CREATE FUNCTION app.sync_limited_duel_pairing() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.state = 'running' THEN
    PERFORM app.ensure_limited_duel_pairings(NEW.id);
  ELSE
    IF NEW.state = 'canceled' THEN
      UPDATE app.event_participant SET active_commitment = false
      WHERE event_id = NEW.id AND active_commitment;
    END IF;
    UPDATE app.event_pairing p SET
      state = CASE WHEN NEW.state = 'completed' AND p.match_id IS NOT NULL THEN 'completed' ELSE 'canceled' END,
      completed_at = coalesce(NEW.completed_at, clock_timestamp()),
      a_game_wins = a.game_wins, b_game_wins = b.game_wins,
      is_draw = (a.match_points = 1 AND b.match_points = 1),
      winner_participant_id = CASE WHEN a.match_points > b.match_points THEN a.id
                                   WHEN b.match_points > a.match_points THEN b.id END
    FROM app.event_participant a, app.event_participant b
    WHERE p.event_id = NEW.id AND p.state IN ('pending','checkin','active')
      AND a.id = p.participant_a_id AND b.id = p.participant_b_id;
  END IF;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.sync_limited_duel_pairing()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER event_limited_duel_pairing AFTER UPDATE OF state ON app.event
  FOR EACH ROW WHEN (NEW.origin = 'player' AND NEW.tournament_structure = 'single_match'
    AND NEW.card_source <> 'constructed' AND OLD.state IS DISTINCT FROM NEW.state
    AND (NEW.state = 'running' OR (OLD.state = 'running' AND NEW.state IN ('completed','canceled'))))
  EXECUTE FUNCTION app.sync_limited_duel_pairing();

-- A drop can race the supervisor after it has already bootstrapped a bot.
CREATE TRIGGER discard_canceled_limited_preparation AFTER UPDATE OF state ON app.event
  FOR EACH ROW WHEN (OLD.origin = 'player' AND OLD.tournament_structure = 'single_match'
    AND OLD.card_source <> 'constructed' AND OLD.state = 'running' AND NEW.state = 'canceled')
  EXECUTE FUNCTION app.discard_single_match_preparation();

-- Keep the existing service-only RPC signatures, grants and response shapes.
-- Patch only the dispatch points in the shared lifecycle and admission code.
DO $migration$
DECLARE
  src text;
  marker text;
BEGIN
  src := pg_get_functiondef('app.sweep_tournament_lifecycle()'::regprocedure);
  marker := 'FOR v_match_id IN';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown tournament sweep'; END IF;
  EXECUTE replace(src, marker, 'PERFORM app.ensure_limited_duel_pairings(NULL);
  ' || marker);

  src := pg_get_functiondef('app.read_pending_event_pairings_to_launch(integer)'::regprocedure);
  marker := $old$AND e.tournament_structure <> 'single_match'$old$;
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown pending pairing query'; END IF;
  src := replace(src, marker, $new$AND (e.tournament_structure <> 'single_match' OR (
        e.origin = 'player' AND e.card_source <> 'constructed' AND e.current_round = 1
        AND pa.deck_revision_id IS NOT NULL AND pb.deck_revision_id IS NOT NULL
      ))$new$);
  EXECUTE replace(src, $old$WHEN 'sealed_deck' THEN 'sealed'$old$,
    $new$WHEN 'sealed_deck' THEN 'sealed'
          WHEN 'prerelease_sealed' THEN 'sealed'$new$);

  -- Delegate to the same unique launch_event_id room as the host's /start.
  -- A separate tournament room would race retries and bypass single-match cleanup.
  src := pg_get_functiondef('app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure);
  marker := $old$IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure = 'single_match' THEN$old$;
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown pairing admission'; END IF;
  EXECUTE replace(src, marker, $new$IF FOUND AND ev.state = 'running' AND ev.origin = 'player'
     AND ev.tournament_structure = 'single_match' AND ev.card_source <> 'constructed'
     AND EXISTS (
       SELECT FROM app.event_pairing p
       JOIN app.event_participant a ON a.id = p.participant_a_id AND a.event_id = ev.id
       JOIN app.event_participant b ON b.id = p.participant_b_id AND b.event_id = ev.id
       WHERE p.id = p_pairing_id AND p.event_id = ev.id AND p.round_number = ev.current_round
         AND p.state IN ('pending','checkin') AND NOT a.dropped AND NOT b.dropped
         AND a.deck_revision_id IS NOT NULL AND b.deck_revision_id IS NOT NULL
     ) THEN
    RETURN app.provision_event_backing_room(ev.id, p_profile_id, p_legality, p_release);
  END IF;
  $new$ || marker);

  -- Both launchers reserve via start_room_match. Serialize with Drop before
  -- taking account/room locks and bind both sides in the reservation transaction.
  src := pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure);
  marker := $old$AND e.card_source='constructed' FOR UPDATE OF e;$old$;
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown launch lock'; END IF;
  src := replace(src, marker, $new$FOR UPDATE OF e;
  IF launch.card_source <> 'constructed' AND (launch.state <> 'running' OR EXISTS (
    SELECT FROM app.room_slot s WHERE s.room_id=p_room AND s.retired_at IS NULL
      AND NOT EXISTS (SELECT FROM app.event_participant ep WHERE ep.event_id=launch.id
        AND NOT ep.dropped AND ep.seat_index=s.seat_index AND ep.deck_revision_id=s.deck_revision_id)
  )) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event','Limited roster changed.'));
  END IF;$new$);
  marker := ') RETURNING id INTO reserved_match;';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'unknown match reservation'; END IF;
  EXECUTE replace(src, marker, marker || $new$
      IF launch.card_source <> 'constructed' THEN
        WITH paired AS (
          UPDATE app.event_pairing SET match_id=reserved_match, backing_room_id=p_room, state='active'
          WHERE event_id=launch.id AND round_number=1 AND table_number=1
            AND match_id IS NULL AND state IN ('pending','checkin')
          RETURNING id
        )
        UPDATE app.match SET event_pairing_id=paired.id FROM paired WHERE app.match.id=reserved_match;
      END IF;$new$);
END $migration$;

SELECT app.ensure_limited_duel_pairings(NULL);
COMMIT;
