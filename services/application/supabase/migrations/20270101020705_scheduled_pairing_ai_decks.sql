BEGIN;

-- Scheduled backfill assigns published Open presets to Collection AI seats.
-- Reuse the pool checks for player lobbies, with an additional roster check
-- for scheduled pairings. Keep the same check at locked match admission.
DO $patch$
DECLARE
  src text;
  marker text;
BEGIN
  src := pg_get_functiondef('app.room_seat_can_use_deck(uuid,uuid,uuid,text)'::regprocedure);
  marker := $old$IF p_controller_kind = 'ai' AND app.is_player_collection_room(lobby.id) THEN$old$;
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'Unexpected AI deck policy'; END IF;
  EXECUTE replace(src, marker, $new$IF p_controller_kind = 'ai' AND (
    app.is_player_collection_room(lobby.id) OR (
      lobby.mode = 'collection' AND EXISTS (
        SELECT FROM app.event ev WHERE ev.id = lobby.scheduled_event_id AND ev.card_source = 'constructed'
      )
    )
  ) THEN
    IF lobby.scheduled_event_id IS NOT NULL AND NOT (
      lobby.mode = 'collection' AND lobby.visibility = 'private' AND NOT lobby.competitive
      AND NOT lobby.allow_custom_cards AND NOT lobby.share_host_decks
      AND lobby.queue_claim_receipt_id IS NULL AND lobby.launch_event_id IS NULL
      AND lobby.tournament_event_id IS NULL AND EXISTS (
        SELECT FROM app.event ev
        JOIN app.event_participant bot ON bot.event_id = ev.id
        WHERE ev.id = lobby.scheduled_event_id AND ev.origin = 'system_scheduled'
          AND ev.state = 'running' AND ev.card_source = 'constructed'
          AND ev.play_mode = 'collection' AND ev.format_id = lobby.format_id
          AND bot.controller_kind = 'ai' AND bot.is_system_ai_fill AND NOT bot.dropped
          AND bot.deck_revision_id = rev.id
          AND (EXISTS (
            SELECT FROM app.event_pairing p
            WHERE p.event_id = ev.id AND p.round_number = ev.current_round
              AND p.backing_room_id = lobby.id AND p.state IN ('pending', 'checkin')
              AND bot.id IN (p.participant_a_id, p.participant_b_id)
          ) OR EXISTS (
            SELECT FROM app.event_pod_seat ps
            WHERE ps.event_id = ev.id AND ps.round_number = ev.current_round
              AND ps.backing_room_id = lobby.id AND ps.state IN ('pending', 'checkin')
              AND ps.participant_id = bot.id
          ))
      )
    ) THEN
      RETURN false;
    END IF;$new$);

  src := pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure);
  marker := 'AND app.is_player_collection_room(source_match.room_id)';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'Unexpected AI admission policy'; END IF;
  EXECUTE replace(src, marker, $new$AND (app.is_player_collection_room(source_match.room_id)
                      OR EXISTS (
                        SELECT FROM app.room r JOIN app.event ev ON ev.id = r.scheduled_event_id
                        WHERE r.id = source_match.room_id AND r.mode = 'collection'
                          AND ev.id = source_match.event_id AND ev.card_source = 'constructed'
                      ))$new$);

  -- A separate lifecycle sweep may already hold the event lock. Leave it
  -- pending for the next poll instead of blocking unrelated launches.
  src := pg_get_functiondef('app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure);
  marker := 'SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'Unexpected pairing lock'; END IF;
  src := replace(src, marker, $new$SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE SKIP LOCKED;
  IF NOT FOUND AND EXISTS (SELECT FROM app.event WHERE id = p_event_id) THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'preparing'));
  END IF;$new$);

  -- Avoid creating a new rejected command receipt on every retry if the
  -- preset is no longer usable. Bootstrap still rechecks under its locks.
  marker := 'v_res := app.bootstrap_ai_slot(';
  IF strpos(src, marker) = 0 THEN RAISE EXCEPTION 'Unexpected AI bootstrap'; END IF;
  EXECUTE replace(src, marker, $new$IF ev.origin = 'system_scheduled' AND ev.card_source = 'constructed'
       AND ev.play_mode = 'collection'
       AND NOT app.room_seat_can_use_deck(v_lobby.id, v_lobby.host_id, v_selected, 'ai') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'unavailable'));
    END IF;
    $new$ || marker);
END $patch$;

COMMIT;
