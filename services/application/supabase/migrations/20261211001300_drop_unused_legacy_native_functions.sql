-- Remove 10 legacy native-worker and pilot-catalogue SQL functions that have
-- zero remaining callers across Rust, TypeScript, SQL triggers/policies, or tests.
BEGIN;

DROP FUNCTION IF EXISTS app.adopt_native_response_wait(uuid, uuid, text, text, numeric, text, text, text, uuid, uuid[]);
DROP FUNCTION IF EXISTS app.begin_commander_pilot_catalogue(jsonb);
DROP FUNCTION IF EXISTS app.deliver_native_between_decision(uuid, numeric, numeric, uuid, integer, uuid, text, text, text);
DROP FUNCTION IF EXISTS app.dispatch_validated_countdowns(integer);
DROP FUNCTION IF EXISTS app.enqueue_private_eight_format_pilot_wake(uuid, uuid, text, text);
DROP FUNCTION IF EXISTS app.pause_native_host_exit(uuid, timestamp with time zone, integer, text);
DROP FUNCTION IF EXISTS app.read_native_countdown_work(uuid, integer);
DROP FUNCTION IF EXISTS app.read_native_restore_original(uuid, uuid, jsonb);
DROP FUNCTION IF EXISTS app.register_native_host_watch(uuid, text);
DROP FUNCTION IF EXISTS app.reserve_native_entropy_seed(uuid, uuid, text, numeric);

NOTIFY pgrst, 'reload schema';
COMMIT;
