-- A camera seat is not a participant credential. Return a distinct service-only
-- envelope, so older participant decoders reject spectator reads during rollout.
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
    ELSE
      SELECT * INTO v_pol FROM app.match_spectator_policy WHERE match_id = v_match_id;
      IF NOT FOUND OR NOT v_pol.allow_spectators THEN
        RETURN unavailable;
      END IF;
      v_delay := greatest(v_pol.delay_seconds, 180);
      v_reveal := v_pol.reveal_hands_after_delay;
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

  IF response->>'status' IS DISTINCT FROM 'success' THEN
    RETURN unavailable;
  END IF;

  -- Admit a contiguous prefix only, even if the clock moved backwards.
  -- Never release the latest state just because the match itself is old.
  v_cutoff := clock_timestamp() - make_interval(secs => v_delay);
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
    'revealHands', v_reveal
  ));
END $$;

REVOKE ALL ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_spectator_access(uuid, uuid, uuid, uuid) TO service_role;
