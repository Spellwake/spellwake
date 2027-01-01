-- Sealed SKUs have their own executable contents. A legacy booster recipe
-- (potentially from an entirely different set) is not evidence for that draw.
ALTER TABLE app.pack_open_receipt
  ALTER COLUMN recipe_id DROP NOT NULL,
  ADD COLUMN sealed_product_id uuid REFERENCES app.sealed_product(id) ON DELETE RESTRICT,
  ADD CONSTRAINT pack_open_one_source CHECK (num_nonnulls(recipe_id, sealed_product_id) = 1);
CREATE INDEX pack_open_receipt_sealed_product_id_idx ON app.pack_open_receipt(sealed_product_id);

-- Validate printing references when sheets change, not for every shop visitor.
-- Sheet keys are checked separately against every variant at read time.
ALTER TABLE app.sealed_product_sheet ADD COLUMN entries_qualified boolean NOT NULL DEFAULT false;

CREATE FUNCTION app.qualify_sealed_sheet() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  NEW.entries_qualified := NOT EXISTS (
    SELECT FROM jsonb_array_elements(NEW.entries_json) e
    LEFT JOIN app.printing p ON p.id = (e->>'printingId')::uuid
    WHERE p.id IS NULL OR coalesce(e->>'weight', '1') !~ '^[1-9][0-9]{0,18}$'
  );
  RETURN NEW;
EXCEPTION WHEN invalid_text_representation THEN
  NEW.entries_qualified := false;
  RETURN NEW;
END;
$$;
REVOKE ALL ON FUNCTION app.qualify_sealed_sheet() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER qualify_sealed_sheet BEFORE INSERT OR UPDATE OF entries_json, entries_qualified
ON app.sealed_product_sheet FOR EACH ROW EXECUTE FUNCTION app.qualify_sealed_sheet();
UPDATE app.sealed_product_sheet SET entries_qualified = false;

-- Return the executable path, or NULL if even one possible draw/grant is
-- unavailable. Follow the same child resolvers as open_pack and reject cycles.
CREATE FUNCTION app.sealed_opening_kind(sp app.sealed_product, ancestors uuid[] DEFAULT '{}')
RETURNS text LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE
  child app.sealed_product;
  grants jsonb;
  variant jsonb;
  slot jsonb;
  card_count integer;
BEGIN
  IF sp.id IS NULL OR sp.id = ANY(ancestors) OR cardinality(ancestors) >= 16 THEN
    RETURN NULL;
  END IF;
  ancestors := array_append(ancestors, sp.id);

  IF sp.authored_contents_json IS NOT NULL THEN
    IF EXISTS (
      SELECT FROM jsonb_array_elements(sp.authored_contents_json->'fixedCards') f
      LEFT JOIN app.printing p ON p.id = (f->>'printingId')::uuid
      WHERE p.id IS NULL OR coalesce(f->>'quantity', '1') !~ '^[1-9][0-9]{0,5}$'
    ) THEN RETURN NULL; END IF;
    -- Each receipt exposes a single reveal pack, capped at 400 cards.
    IF (SELECT sum(coalesce((f->>'quantity')::integer, 1))
        FROM jsonb_array_elements(sp.authored_contents_json->'fixedCards') f) > 400
      OR jsonb_array_length(sp.authored_contents_json->'sealedGrants') > 240 THEN RETURN NULL; END IF;
    grants := sp.authored_contents_json->'sealedGrants';
  ELSIF sp.is_container AND sp.pack_count > 1 AND sp.product_line IN (
    'commander_deck','precon_deck','duel_deck','starter_kit','theme_booster','secret_lair','box_set'
  ) THEN
    grants := app.resolve_set_of_n_children(sp, sp.pack_count);
    IF jsonb_array_length(grants) = 0 THEN RETURN NULL; END IF;
  ELSIF sp.product_line IN ('sealed_case','booster_box','bundle','gift_bundle','prerelease_pack')
    AND upper(sp.set_code) <> 'SLD' AND lower(sp.title) NOT LIKE '%secret lair%' THEN
    child := app.resolve_container_child_sealed_product(sp, false);
    IF app.sealed_opening_kind(child, ancestors) IS NULL THEN RETURN NULL; END IF;
    IF sp.product_line = 'gift_bundle' AND coalesce(sp.pack_count, sp.pack_equivalent_units) >= 2 THEN
      child := app.resolve_container_child_sealed_product(sp, true);
      IF child.id IS NOT NULL AND app.sealed_opening_kind(child, ancestors) IS NULL THEN RETURN NULL; END IF;
    END IF;
    RETURN 'container';
  ELSIF sp.is_container OR sp.product_line NOT IN (
    'play_booster','draft_booster','set_booster','collector_booster','jumpstart_booster',
    'theme_booster','promo_pack','tournament_pack'
  ) THEN
    RETURN NULL;
  ELSE
    IF sp.booster_config_json IS NULL THEN
      -- Only an explicit SKU link can substitute for missing native sheets.
      RETURN (SELECT 'legacy' FROM app.booster_product bp
        JOIN app.booster_recipe r ON r.product_id = bp.id
        WHERE bp.sealed_product_id = sp.id AND r.opening_plan IS NOT NULL
          AND r.opening_qualified_at IS NOT NULL AND r.qualified_at IS NOT NULL LIMIT 1);
    END IF;
    IF NOT sp.active OR length(sp.sku_key) > 96
      OR jsonb_typeof(sp.booster_config_json->'variants') IS DISTINCT FROM 'array'
      OR jsonb_array_length(sp.booster_config_json->'variants') = 0 THEN RETURN NULL; END IF;
    FOR variant IN SELECT value FROM jsonb_array_elements(sp.booster_config_json->'variants') LOOP
      IF coalesce(variant->>'weight','1') !~ '^[1-9][0-9]{0,18}$'
        OR jsonb_typeof(variant->'slots') IS DISTINCT FROM 'array'
        OR jsonb_array_length(variant->'slots') = 0 THEN RETURN NULL; END IF;
      card_count := 0;
      FOR slot IN SELECT value FROM jsonb_array_elements(variant->'slots') LOOP
        IF coalesce(slot->>'count','') !~ '^[1-9][0-9]{0,5}$'
          OR coalesce(slot->>'chapter','0') !~ '^[0-9]{1,9}$'
          OR NOT EXISTS (
            SELECT FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id
              AND s.sheet_key = slot->>'sheetKey' AND s.entries_qualified
          ) THEN RETURN NULL; END IF;
        card_count := card_count + (slot->>'count')::integer;
        IF card_count > 400 THEN RETURN NULL; END IF;
      END LOOP;
    END LOOP;
    RETURN 'collation';
  END IF;

  IF EXISTS (
    SELECT FROM jsonb_array_elements(grants) g
    LEFT JOIN app.sealed_product c ON c.sku_key = g->>'skuKey'
    WHERE c.id IS NULL OR coalesce(g->>'quantity','1') !~ '^[1-9][0-9]{0,5}$'
      OR app.sealed_opening_kind(c, ancestors) IS NULL
  ) THEN RETURN NULL; END IF;
  RETURN CASE WHEN sp.authored_contents_json IS NOT NULL THEN 'authored' ELSE 'set' END;
EXCEPTION WHEN invalid_text_representation OR invalid_parameter_value THEN
  RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION app.sealed_opening_kind(app.sealed_product, uuid[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Bind the private receipt to the SKU and the actual authoring inputs.
CREATE FUNCTION app.sealed_plan_hash(sp app.sealed_product) RETURNS text
LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT 'sha256:' || encode(sha256(convert_to(jsonb_build_array(
    sp.id, sp.sku_key, sp.product_line, sp.pack_count, sp.recipe_json,
    sp.authored_contents_json, sp.booster_config_json,
    (SELECT jsonb_agg(to_jsonb(s) - 'created_at' ORDER BY s.sheet_key)
     FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id)
  )::text, 'UTF8')), 'hex')
$$;
REVOKE ALL ON FUNCTION app.sealed_plan_hash(app.sealed_product)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Keep the established command, ledger, serial, and replay code in place.
-- Fail the migration if an expected function boundary has changed.
DO $migration$
DECLARE
  body text := pg_get_functiondef('app.open_pack(uuid,uuid,uuid)'::regprocedure);
  first_pos integer;
  last_pos integer;
BEGIN
  first_pos := strpos(body, '    SELECT * INTO sp FROM app.sealed_product WHERE id = def.sealed_product_id;');
  last_pos := strpos(body, '  SELECT a.available INTO available');
  IF first_pos = 0 OR last_pos <= first_pos THEN RAISE EXCEPTION 'unexpected open_pack source lookup'; END IF;
  body := overlay(body PLACING $lookup$    SELECT * INTO sp FROM app.sealed_product WHERE id = def.sealed_product_id FOR SHARE;
    IF NOT FOUND THEN
      RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'owned pack unavailable'));
    END IF;

    opening_kind := app.sealed_opening_kind(sp);
    IF opening_kind IS NULL THEN
      RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'opening recipe not qualified'));
    ELSIF opening_kind = 'legacy' THEN
      SELECT r.* INTO STRICT recipe
      FROM app.booster_product bp JOIN app.booster_recipe r ON r.product_id = bp.id
      WHERE bp.sealed_product_id = sp.id AND r.opening_plan IS NOT NULL
        AND r.opening_qualified_at IS NOT NULL AND r.qualified_at IS NOT NULL
      ORDER BY r.id LIMIT 1 FOR SHARE OF r;
    ELSE
      recipe.opening_plan_hash := app.sealed_plan_hash(sp);
      recipe.qualification_ref := 'sealed:' || opening_kind;
      is_set_of_n_container := opening_kind = 'set';
      is_one_level_container := opening_kind = 'container';
      IF opening_kind = 'collation' THEN collation_sp_id := sp.id; END IF;
    END IF;
  END IF;

$lookup$ FROM first_pos FOR last_pos - first_pos);

  -- Qualification above already rejects unauthored decks and incomplete packs.
  first_pos := strpos(body, '  -- Fail closed BEFORE creating a pending ledger operation');
  last_pos := strpos(body, '  INSERT INTO app.ledger_operation(');
  IF first_pos = 0 OR last_pos <= first_pos THEN RAISE EXCEPTION 'unexpected open_pack ledger boundary'; END IF;
  body := overlay(body PLACING '' FROM first_pos FOR last_pos - first_pos);
  first_pos := strpos(body, '  ELSIF def.kind = ''sealed_product'' AND is_tournament_pack');
  last_pos := strpos(body, '  ELSIF collation_sp_id IS NOT NULL THEN');
  IF first_pos = 0 OR last_pos <= first_pos THEN RAISE EXCEPTION 'unexpected open_pack draw boundary'; END IF;
  body := overlay(body PLACING '' FROM first_pos FOR last_pos - first_pos);
  -- A linked native collation is optional on a legacy pack. If it is
  -- incomplete, keep drawing the pack's own qualified legacy plan.
  body := replace(body,
    'AND EXISTS (SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp_c.id)',
    'AND app.sealed_opening_kind(sp_c) = ''collation''');
  body := replace(body, '  is_known_product boolean := false;', '  opening_kind text;');
  body := replace(body, '  is_tournament_pack boolean := false;', '');
  body := replace(body, '  target_card_count integer := 15;', '');
  body := replace(body, '  container_pack_count integer := 1;', '');
  body := replace(body,
    'INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, operation_id, result_ref)',
    'INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, sealed_product_id, operation_id, result_ref)');
  body := replace(body, 'VALUES(opened, p_inventory, recipe.id, operation, result::text);',
    'VALUES(opened, p_inventory, recipe.id, CASE WHEN recipe.id IS NULL THEN sp.id END, operation, result::text);');
  IF strpos(body, 'opening_kind text;') = 0 OR strpos(body, 'recipe_id, sealed_product_id, operation_id') = 0
    OR strpos(body, 'CASE WHEN recipe.id IS NULL THEN sp.id END') = 0 THEN
    RAISE EXCEPTION 'unexpected open_pack receipt';
  END IF;
  EXECUTE body;
END;
$migration$;

DO $migration$
DECLARE
  body text := pg_get_functiondef('app.validate_pack_open(uuid)'::regprocedure);
  lookup text := 'SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = opened.recipe_id;';
BEGIN
  IF strpos(body, lookup) = 0 THEN RAISE EXCEPTION 'unexpected pack validation lookup'; END IF;
  EXECUTE replace(body, lookup, $validation$IF opened.recipe_id IS NOT NULL THEN
    SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = opened.recipe_id;
  ELSE
    DECLARE
      sp app.sealed_product;
      opening_kind text;
      expected_version text;
    BEGIN
      SELECT s.* INTO STRICT sp
      FROM app.inventory_asset i JOIN app.asset_definition d ON d.id = i.asset_definition_id
      JOIN app.sealed_product s ON s.id = d.sealed_product_id
      WHERE i.id = opened.inventory_asset_id AND d.kind = 'sealed_product'
        AND s.id = opened.sealed_product_id;
      opening_kind := app.sealed_opening_kind(sp);
      expected_version := CASE opening_kind
        WHEN 'authored' THEN 'authored-sealed-v1'
        WHEN 'container' THEN 'container-unpack-v2'
        WHEN 'set' THEN 'container-unpack-v2'
        WHEN 'collation' THEN 'pack-result-sealed-collation-v2'
      END;
      IF expected_version IS NULL OR opened.result_ref::jsonb->>'version' IS DISTINCT FROM expected_version
        OR opened.result_ref::jsonb->>'sealedProductId' IS DISTINCT FROM sp.id::text THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result does not match sealed source';
      END IF;
      recipe.opening_plan_hash := app.sealed_plan_hash(sp);
      recipe.qualification_ref := 'sealed:' || opening_kind;
    END;
  END IF;$validation$);

  -- The wire contract uses recipeId for the source UUID, as do Supply ballots.
  body := pg_get_functiondef('app.read_pack_open(uuid,uuid)'::regprocedure);
  IF strpos(body, '''recipeId'', opened.recipe_id') = 0 THEN RAISE EXCEPTION 'unexpected pack projection'; END IF;
  EXECUTE replace(body, '''recipeId'', opened.recipe_id', '''recipeId'', coalesce(opened.recipe_id, opened.sealed_product_id)');
END;
$migration$;

-- Pool membership is dynamic. Recheck at each boundary including purchases
-- from previously published pools, after command replay and before any debit.
DO $migration$
DECLARE
  fn regprocedure;
  body text;
  needle text;
  replacement text;
BEGIN
  FOR fn, needle, replacement IN
    SELECT * FROM (VALUES
      ('app.open_supply_ballot(uuid,jsonb)'::regprocedure, 'AND sp.active', 'AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL'),
      ('app.sweep_quarterly_seasons_and_supply()'::regprocedure, 'AND sp.active', 'AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL'),
      ('app.tally_quarterly_supply(uuid)'::regprocedure, 'AND sp.active', 'AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL'),
      ('app.activate_quarterly_supply_drop(uuid)'::regprocedure, 'AND sp.active', 'AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL'),
      ('app.read_set_supply_shop(text)'::regprocedure, 'AND sp.active', 'AND sp.active AND app.sealed_opening_kind(sp) IS NOT NULL'),
      ('app.publish_set_supply_pool(text,bigint,bigint,integer,bigint,text,text)'::regprocedure,
       'WHERE upper(set_code) = norm_set AND active;', 'WHERE upper(set_code) = norm_set AND active AND app.sealed_opening_kind(sealed_product) IS NOT NULL;'),
      ('app.read_sealed_product_quote(uuid,uuid,integer)'::regprocedure,
       'WHERE id = p_sealed_product_id AND active;', 'WHERE id = p_sealed_product_id AND active AND app.sealed_opening_kind(sealed_product) IS NOT NULL;'),
      ('app.buy_sealed_product(uuid,uuid,uuid,integer,text,uuid)'::regprocedure,
       'WHERE id = p_sealed_product_id AND active;', 'WHERE id = p_sealed_product_id AND active AND app.sealed_opening_kind(sealed_product) IS NOT NULL FOR SHARE;'),
      ('app.reserve_set_supply_units(uuid,uuid,uuid,uuid,text,integer,uuid,timestamptz)'::regprocedure,
       'WHERE id = p_sealed_product_id AND active;', 'WHERE id = p_sealed_product_id AND active AND app.sealed_opening_kind(sealed_product) IS NOT NULL FOR SHARE;')
    ) changes
  LOOP
    body := pg_get_functiondef(fn);
    IF array_length(string_to_array(body, needle), 1) IS DISTINCT FROM 2 THEN
      RAISE EXCEPTION 'unexpected Supply product lookup in %', fn;
    END IF;
    EXECUTE replace(body, needle, replacement);
  END LOOP;
END;
$migration$;

-- A partial import with a non-null config used to stay out of the sync queue
-- forever. Retry it, and leave authored products out of the limited batch.
DO $migration$
DECLARE
  body text := pg_get_functiondef('app.list_uncollated_sealed_products(integer)'::regprocedure);
  needle text := 'AND sp.booster_config_json IS NULL';
BEGIN
  IF array_length(string_to_array(body, needle), 1) IS DISTINCT FROM 3 THEN
    RAISE EXCEPTION 'unexpected uncollated set or product lookup';
  END IF;
  EXECUTE replace(body, needle,
    'AND sp.authored_contents_json IS NULL AND (sp.booster_config_json IS NULL OR app.sealed_opening_kind(sp) IS NULL)');
END;
$migration$;
