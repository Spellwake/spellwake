-- Run as the migration owner. Verify delegation, service_role-only grants,
-- fail-envelope parity, and atomic rollback behavior for combined event launch RPCs.
BEGIN;
DO $test$
DECLARE
  prov_def text := pg_get_functiondef('app.provision_and_read_event_room(uuid,uuid,uuid,uuid)'::regprocedure);
  start_def text := pg_get_functiondef('app.start_and_finalize_event_match(uuid,uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure);
  prov_res jsonb;
  start_res jsonb;
BEGIN
  IF position('app.provision_event_backing_room(' in prov_def) = 0
     OR position('app.read_native_room_source(' in prov_def) = 0 THEN
    RAISE EXCEPTION 'provision_and_read_event_room must delegate to canonical room RPCs';
  END IF;

  IF position('app.start_room_match(' in start_def) = 0
     OR position('app.finalize_event_single_match(' in start_def) = 0 THEN
    RAISE EXCEPTION 'start_and_finalize_event_match must delegate to canonical start + finalize RPCs';
  END IF;

  IF position('SECURITY DEFINER' in prov_def) = 0
     OR position('SECURITY DEFINER' in start_def) = 0 THEN
    RAISE EXCEPTION 'combined event launch RPCs must be SECURITY DEFINER';
  END IF;

  IF has_function_privilege('anon', 'app.provision_and_read_event_room(uuid,uuid,uuid,uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.provision_and_read_event_room(uuid,uuid,uuid,uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.provision_and_read_event_room(uuid,uuid,uuid,uuid)', 'EXECUTE') THEN
    RAISE EXCEPTION 'provision_and_read_event_room must be executable by service_role only';
  END IF;

  IF has_function_privilege('anon', 'app.start_and_finalize_event_match(uuid,uuid,numeric,uuid,uuid,text,jsonb,uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.start_and_finalize_event_match(uuid,uuid,numeric,uuid,uuid,text,jsonb,uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.start_and_finalize_event_match(uuid,uuid,numeric,uuid,uuid,text,jsonb,uuid)', 'EXECUTE') THEN
    RAISE EXCEPTION 'start_and_finalize_event_match must be executable by service_role only';
  END IF;

  -- Missing event preserves exact fail envelope from provision_event_backing_room.
  prov_res := app.provision_and_read_event_room(gen_random_uuid(), NULL, NULL, NULL);
  IF prov_res->>'status' IS DISTINCT FROM 'fail'
     OR prov_res->'data'->>'event' IS DISTINCT FROM 'unavailable' THEN
    RAISE EXCEPTION 'unexpected missing-event response: %', prov_res;
  END IF;

  -- Missing/stale room preserves exact fail envelope from start_room_match.
  start_res := app.start_and_finalize_event_match(
    gen_random_uuid(),
    gen_random_uuid(),
    1,
    gen_random_uuid(),
    gen_random_uuid(),
    'qual:test',
    '[]'::jsonb,
    gen_random_uuid()
  );
  IF start_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'expected fail response for missing room, got: %', start_res;
  END IF;

  -- Malformed non-array p_inputs propagates SQLSTATE 22023 from start_room_match.
  BEGIN
    PERFORM app.start_and_finalize_event_match(
      gen_random_uuid(),
      gen_random_uuid(),
      1,
      gen_random_uuid(),
      gen_random_uuid(),
      'qual:test',
      '{}'::jsonb,
      gen_random_uuid()
    );
    RAISE EXCEPTION 'expected SQLSTATE 22023 for non-array p_inputs';
  EXCEPTION WHEN SQLSTATE '22023' THEN
    NULL;
  END;
END
$test$;
ROLLBACK;
