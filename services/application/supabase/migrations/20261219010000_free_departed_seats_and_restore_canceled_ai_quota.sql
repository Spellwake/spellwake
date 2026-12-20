-- 1. Release human seats that conceded or were eliminated from a running
--    single-match (bo1) multiplayer (3+ seat) game so they can immediately
--    join or create a new table without waiting for remaining players to finish.
-- 2. Restore daily AI usage reservations when a table cancels on the 2-minute
--    opening load timeout before any game opens.

CREATE OR REPLACE FUNCTION app.seat_departed_active_game(
  p_match uuid,
  p_seat uuid
) RETURNS boolean
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = '' AS $$
  SELECT p_match IS NOT NULL
    AND p_seat IS NOT NULL
    AND EXISTS (
      SELECT 1
      FROM app.match m
      WHERE m.id = p_match
        AND m.structure = 'bo1'
        AND m.current_game_id IS NOT NULL
        AND (
          SELECT count(*) FROM app.match_seat s WHERE s.match_id = m.id
        ) >= 3
        AND (
          EXISTS (
            SELECT 1
            FROM app.command_receipt r
            WHERE r.scope = 'native_player_v1'
              AND r.state = 'accepted'
              AND r.target_ref = m.current_game_id::text
              AND r.principal_key = 'native-seat:' || p_seat::text
              AND r.normalized_source->'original'->'action'->>'kind' = 'concede'
          )
          OR EXISTS (
            SELECT 1
            FROM app.command_receipt r
            WHERE r.scope = 'native_seat_elimination_v1'
              AND r.state = 'accepted'
              AND r.principal_key = 'native-seat:' || m.current_game_id::text || ':' || p_seat::text
          )
        )
    )
$$;

REVOKE ALL ON FUNCTION app.seat_departed_active_game(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.seat_departed_active_game(uuid, uuid) TO postgres;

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
      AND NOT app.seat_departed_active_game(m.id, ms.id)
  )
$$;

REVOKE ALL ON FUNCTION app.account_has_active_match(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.account_has_active_match(uuid, uuid) TO postgres;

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
      AND NOT (
        e.state = 'running'
        AND e.tournament_structure = 'single_match'
        AND EXISTS (
          SELECT 1
          FROM app.match m
          JOIN app.match_seat ms ON ms.match_id = m.id
          WHERE m.event_id = e.id
            AND m.state IN ('admitting', 'ready', 'active', 'between_games')
            AND ms.account_id = p_account
            AND ms.controller_kind = 'human'
            AND app.seat_departed_active_game(m.id, ms.id)
        )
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

REVOKE ALL ON FUNCTION app.account_has_active_sync_event(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.account_has_active_sync_event(uuid) TO postgres;

CREATE OR REPLACE FUNCTION app.read_my_active_session()
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_match jsonb := NULL;
  v_event jsonb := NULL;
  v_opening jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT jsonb_build_object(
    'matchId', m.id,
    'state', m.state,
    'mode', m.mode,
    'structure', m.structure,
    'eventId', m.event_id,
    'eventPairingId', m.event_pairing_id
  )
  INTO v_match
  FROM app.match m
  JOIN app.match_seat ms ON ms.match_id = m.id
  LEFT JOIN app.event ev ON ev.id = m.event_id
  LEFT JOIN app.event_pairing ep ON ep.id = m.event_pairing_id
  LEFT JOIN app.event_participant ep_me
    ON ep_me.event_id = m.event_id AND ep_me.account_id = actor
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.state NOT IN ('completed', 'canceled', 'abandoned', 'voided', 'no_contest')
    AND NOT EXISTS (SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id)
    AND NOT app.seat_departed_active_game(m.id, ms.id)
    AND (ev.id IS NULL OR ev.state NOT IN ('completed', 'canceled', 'abandoned'))
    AND (ep.id IS NULL OR ep.state NOT IN ('completed', 'forfeited', 'canceled'))
    AND coalesce(ep_me.dropped, false) = false
  ORDER BY m.started_at DESC NULLS LAST, m.id DESC
  LIMIT 1;

  IF v_match IS NOT NULL AND v_match->>'state' IN ('ready', 'active') THEN
    SELECT jsonb_build_object(
      'gameId', coalesce(w.game_id, o.game_id), 'chooserSeatId', o.chooser_id, 'firstSeatId', o.first_id,
      'yourChoice', o.chooser_id = viewer.id,
      'rollRounds', o.roll_rounds,
      'seats', (
        SELECT jsonb_agg(jsonb_build_object(
          'seatId', s.id, 'name', CASE WHEN a.state = 'active' THEN a.username END,
          'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier END,
          'diceId', CASE
            WHEN s.controller_kind = 'ai'
              THEN app.resolve_bot_appearance(s.id, NULL)->>'diceId'
            WHEN deck_owner.state IN ('active', 'deletion_pending')
              THEN app.resolve_account_appearance(deck_owner.id, d.back_id, d.sleeve_id, d.dice_id, d.playmat_id)->>'diceId'
            ELSE '00000000-0000-4000-8000-000000000003' END
        ) ORDER BY s.seat_index)
        FROM app.match_seat s
        JOIN app.deck_revision r ON r.id = s.source_revision_id
        JOIN app.deck d ON d.id = r.deck_id
        LEFT JOIN app.account deck_owner ON deck_owner.id = coalesce(d.account_id, s.sponsor_id)
        LEFT JOIN app.account a ON a.id = s.account_id
        WHERE s.match_id = m.id
      )
    ) INTO v_opening
    FROM app.match m
    JOIN app.match_seat viewer ON viewer.match_id = m.id AND viewer.account_id = actor
    LEFT JOIN app.native_opening_selection o ON o.game_id = coalesce(m.reserved_game_id, m.current_game_id)
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL
    WHERE m.id = (v_match->>'matchId')::uuid
      AND (w.game_id IS NOT NULL OR jsonb_array_length(o.roll_rounds) > 0 OR (
        m.structure = 'bo3' AND o.roll_rounds = '[]'::jsonb AND EXISTS (
          SELECT 1 FROM app.game g
          WHERE g.id = o.game_id AND g.match_id = m.id AND g.game_index > 0
        )
      ));
    IF v_opening->'chooserSeatId' = 'null'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('preparing', true, 'yourChoice', false, 'rollRounds', '[]'::jsonb);
    ELSIF v_opening->'rollRounds' = '[]'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('fromPreviousGame', true);
    END IF;
    IF v_opening IS NOT NULL THEN
      v_match := v_match || jsonb_build_object('opening', v_opening);
    END IF;
  END IF;

  SELECT jsonb_build_object(
    'eventId', e.id,
    'title', e.title,
    'state', e.state,
    'playMode', e.play_mode,
    'cardSource', e.card_source,
    'tournamentStructure', e.tournament_structure,
    'currentRound', e.current_round,
    'totalRounds', e.total_rounds,
    'isHost', coalesce(e.host_account_id = actor, false),
    'hostIsSpectator', coalesce(e.host_account_id = actor AND e.host_is_spectator, false),
    'participantId', ep.id,
    'seatIndex', ep.seat_index
  )
  INTO v_event
  FROM app.event e
  LEFT JOIN app.event_participant ep
    ON ep.event_id = e.id AND ep.account_id = actor AND ep.active_commitment AND NOT ep.dropped
  WHERE e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
    AND (
      (
        ep.id IS NOT NULL
        AND NOT (
          e.state = 'running'
          AND e.tournament_structure = 'single_match'
          AND EXISTS (
            SELECT 1
            FROM app.match m
            JOIN app.match_seat ms ON ms.match_id = m.id
            WHERE m.event_id = e.id
              AND m.state IN ('admitting', 'ready', 'active', 'between_games')
              AND ms.account_id = actor
              AND ms.controller_kind = 'human'
              AND app.seat_departed_active_game(m.id, ms.id)
          )
        )
      )
      OR (e.host_account_id = actor AND e.host_is_spectator)
    )
  ORDER BY e.created_at DESC
  LIMIT 1;

  IF v_event->>'isHost' = 'true' AND v_event->>'state' = 'running'
     AND v_event->>'tournamentStructure' = 'single_match' AND EXISTS (
    SELECT 1 FROM app.match m
    LEFT JOIN app.native_opening_selection o ON o.game_id = m.reserved_game_id
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL
    WHERE m.event_id = (v_event->>'eventId')::uuid AND m.state = 'ready'
      AND (w.game_id IS NOT NULL OR (o.first_id IS NULL AND o.choice_expires_at > now()))
  ) THEN
    v_event := v_event || jsonb_build_object('awaitingStarter', true);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'activeMatch', v_match,
      'activeSyncEvent', v_event
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.read_my_active_session() FROM PUBLIC, anon, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_active_session() TO authenticated, service_role;

CREATE OR REPLACE FUNCTION app.expire_table_load(p_game uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  parent uuid;
  v_room uuid;
  m app.match;
  source text := 'opening-load-timeout:' || p_game::text;
  incident jsonb;
  outcome jsonb;
BEGIN
  SELECT g.match_id, candidate.room_id INTO parent, v_room
  FROM app.opening_wait w
  JOIN app.game g ON g.id = w.game_id
  JOIN app.match candidate ON candidate.id = g.match_id
  WHERE w.game_id = p_game AND w.deadline_at <= clock_timestamp()
    AND w.released_at IS NULL AND w.canceled_at IS NULL
    AND g.state = 'reserved' AND g.game_index = 0
    AND candidate.reserved_game_id = g.id AND candidate.state = 'ready'
    AND candidate.availability = 'available';
  IF NOT FOUND THEN RETURN; END IF;

  PERFORM id FROM app.account WHERE id IN (
    SELECT account_id FROM app.match_seat WHERE match_id = parent
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = parent
  ) ORDER BY id FOR NO KEY UPDATE;
  PERFORM id FROM app.room WHERE id = v_room FOR NO KEY UPDATE;
  PERFORM b.id FROM app.ai_runner_binding b JOIN app.room_slot slot ON slot.id = b.room_slot_id
  WHERE slot.room_id = v_room OR b.match_seat_id IN (SELECT id FROM app.match_seat WHERE match_id = parent)
  ORDER BY b.id FOR NO KEY UPDATE OF b;
  SELECT * INTO m FROM app.match WHERE id = parent AND state = 'ready'
    AND availability = 'available' AND reserved_game_id = p_game FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN; END IF;

  UPDATE app.opening_wait SET canceled_at = clock_timestamp()
  WHERE game_id = p_game AND deadline_at <= clock_timestamp()
    AND released_at IS NULL AND canceled_at IS NULL;
  IF NOT FOUND THEN RETURN; END IF;

  -- Restore any reserved daily AI quota since zero games ever opened.
  PERFORM app.restore_ai_usage_reservation(m.id);

  incident := app.pause_match_between_games(m.id, m.revision, m.availability_revision,
    clock_timestamp(), 'server_process', source, p_game);
  IF incident->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='opening timeout lost its reservation';
  END IF;
  outcome := app.finalize_unrecoverable_match(m.id, m.revision + 1, m.availability_revision + 1,
    (incident#>>'{data,incidentId}')::uuid, source);
  IF outcome->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='opening timeout failed to settle';
  END IF;
END $$;

REVOKE ALL ON FUNCTION app.expire_table_load(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
