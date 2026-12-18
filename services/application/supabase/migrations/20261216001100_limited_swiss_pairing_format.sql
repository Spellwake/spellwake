-- Resolve Limited format keys ('draft' / 'sealed') for multi-round Swiss / Pod events
-- whose app.event.format_id is NULL (using app.event.card_source), and allow Swiss
-- pairing seats (where match_seat.seat_index is 0..1 rather than the draft pod seat_index)
-- to pass Limited deck guard and presentation resolution.

CREATE OR REPLACE FUNCTION app.read_pending_event_pairings_to_launch(p_limit integer DEFAULT 32)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
  WITH clamped AS (
    SELECT least(greatest(coalesce(p_limit, 32), 1), 64) AS lim
  ),
  pairings AS (
    SELECT
      ep.event_id,
      ep.id AS pairing_id,
      NULL::smallint AS pod_number,
      ep.round_number,
      coalesce(
        f.key,
        CASE e.card_source
          WHEN 'booster_draft' THEN 'draft'
          WHEN 'cube_draft' THEN 'draft'
          WHEN 'sealed_deck' THEN 'sealed'
          WHEN 'cube_sealed' THEN 'sealed'
          ELSE ''
        END
      ) AS format_key,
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
      coalesce(
        f.key,
        CASE e.card_source
          WHEN 'booster_draft' THEN 'draft'
          WHEN 'cube_draft' THEN 'draft'
          WHEN 'sealed_deck' THEN 'sealed'
          WHEN 'cube_sealed' THEN 'sealed'
          ELSE ''
        END
      ) AS format_key,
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
    GROUP BY ps.event_id, ps.pod_number, ps.round_number, f.key, e.card_source, e.play_mode, e.origin, e.is_ranked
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
$function$;

DO $migration$
DECLARE
  v_def text;
  v_old_decl text;
  v_new_decl text;
  v_old_fmt text;
  v_new_fmt text;
BEGIN
  SELECT pg_get_functiondef('app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure)
    INTO v_def;

  IF strpos(v_def, 'v_format_id uuid;') = 0 THEN
    v_old_decl := 'v_format_key text;';
    v_new_decl := E'v_format_id uuid;\n  v_format_key text;';
    IF strpos(v_def, v_old_decl) = 0 THEN
      RAISE EXCEPTION 'Could not find v_format_key declaration in app.provision_event_pairing_room';
    END IF;
    v_def := replace(v_def, v_old_decl, v_new_decl);
  END IF;

  IF strpos(v_def, 'v_format_id := ev.format_id;') = 0 THEN
    v_old_fmt := E'  IF ev.format_id IS NULL THEN\n    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''format'', ''missing''));\n  END IF;\n  SELECT key INTO v_format_key FROM app.format WHERE id = ev.format_id;';
    v_new_fmt := E'  v_format_id := ev.format_id;\n  IF v_format_id IS NULL THEN\n    v_format_key := CASE ev.card_source\n      WHEN ''booster_draft'' THEN ''draft''\n      WHEN ''cube_draft'' THEN ''draft''\n      WHEN ''sealed_deck'' THEN ''sealed''\n      WHEN ''cube_sealed'' THEN ''sealed''\n      ELSE NULL\n    END;\n    IF v_format_key IS NOT NULL THEN\n      SELECT id INTO v_format_id FROM app.format WHERE key = v_format_key;\n    END IF;\n  ELSE\n    SELECT key INTO v_format_key FROM app.format WHERE id = v_format_id;\n  END IF;\n  IF v_format_id IS NULL THEN\n    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''format'', ''missing''));\n  END IF;';
    IF strpos(v_def, v_old_fmt) = 0 THEN
      RAISE EXCEPTION 'Could not find format_id lookup in app.provision_event_pairing_room';
    END IF;
    v_def := replace(v_def, v_old_fmt, v_new_fmt);
    -- Also replace remaining ev.format_id references (room INSERT and select_ai_pool_deck)
    v_def := replace(v_def, 'ev.format_id,', 'v_format_id,');
    v_def := replace(v_def, '''formatId'', ev.format_id,', '''formatId'', v_format_id,');
  END IF;

  EXECUTE v_def;
END $migration$;

-- Match Swiss pairing seats by participant/deck rather than draft pod seat_index
DO $migration2$
DECLARE
  v_def text;
BEGIN
  SELECT pg_get_functiondef('app.guard_limited_accepted_match()'::regprocedure) INTO v_def;
  v_def := replace(v_def, E'            AND ep.seat_index = seat.seat_index\n', '');
  EXECUTE v_def;

  SELECT pg_get_functiondef('app.read_native_human_presentation(uuid,uuid,uuid,uuid,jsonb)'::regprocedure) INTO v_def;
  v_def := replace(v_def, E'          AND ep.seat_index = seat.seat_index\n', '');
  EXECUTE v_def;

  -- Allow room_seat_can_use_deck to recognize Limited decks for tournament_event_id
  -- and scheduled_event_id rooms in addition to single_match launch_event_id rooms.
  SELECT pg_get_functiondef('app.room_seat_can_use_deck(uuid,uuid,uuid,text)'::regprocedure) INTO v_def;
  IF strpos(v_def, 'COALESCE(lobby.launch_event_id, lobby.tournament_event_id, lobby.scheduled_event_id)') = 0 THEN
    v_def := replace(
      v_def,
      'IF lobby.launch_event_id IS NOT NULL AND EXISTS (',
      'IF COALESCE(lobby.launch_event_id, lobby.tournament_event_id, lobby.scheduled_event_id) IS NOT NULL AND EXISTS ('
    );
    v_def := replace(
      v_def,
      'WHERE ev.id = lobby.launch_event_id',
      'WHERE ev.id = COALESCE(lobby.launch_event_id, lobby.tournament_event_id, lobby.scheduled_event_id)'
    );
    EXECUTE v_def;
  END IF;
END $migration2$;
