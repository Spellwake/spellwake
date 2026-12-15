-- Operator switch: UPDATE app.ranked_matchmaking_policy SET ranked_bo3_enabled = true;
-- Existing searches, claimed rooms, events and hosted matches keep their original terms.
BEGIN;

CREATE TABLE IF NOT EXISTS app.ranked_matchmaking_policy (
  singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
  ranked_bo3_enabled boolean NOT NULL DEFAULT false
);
ALTER TABLE app.ranked_matchmaking_policy ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON app.ranked_matchmaking_policy FROM PUBLIC, anon, authenticated, service_role;
INSERT INTO app.ranked_matchmaking_policy DEFAULT VALUES ON CONFLICT DO NOTHING;

-- Keep the immutable release profiles intact. Filter before paging so ordinals stay
-- contiguous. A profile with no available choices still works for table creation.
CREATE OR REPLACE FUNCTION app.available_matchmaking_config(config jsonb)
RETURNS jsonb
LANGUAGE sql STABLE STRICT SET search_path = ''
AS $$
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM app.ranked_matchmaking_policy WHERE ranked_bo3_enabled
  ) THEN config ELSE (
    SELECT jsonb_set(config, '{configurations}', jsonb_agg(item ORDER BY ordinal))
    FROM jsonb_array_elements(config->'configurations') WITH ORDINALITY AS c(item, ordinal)
    WHERE item->>'key' !~ '-ranked-bo3$'
  ) END
$$;
REVOKE ALL ON FUNCTION app.available_matchmaking_config(jsonb) FROM PUBLIC, anon, authenticated, service_role;

-- Keep the existing account, pilot visibility, pagination and replay checks. Fail
-- the migration if an upstream definition has changed at any of the insertion points.
DO $patch$
DECLARE
  src text;
  marker text;
BEGIN
  src := pg_get_functiondef('app.read_table_profiles(uuid,integer)'::regprocedure);
  marker := '''hasMatchmaking'',matchmaking_config IS NOT NULL';
  IF position('app.available_matchmaking_config(' IN src) = 0 THEN
    IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Missing profile availability check'; END IF;
    EXECUTE replace(src, marker, '''hasMatchmaking'',app.available_matchmaking_config(matchmaking_config) IS NOT NULL');
  END IF;

  src := pg_get_functiondef('app.read_table_profile_configurations(uuid,integer,integer)'::regprocedure);
  marker := 'SELECT matchmaking_config INTO configuration';
  IF position('app.available_matchmaking_config(' IN src) = 0 THEN
    IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Missing configuration lookup'; END IF;
    EXECUTE replace(src, marker, 'SELECT app.available_matchmaking_config(matchmaking_config) INTO configuration');
  END IF;

  -- Both the authenticated command and direct callers enter here. Check the actual
  -- resolved structure after receipt replay and validation, before inserting any entry.
  src := pg_get_functiondef('app.enqueue_matchmaking_intent(uuid,text,boolean,jsonb,uuid)'::regprocedure);
  marker := 'choices := choices || jsonb_build_array(choice ||';
  IF position('app.ranked_matchmaking_policy' IN src) = 0 THEN
    IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Missing queue choice normalization'; END IF;
    EXECUTE replace(src, marker, $guard$IF p_competitive AND configuration->>'structure' = 'bo3'
         AND NOT EXISTS (SELECT 1 FROM app.ranked_matchmaking_policy WHERE ranked_bo3_enabled FOR SHARE) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('choice', 'unsupported format, profile or AI allowance'));
      END IF;
      $guard$ || marker);
  END IF;
END $patch$;
COMMIT;
