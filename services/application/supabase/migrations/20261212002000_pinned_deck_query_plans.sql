BEGIN;

-- Local and imported releases can arrive outside the dynamic publisher.
-- A fresh release ID absent from pg_stats was estimated at one program.
-- PostgreSQL then scanned all 33k programs *per card* in the correlated
-- ambiguity checks. Use the average release cardinality for these lookups
-- even on the very first call after a bulk load. Plans still use the actual
-- release and revision keys. This changes no timeouts or eligibility rules.
-- Scope this to the functions doing release lookups, never the connection.
ALTER FUNCTION app.select_ai_pool_deck(jsonb) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.lobby_deck_issue(app.event,uuid) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.read_native_room_source(uuid,numeric,uuid,uuid) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.native_deck_source(uuid,uuid) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.read_native_admission_source(uuid) SET plan_cache_mode = force_generic_plan;
ALTER FUNCTION app.read_native_between_source(uuid,numeric,uuid) SET plan_cache_mode = force_generic_plan;

COMMIT;
