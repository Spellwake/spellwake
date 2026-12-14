BEGIN;

-- The window and the actual game projection must agree. Host identity can admit
-- an existing host-only table, but never changes which cards or turns it shows.
CREATE FUNCTION app.match_viewing_policy(p_match uuid, p_actor uuid)
RETURNS TABLE(delay_seconds int, reveal_hands boolean, overlay_enabled boolean, is_organizer boolean)
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  WITH access AS (
    SELECT m.id, m.competitive OR coalesce(e.is_ranked, false) AS ranked,
      p.allow_spectators, p.delay_seconds AS configured_delay, p.broadcast_overlay_enabled,
      e.host_account_id = p_actor AND e.host_is_spectator AND NOT EXISTS (
        SELECT 1 FROM app.event_participant ep
        WHERE ep.event_id = e.id AND ep.account_id = p_actor AND NOT ep.dropped
      ) AS watching_host,
      NOT m.competitive AND m.host_id = p_actor
        AND EXISTS (SELECT 1 FROM app.match_seat s WHERE s.match_id = m.id AND s.controller_kind = 'ai')
        AND NOT EXISTS (SELECT 1 FROM app.match_seat s WHERE s.match_id = m.id AND s.controller_kind = 'human')
        AS ai_host,
      m.state NOT IN ('completed', 'no_contest') AND EXISTS (
        SELECT 1 FROM app.match_seat s
        WHERE s.match_id = m.id AND p_actor IN (s.account_id, s.sponsor_id)
      ) AS playing
    FROM app.match m
    LEFT JOIN app.event e ON e.id = m.event_id
    LEFT JOIN app.match_spectator_policy p ON p.match_id = m.id
    WHERE m.id = p_match AND p_actor IS NOT NULL
  )
  SELECT CASE WHEN a.ranked THEN greatest(a.configured_delay, 180)
              ELSE coalesce(a.configured_delay, 0) END,
         NOT a.ranked, coalesce(a.broadcast_overlay_enabled, true),
         coalesce(a.watching_host, false) OR a.ai_host OR EXISTS (
           SELECT 1 FROM app.swiss_pairing sp
           JOIN app.swiss_tournament st ON st.id = sp.tournament_id
           WHERE sp.match_id = a.id AND st.created_by = p_actor
         )
  FROM access a
  WHERE (NOT a.playing OR a.ai_host)
    AND coalesce(a.allow_spectators, a.watching_host OR a.ai_host)
$$;
REVOKE ALL ON FUNCTION app.match_viewing_policy(uuid,uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_spectator_stream_window(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  policy record;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  SELECT * INTO policy FROM app.match_viewing_policy(p_match, actor);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('spectator','spectating is disabled for this match'));
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'matchId', p_match,
    'delaySeconds', policy.delay_seconds,
    'visibleThroughAt', to_char(
      (clock_timestamp() - make_interval(secs => policy.delay_seconds)) AT TIME ZONE 'UTC',
      'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'
    ),
    'revealHandsAfterDelay', policy.reveal_hands,
    'broadcastOverlayEnabled', policy.overlay_enabled,
    'isOrganizer', policy.is_organizer
  ));
END $$;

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
  policy record;
  v_through numeric;
  v_cutoff timestamptz;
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

  SELECT * INTO policy FROM app.match_viewing_policy(v_match_id, player.id);
  IF NOT FOUND THEN
    RETURN unavailable;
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

  IF response->>'status' IS DISTINCT FROM 'success' THEN
    RETURN unavailable;
  END IF;

  -- Admit a contiguous prefix only, even if the clock moved backwards.
  -- Never release the latest state just because the match itself is old.
  v_cutoff := clock_timestamp() - make_interval(secs => policy.delay_seconds);
  SELECT least(
    (response #>> '{data,source,lastEventSequence}')::numeric,
    coalesce(min(e.sequence) FILTER (WHERE e.accepted_at > v_cutoff) - 1, max(e.sequence))
  ) INTO v_through
  FROM app.game_event e WHERE e.game_id = p_game AND e.context_id = p_context
  HAVING count(*) > 0;
  IF v_through IS NULL OR v_through < 0 THEN
    RETURN unavailable;
  END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'spectatorAccountId', player.id,
    'orientation', response->'data',
    'through', v_through::text,
    'revealHands', policy.reveal_hands
  ));
END $$;

REVOKE ALL ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid) TO service_role;

COMMIT;
