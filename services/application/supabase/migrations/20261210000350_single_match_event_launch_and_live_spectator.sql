-- Wire unified `single_match` events to backing room match admission,
-- expose live matches to Spectator Hosts and policy-authorized spectators,
-- and provide `app.read_native_spectator_access` for live spectator streams.
BEGIN;

-- 1. Extend `app.can_read_match` so Spectator Hosts of an `app.event`,
--    all-AI room hosts, and policy-authorized non-participant spectators can
--    read match metadata, seats, and games (and see `active_match_id`).
CREATE OR REPLACE FUNCTION app.can_read_match(p_match uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT app.current_account_id() IS NOT NULL AND (
    -- Seated human participant
    EXISTS (
      SELECT 1
      FROM app.match_seat seat
      WHERE seat.match_id = p_match
        AND seat.controller_kind = 'human'
        AND seat.account_id = app.current_account_id()
    )
    -- Non-seated Spectator Host of the owning unified event
    OR EXISTS (
      SELECT 1
      FROM app.match m
      JOIN app.event e ON e.id = m.event_id
      WHERE m.id = p_match
        AND e.host_account_id = app.current_account_id()
        AND e.host_is_spectator
        AND NOT EXISTS (
          SELECT 1 FROM app.match_seat ms
          WHERE ms.match_id = m.id
            AND app.current_account_id() IN (ms.account_id, ms.sponsor_id)
        )
    )
    -- Host of a non-competitive all-AI match
    OR EXISTS (
      SELECT 1
      FROM app.match m
      WHERE m.id = p_match
        AND NOT m.competitive
        AND m.host_id = app.current_account_id()
        AND EXISTS (
          SELECT 1 FROM app.match_seat ms
          WHERE ms.match_id = m.id AND ms.controller_kind = 'ai'
        )
        AND NOT EXISTS (
          SELECT 1 FROM app.match_seat ms
          WHERE ms.match_id = m.id AND ms.controller_kind = 'human'
        )
    )
    -- Non-participant viewer authorized by match spectator policy
    OR EXISTS (
      SELECT 1
      FROM app.match_spectator_policy pol
      WHERE pol.match_id = p_match
        AND pol.allow_spectators
        AND NOT EXISTS (
          SELECT 1 FROM app.match_seat ms
          WHERE ms.match_id = p_match
            AND app.current_account_id() IN (ms.account_id, ms.sponsor_id)
        )
    )
  );
$$;

-- 2. Extend `app.read_spectator_stream_window` to recognize unified `app.event`
--    Spectator Hosts (`e.host_is_spectator = true`) with zero delay.
CREATE OR REPLACE FUNCTION app.read_spectator_stream_window(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  pol app.match_spectator_policy;
  is_organizer boolean := false;
  tournament_allows_zero_delay boolean := false;
  is_all_ai_host boolean := false;
  is_event_spectator_host boolean := false;
  effective_delay integer;
  visible_through timestamptz;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT EXISTS (
    SELECT 1 FROM app.match m
    WHERE m.id = p_match
      AND NOT m.competitive
      AND m.host_id = actor
      AND EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind = 'ai'
      )
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind = 'human'
      )
  ) INTO is_all_ai_host;

  IF is_all_ai_host THEN
    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'matchId', p_match,
        'delaySeconds', 0,
        'visibleThroughAt', to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
        'revealHandsAfterDelay', true,
        'broadcastOverlayEnabled', true,
        'isOrganizer', true
      )
    );
  END IF;

  -- Block active match participants (including playing organizers or AI sponsors
  -- in matches with human players) from spectating their own live match.
  IF EXISTS (
    SELECT 1 FROM app.match m
    JOIN app.match_seat ms ON ms.match_id = m.id
    WHERE m.id = p_match
      AND m.state NOT IN ('completed', 'no_contest')
      AND actor IN (ms.account_id, ms.sponsor_id)
  ) THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'active match participants cannot spectate their own live match')
    );
  END IF;

  -- Non-seated Spectator Host of a unified event gets zero-delay organizer view.
  SELECT EXISTS (
    SELECT 1 FROM app.match m
    JOIN app.event e ON e.id = m.event_id
    WHERE m.id = p_match
      AND e.host_account_id = actor
      AND e.host_is_spectator
      AND NOT EXISTS (
        SELECT 1 FROM app.event_participant ep
        WHERE ep.event_id = e.id
          AND ep.account_id = actor
          AND NOT ep.dropped
      )
  ) INTO is_event_spectator_host;

  IF is_event_spectator_host THEN
    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'matchId', p_match,
        'delaySeconds', 0,
        'visibleThroughAt', to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
        'revealHandsAfterDelay', true,
        'broadcastOverlayEnabled', true,
        'isOrganizer', true
      )
    );
  END IF;

  SELECT * INTO pol FROM app.match_spectator_policy WHERE match_id = p_match;
  IF NOT FOUND THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'spectating is disabled for this match')
    );
  END IF;

  SELECT
    true,
    coalesce(st.organizer_zero_delay, false) AND NOT EXISTS (
      SELECT 1 FROM app.swiss_registration sr
      WHERE sr.tournament_id = st.id AND sr.account_id = actor AND NOT sr.dropped
    )
  INTO is_organizer, tournament_allows_zero_delay
  FROM app.swiss_pairing sp
  JOIN app.swiss_tournament st ON st.id = sp.tournament_id
  WHERE sp.match_id = p_match AND st.created_by = actor
  LIMIT 1;
  is_organizer := coalesce(is_organizer, false);
  tournament_allows_zero_delay := coalesce(tournament_allows_zero_delay, false);

  IF NOT pol.allow_spectators AND NOT is_organizer THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'spectating is disabled for this match')
    );
  END IF;

  IF is_organizer AND (pol.organizer_zero_delay OR tournament_allows_zero_delay) THEN
    effective_delay := 0;
  ELSE
    effective_delay := greatest(pol.delay_seconds, 180);
  END IF;

  visible_through := clock_timestamp() - make_interval(secs => effective_delay);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'matchId', p_match,
      'delaySeconds', effective_delay,
      'visibleThroughAt', to_char(visible_through AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'revealHandsAfterDelay', pol.reveal_hands_after_delay,
      'broadcastOverlayEnabled', pol.broadcast_overlay_enabled,
      'isOrganizer', is_organizer
    )
  );
END $$;

-- 3. Service-role native spectator access check for live spectator view/stream.
CREATE OR REPLACE FUNCTION app.read_native_spectator_access(
  p_subject uuid,
  p_session uuid,
  p_game uuid,
  p_context uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb;
  player app.account;
  v_match_id uuid;
  v_seat_id uuid;
  v_seat_account_id uuid;
  v_seat_kind text;
  v_is_event_spectator_host boolean := false;
  v_is_all_ai_host boolean := false;
  v_pol app.match_spectator_policy;
  v_delay integer := 0;
  v_reveal boolean := true;
  v_is_organizer boolean := false;
  actor_obj jsonb;
  response jsonb;
  unauthorized constant jsonb := '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
  unavailable constant jsonb := '{"status":"fail","data":{"game":"unavailable"}}'::jsonb;
BEGIN
  authority := app.read_auth_session_authority(p_subject, p_session);
  SELECT * INTO player FROM app.account WHERE auth_subject = p_subject AND state IN ('active', 'deletion_pending');
  IF authority IS NULL OR player.id IS NULL OR player.sign_in_method IS DISTINCT FROM authority->>'method' THEN
    RETURN unauthorized;
  END IF;

  SELECT g.match_id INTO v_match_id FROM app.game g WHERE g.id = p_game;
  IF v_match_id IS NULL THEN
    RETURN unavailable;
  END IF;

  -- Check all-AI host
  SELECT EXISTS (
    SELECT 1 FROM app.match m
    WHERE m.id = v_match_id
      AND NOT m.competitive
      AND m.host_id = player.id
      AND EXISTS (SELECT 1 FROM app.match_seat ms WHERE ms.match_id = m.id AND ms.controller_kind = 'ai')
      AND NOT EXISTS (SELECT 1 FROM app.match_seat ms WHERE ms.match_id = m.id AND ms.controller_kind = 'human')
  ) INTO v_is_all_ai_host;

  IF v_is_all_ai_host THEN
    v_delay := 0;
    v_reveal := true;
    v_is_organizer := true;
  ELSE
    -- Anti-snipe: active match participants cannot spectate their own live match.
    IF EXISTS (
      SELECT 1 FROM app.match m
      JOIN app.match_seat ms ON ms.match_id = m.id
      WHERE m.id = v_match_id
        AND m.state NOT IN ('completed', 'no_contest')
        AND player.id IN (ms.account_id, ms.sponsor_id)
    ) THEN
      RETURN unavailable;
    END IF;

    SELECT EXISTS (
      SELECT 1 FROM app.match m
      JOIN app.event e ON e.id = m.event_id
      WHERE m.id = v_match_id
        AND e.host_account_id = player.id
        AND e.host_is_spectator
        AND NOT EXISTS (
          SELECT 1 FROM app.event_participant ep
          WHERE ep.event_id = e.id AND ep.account_id = player.id AND NOT ep.dropped
        )
    ) INTO v_is_event_spectator_host;

    IF v_is_event_spectator_host THEN
      v_delay := 0;
      v_reveal := true;
      v_is_organizer := true;
    ELSE
      SELECT * INTO v_pol FROM app.match_spectator_policy WHERE match_id = v_match_id;
      IF NOT FOUND OR NOT v_pol.allow_spectators THEN
        RETURN unavailable;
      END IF;
      v_delay := greatest(v_pol.delay_seconds, 180);
      v_reveal := v_pol.reveal_hands_after_delay;
      v_is_organizer := false;
    END IF;
  END IF;

  -- Pick seat 0 as the table orientation perspective for spectator projection.
  SELECT ms.id, ms.account_id, ms.controller_kind
  INTO v_seat_id, v_seat_account_id, v_seat_kind
  FROM app.match_seat ms
  WHERE ms.match_id = v_match_id
  ORDER BY ms.seat_index ASC
  LIMIT 1;
  IF v_seat_id IS NULL THEN
    RETURN unavailable;
  END IF;

  actor_obj := jsonb_build_object(
    'seatId', v_seat_id,
    'kind', v_seat_kind,
    'accountId', v_seat_account_id,
    'grantId', NULL,
    'bindingId', NULL,
    'bindingEpoch', NULL
  );
  response := app.read_native_actor_source(actor_obj, p_game, p_context);

  authority := app.read_auth_session_authority(p_subject, p_session);
  IF authority IS NULL OR player.sign_in_method IS DISTINCT FROM authority->>'method'
     OR NOT EXISTS (SELECT 1 FROM app.account WHERE id = player.id AND auth_subject = p_subject AND state IN ('active', 'deletion_pending')) THEN
    RETURN unauthorized;
  END IF;

  IF response->>'status' = 'success' THEN
    response := jsonb_set(
      response,
      '{data,actor,accountId}',
      to_jsonb(player.id::text)
    );
  END IF;

  RETURN response;
END $$;

REVOKE ALL ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid) TO service_role;

-- 4. Provision a backing private `app.room` + `app.room_slot`s for a running
--    `single_match` unified event so it flows cleanly through qualified
--    `start_room_match` admission without weakening any Postgres invariants.
CREATE OR REPLACE FUNCTION app.provision_event_backing_room(
  p_event_id uuid,
  p_profile_id uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_profile_id uuid;
  v_room_id uuid;
  v_ep record;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure <> 'single_match' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'single_match event not running'));
  END IF;

  -- Reuse existing match if already provisioned.
  IF EXISTS (SELECT 1 FROM app.match m WHERE m.event_id = p_event_id) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'already_provisioned'));
  END IF;

  v_profile_id := coalesce(p_profile_id, ev.table_profile_revision_id);
  IF ev.format_id IS NULL OR v_profile_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'format_or_profile_missing'));
  END IF;

  INSERT INTO app.room(
    host_id, format_id, profile_id, mode, visibility, competitive, structure,
    state, revision, countdown_at, allow_custom_cards, share_host_decks
  ) VALUES (
    ev.host_account_id,
    ev.format_id,
    v_profile_id,
    ev.play_mode,
    'private',
    ev.is_ranked,
    'bo1',
    'countdown',
    0,
    clock_timestamp(),
    ev.allow_custom_cards,
    ev.share_host_decks
  ) RETURNING id INTO v_room_id;

  FOR v_ep IN
    SELECT * FROM app.event_participant
    WHERE event_id = p_event_id AND NOT dropped
    ORDER BY seat_index ASC
  LOOP
    INSERT INTO app.room_slot(
      room_id, seat_index, account_id, sponsor_id, controller_kind, ai_tier,
      team_ref, deck_revision_id, ready
    ) VALUES (
      v_room_id,
      v_ep.seat_index,
      v_ep.account_id,
      v_ep.sponsor_account_id,
      v_ep.controller_kind,
      COALESCE(v_ep.ai_tier, 'normal'),
      v_ep.team_ref,
      v_ep.deck_revision_id,
      true
    );
  END LOOP;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('roomId', v_room_id, 'revision', '0')
  );
END $$;

REVOKE ALL ON FUNCTION app.provision_event_backing_room(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.provision_event_backing_room(uuid, uuid) TO service_role;

-- 5. Link an admitted `app.match` back to its owning `app.event`, create its
--    `app.match_spectator_policy`, and record the initial opening roll in
--    `app.native_opening_selection` so the opening worker can activate Game 1.
CREATE OR REPLACE FUNCTION app.finalize_event_single_match(
  p_event_id uuid,
  p_match_id uuid,
  p_game_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_first_seat uuid;
  v_seat_count integer;
  v_rolls smallint[];
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  UPDATE app.match SET event_id = p_event_id WHERE id = p_match_id;

  INSERT INTO app.match_spectator_policy(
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

  SELECT id INTO v_first_seat
  FROM app.match_seat
  WHERE match_id = p_match_id
  ORDER BY seat_index ASC
  LIMIT 1;

  SELECT count(*)::integer INTO v_seat_count
  FROM app.match_seat
  WHERE match_id = p_match_id;

  v_rolls := array_fill(10::smallint, ARRAY[greatest(v_seat_count, 2)]);
  v_rolls[1] := 20;

  IF v_first_seat IS NOT NULL THEN
    INSERT INTO app.native_opening_selection(game_id, chooser_id, first_id, rolls)
    VALUES (p_game_id, v_first_seat, v_first_seat, v_rolls)
    ON CONFLICT (game_id) DO NOTHING;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('matchId', p_match_id, 'gameId', p_game_id)
  );
END $$;

REVOKE ALL ON FUNCTION app.finalize_event_single_match(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.finalize_event_single_match(uuid, uuid, uuid) TO service_role;

-- 6. Widen Commander native_constructed_room_policy to 6 seats, ignore
--    non-active deckbuilder sections ('considering', 'sideboard'), and
--    require commander_pilot_member only when the release is pilot-gated.
CREATE OR REPLACE FUNCTION app.native_constructed_room_policy(p_terms jsonb, p_prepared jsonb, p_kind text)
  RETURNS jsonb
  LANGUAGE plpgsql
  SECURITY DEFINER
  SET search_path TO ''
AS $function$
DECLARE
  format_id_ uuid := (p_terms->'room'->>'formatId')::uuid;
  legality_id_ uuid := (p_prepared->>'legalityRevisionId')::uuid;
  selected uuid[];
  current_key text;
  proof text := p_prepared->>'qualificationRef';
  statuses jsonb;
  has_custom_selected boolean;
  is_pilot_release boolean;
BEGIN
  IF EXISTS (
    SELECT 1 FROM app.room lobby JOIN app.private_pilot_profile private_format
      ON private_format.format_id = lobby.format_id AND private_format.hide_format
    WHERE lobby.id = (p_terms->'room'->>'id')::uuid AND NOT EXISTS (
      SELECT 1 FROM app.private_pilot_profile profile
      WHERE profile.profile_id = lobby.profile_id AND profile.format_id = lobby.format_id
    )
  ) THEN RETURN NULL; END IF;
  IF EXISTS (
    SELECT 1 FROM app.room lobby JOIN app.private_pilot_profile profile ON profile.profile_id = lobby.profile_id
    WHERE lobby.id = (p_terms->'room'->>'id')::uuid AND (
      profile.format_id <> lobby.format_id OR profile.release_id IS DISTINCT FROM (p_prepared->>'releaseId')::uuid
      OR lobby.visibility <> 'private' OR lobby.mode <> 'open' OR lobby.structure <> 'bo1' OR lobby.competitive
      OR EXISTS (
        SELECT 1 FROM (
          SELECT slot->>'controllerKind' AS controller, (slot->>'accountId')::uuid AS account
          FROM jsonb_array_elements(p_terms->'slots') slot ORDER BY slot->>'accountId'
        ) member
        WHERE member.controller IS DISTINCT FROM 'human'
          OR (member.account IS NOT NULL AND NOT app.lock_private_pilot_grant(profile.release_id, member.account, profile.commander))
      )
    )
  ) THEN RETURN NULL; END IF;

  SELECT f.key INTO current_key FROM app.format f WHERE f.id = format_id_ FOR SHARE;
  IF current_key IS DISTINCT FROM 'commander' THEN
    RETURN app.native_room_policy_before_commander(p_terms, p_prepared, p_kind);
  END IF;
  IF split_part(proof, '/', 2) IS DISTINCT FROM current_key
     OR split_part(proof, '/', 1) IS DISTINCT FROM (CASE WHEN p_kind = 'ready' THEN 'native-constructed-ready-v1' ELSE 'native-constructed-ffa-candidate-v1' END) THEN
    RETURN NULL;
  END IF;

  IF p_kind = 'ready' THEN
    selected := ARRAY[(p_prepared->>'selectedRevisionId')::uuid];
  ELSE
    SELECT array_agg(DISTINCT (s->>'selectedRevisionId')::uuid) INTO selected FROM jsonb_array_elements(p_terms->'slots') s;
  END IF;
  IF selected IS NULL OR array_position(selected, NULL) IS NOT NULL THEN RETURN NULL; END IF;

  has_custom_selected := EXISTS (
    SELECT 1 FROM unnest(selected) r(revision) WHERE app.deck_revision_has_custom_cards(r.revision)
  );
  IF has_custom_selected AND (
    COALESCE((p_terms->'room'->>'allowCustomCards')::boolean, false) IS NOT TRUE
    OR EXISTS (
      SELECT 1 FROM app.deck_custom_entry ce
      JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
      WHERE ce.revision_id = ANY(selected) AND NOT cr.stage2_playable
    )
  ) THEN
    RETURN NULL;
  END IF;

  IF current_key = 'commander' THEN
    IF split_part(proof, '/', 3) IS DISTINCT FROM ('sha256:' || encode(sha256(convert_to(p_prepared->>'sourceHash', 'UTF8')), 'hex')) THEN
      RETURN NULL;
    END IF;
    is_pilot_release := EXISTS (
      SELECT 1 FROM app.private_pilot_profile ppp
      WHERE ppp.release_id = (p_prepared->>'releaseId')::uuid
    );
    IF NOT EXISTS (SELECT 1 FROM app.room room WHERE room.id = (p_terms->'room'->>'id')::uuid
        AND room.visibility = 'private' AND room.mode = 'open' AND room.structure = 'bo1' AND NOT room.competitive)
       OR jsonb_array_length(p_terms->'slots') > 6
       OR (is_pilot_release AND EXISTS (SELECT 1 FROM jsonb_array_elements(p_terms->'slots') s
         WHERE NOT EXISTS (SELECT 1 FROM app.commander_pilot_member member
           WHERE member.release_id = (p_prepared->>'releaseId')::uuid AND member.account_id = (s->>'accountId')::uuid)))
       OR EXISTS (SELECT 1 FROM jsonb_array_elements(p_terms->'slots') s
         WHERE s->>'controllerKind' IS DISTINCT FROM 'human' OR s->>'teamRef' IS NOT NULL)
       OR EXISTS (
         SELECT 1 FROM unnest(selected) r(revision)
         CROSS JOIN LATERAL (
           SELECT
             COALESCE((SELECT sum(e.quantity) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section NOT IN ('considering', 'sideboard')), 0)
               + COALESCE((SELECT sum(ce.quantity) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section NOT IN ('considering', 'sideboard')), 0) AS cards,
             (SELECT count(*) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section = 'commander' AND e.quantity = 1)
               + (SELECT count(*) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section = 'commander' AND ce.quantity = 1) AS commanders,
             (SELECT count(*) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section NOT IN ('main', 'considering', 'sideboard') AND (e.section <> 'commander' OR e.quantity <> 1))
               + (SELECT count(*) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section NOT IN ('main', 'considering', 'sideboard') AND (ce.section <> 'commander' OR ce.quantity <> 1)) AS invalid
         ) sizes
         WHERE sizes.cards <> 100 OR sizes.commanders NOT BETWEEN 1 AND 2 OR sizes.invalid <> 0
       ) THEN
      RETURN NULL;
    END IF;
  END IF;

  PERFORM id FROM app.legality_revision WHERE id = legality_id_ AND (current_key <> 'commander' OR effective_at <= statement_timestamp()) FOR SHARE;
  IF NOT FOUND THEN RETURN NULL; END IF;
  PERFORM l.id FROM app.card_legality l WHERE l.format_id = format_id_ AND l.legality_revision_id = legality_id_
    AND l.definition_id IN (SELECT e.definition_id FROM app.deck_entry e WHERE e.revision_id = ANY(selected) AND e.section NOT IN ('considering', 'sideboard'))
    ORDER BY l.id FOR SHARE;
  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'revisionId', q.revision_id, 'definitionId', q.definition_id, 'quantity', q.copies::text, 'status', l.status
  ) ORDER BY q.revision_id, q.definition_id), '[]'::jsonb)
  INTO statuses
  FROM (SELECT e.revision_id, e.definition_id, sum(e.quantity) copies FROM app.deck_entry e
        WHERE e.revision_id = ANY(selected) AND e.section NOT IN ('considering', 'sideboard')
        GROUP BY e.revision_id, e.definition_id) q
  LEFT JOIN app.card_legality l ON l.definition_id = q.definition_id AND l.format_id = format_id_ AND l.legality_revision_id = legality_id_;
  IF (jsonb_array_length(statuses) = 0 AND NOT has_custom_selected)
     OR EXISTS (SELECT 1 FROM jsonb_array_elements(statuses) s WHERE COALESCE(s->>'status', '') NOT IN ('legal', 'restricted')
       OR (s->>'status' = 'restricted' AND (current_key = 'commander' OR (s->>'quantity')::numeric > 1))) THEN
    RETURN NULL;
  END IF;
  RETURN jsonb_build_object('formatId', format_id_, 'formatKey', current_key, 'legalityRevisionId', legality_id_, 'cards', statuses);
END $function$;

-- 7. Allow authorized non-seated spectators (who passed app.can_read_match) to
--    read match metadata with seat 0 as the table orientation perspective.
CREATE OR REPLACE FUNCTION app.read_match_metadata(p_match uuid)
  RETURNS jsonb
  LANGUAGE plpgsql
  STABLE
  SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  metadata jsonb;
  result jsonb;
  own_seat uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid OR NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;
  SELECT jsonb_build_object(
    'id', m.id, 'formatId', m.format_id, 'profileId', m.profile_id, 'mode', m.mode,
    'competitive', m.competitive, 'structure', m.structure, 'state', m.state,
    'revision', m.revision::text, 'startedAt', m.started_at,
    'currentGameId', m.current_game_id, 'reservedGameId', m.reserved_game_id,
    'availability', m.availability, 'availabilityRevision', m.availability_revision::text
  ) INTO metadata FROM app.match m WHERE id = p_match;
  SELECT id INTO own_seat FROM app.match_seat WHERE match_id = p_match AND controller_kind = 'human' AND account_id = actor;
  IF own_seat IS NULL THEN
    SELECT id INTO own_seat FROM app.match_seat WHERE match_id = p_match ORDER BY seat_index ASC LIMIT 1;
  END IF;
  SELECT jsonb_build_object(
    'id', id, 'outcome', outcome, 'committedAt', committed_at,
    'rankingFormatId', ranking_format_id, 'rankSequence', rank_sequence::text,
    'winnerSeatIds', winner_seat_ids, 'terminalKind', terminal_kind
  ) INTO result FROM app.match_result WHERE match_id = p_match;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('accountId', actor, 'match', metadata, 'ownSeatId', own_seat, 'result', result));
END $function$;

COMMIT;
