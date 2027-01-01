BEGIN;

-- Deck faces and colours can change without a deck write. Sum transactional
-- counters so every commit is visible in the same snapshot as its artwork,
-- even when concurrent publishers commit in reverse order.
CREATE TABLE app.catalogue_projection_generation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  generation bigint NOT NULL
);
INSERT INTO app.catalogue_projection_generation (generation) VALUES (0);
ALTER TABLE app.catalogue_projection_generation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.catalogue_projection_generation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.catalogue_projection_generation
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.advance_catalogue_projection_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  -- Publication and dynamic sync can take printing and definition locks in
  -- opposite orders. Never wait for another writer's counter while holding
  -- either lock. Reuse unlocked counters, adding one only under contention.
  UPDATE app.catalogue_projection_generation SET generation = generation + 1
  WHERE id = (SELECT id FROM app.catalogue_projection_generation LIMIT 1 FOR UPDATE SKIP LOCKED);
  IF NOT FOUND THEN
    INSERT INTO app.catalogue_projection_generation (generation) VALUES (1);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_catalogue_projection_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER deck_definition_generation
  AFTER INSERT OR DELETE OR TRUNCATE OR UPDATE OF name, colors, color_identity ON app.card_definition
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_catalogue_projection_generation();
CREATE TRIGGER deck_printing_generation
  AFTER INSERT OR DELETE OR TRUNCATE OR UPDATE OF definition_id, image_ref, external_printing_ref, language, finish ON app.printing
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_catalogue_projection_generation();

-- Only expose an opaque validator for the original bearer. Every machine can
-- observe a committed write, including other participants' rewards, webhook
-- processing and background jobs, without a second mutation/invalidation path.
CREATE FUNCTION app.read_my_projection_version(p_library boolean)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid;
  dependencies jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  actor := (authority->'data'->>'accountId')::uuid;
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;

  -- Row versions are equality markers for a 15-second cache, never sequence
  -- numbers. Both projections use profile defaults (including the deck pet).
  SELECT jsonb_build_array(a.xmin::text, p.xmin::text,
    CASE WHEN p_library THEN
      -- Sealed revisions, their entries and pool rules are immutable. Edits
      -- replace the deck's current revision. Include custom vault changes too.
      jsonb_build_array(
        (SELECT sum(generation) FROM app.catalogue_projection_generation),
        -- This definer bypasses format_catalogue_read. Apply its caller-bound
        -- visibility predicates once per owned format, including Cube grants.
        -- A hidden format contributes neither descriptors nor deck versions.
        (SELECT jsonb_agg(jsonb_build_array(f.id, f.key, f.name, owned.versions) ORDER BY f.id)
         FROM (
           SELECT d.format_id, jsonb_agg(jsonb_build_array(d.id, d.xmin::text) ORDER BY d.id) AS versions
           FROM app.deck d WHERE d.account_id = actor AND d.source_kind = 'account'
           GROUP BY d.format_id
         ) owned
         JOIN app.format f ON f.id = owned.format_id
         WHERE (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
           AND app.private_pilot_format_visible(f.id)),
        (SELECT jsonb_agg(jsonb_build_array(c.id,c.xmin::text) ORDER BY c.id)
         FROM app.custom_card c WHERE c.account_id = actor))
    ELSE
      -- Posting and hold-line/state triggers already advance the coin row.
      -- Completed participation is append-only. Trade eligibility also has
      -- a seven-day boundary independent of writes.
      jsonb_build_array(
        (SELECT jsonb_build_array(i.id,i.revision,i.xmin::text)
         FROM app.asset_owner o
         JOIN app.inventory_asset i ON i.owner_id = o.id
         JOIN app.asset_definition d ON d.id = i.asset_definition_id
         WHERE o.account_id = actor AND d.kind = 'coin' AND d.currency_key = 'coin'),
        (SELECT count(*) FROM app.game_participation g WHERE g.account_id = actor),
        statement_timestamp() >= a.created_at + interval '168 hours')
    END)
  INTO STRICT dependencies
  FROM app.account a JOIN app.profile p ON p.account_id = a.id WHERE a.id = actor;

  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data',
    'version',encode(sha256(convert_to(dependencies::text,'UTF8')),'hex')));
END $$;

-- Stamp the fill in its own statement snapshot. A racing edit (even a
-- create/delete pair) cannot publish payload B under an earlier validator A.
-- Keep the actual owner projections under the caller's original RLS.
CREATE FUNCTION app.read_my_versioned_projection(p_library boolean, p_after uuid, p_limit integer)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  context jsonb := app.read_my_projection_version(p_library);
  result jsonb;
BEGIN
  IF context->>'status' IS DISTINCT FROM 'success' THEN RETURN context; END IF;
  result := CASE WHEN p_library THEN app.read_my_deck_library(p_after,p_limit)
                 ELSE app.read_my_account() END;
  IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
  RETURN jsonb_build_object('status','success','data',
    (context->'data') || jsonb_build_object('projection',result->'data'));
END $$;

REVOKE ALL ON FUNCTION app.read_my_projection_version(boolean),
  app.read_my_versioned_projection(boolean,uuid,integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_projection_version(boolean),
  app.read_my_versioned_projection(boolean,uuid,integer) TO authenticated;
COMMIT;
