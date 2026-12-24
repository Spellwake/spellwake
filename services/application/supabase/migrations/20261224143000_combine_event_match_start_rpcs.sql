-- Collapse the sequential single-match event launch RPC chain on Postgres:
--   1. provision_and_read_event_room: delegates to provision_event_backing_room and,
--      when phase = 'ready', embeds read_native_room_source in the same transaction.
--   2. start_and_finalize_event_match: delegates atomically to start_room_match +
--      finalize_event_single_match and reports pendingStarter so pure human matches
--      skip the redundant post-launch game-opening read.
-- Zero duplicated business logic: both wrappers strictly invoke the four canonical
-- RPCs and preserve every lock, receipt, quota, and error envelope.

CREATE OR REPLACE FUNCTION app.provision_and_read_event_room(
  p_event_id uuid,
  p_profile_id uuid DEFAULT NULL::uuid,
  p_legality uuid DEFAULT NULL::uuid,
  p_release uuid DEFAULT NULL::uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  v_prov jsonb;
  v_room jsonb;
BEGIN
  v_prov := app.provision_event_backing_room(
    p_event_id,
    p_profile_id,
    p_legality,
    p_release
  );
  IF v_prov->>'status' = 'success'
     AND v_prov->'data'->>'phase' = 'ready'
     AND p_legality IS NOT NULL
     AND p_release IS NOT NULL
  THEN
    v_room := app.read_native_room_source(
      (v_prov->'data'->>'roomId')::uuid,
      (v_prov->'data'->>'revision')::numeric,
      p_release,
      p_legality
    );
    IF v_room->>'status' = 'success' THEN
      RETURN jsonb_build_object(
        'status', 'success',
        'data', (v_prov->'data') || jsonb_build_object('roomSource', v_room->'data')
      );
    END IF;
  END IF;
  RETURN v_prov;
END;
$function$;

CREATE OR REPLACE FUNCTION app.start_and_finalize_event_match(
  p_event_id uuid,
  p_room uuid,
  p_expected numeric,
  p_release uuid,
  p_legality uuid,
  p_qualification text,
  p_inputs jsonb,
  p_request uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  v_start jsonb;
  v_fin jsonb;
  v_match_id uuid;
  v_game_id uuid;
  v_pending_starter boolean := false;
BEGIN
  v_start := app.start_room_match(
    p_room,
    p_expected,
    p_release,
    p_legality,
    p_qualification,
    p_inputs,
    p_request
  );
  IF v_start->>'status' IS DISTINCT FROM 'success' THEN
    RETURN v_start;
  END IF;

  v_match_id := (v_start->'data'->>'resourceId')::uuid;
  v_game_id := (v_start->'data'->>'gameId')::uuid;

  v_fin := app.finalize_event_single_match(p_event_id, v_match_id, v_game_id);
  IF v_fin->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING
      ERRCODE = 'P0001',
      MESSAGE = 'finalize_event_single_match rejected reserved match';
  END IF;

  SELECT EXISTS (
    SELECT 1
    FROM app.native_opening_selection s
    WHERE s.game_id = v_game_id
      AND s.first_id IS NULL
  )
  INTO v_pending_starter;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'resourceId', v_match_id,
      'gameId', v_game_id,
      'pendingStarter', v_pending_starter
    )
  );
END;
$function$;

REVOKE ALL ON FUNCTION app.provision_and_read_event_room(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.provision_and_read_event_room(uuid, uuid, uuid, uuid)
  TO service_role;

REVOKE ALL ON FUNCTION app.start_and_finalize_event_match(uuid, uuid, numeric, uuid, uuid, text, jsonb, uuid)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.start_and_finalize_event_match(uuid, uuid, numeric, uuid, uuid, text, jsonb, uuid)
  TO service_role;
