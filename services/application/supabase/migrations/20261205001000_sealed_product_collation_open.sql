-- Authentic per-set, per-product sealed booster collation & pack-ordered revealTree opening.
-- Stores MTGJSON booster configuration variants (ordered slot arrays) on app.sealed_product,
-- links app.booster_product -> app.sealed_product, and upgrades app.open_pack / app.validate_pack_open
-- to emit and cryptographically verify deterministic pack-ordered revealTree payloads (v2).

ALTER TABLE app.sealed_product
  ADD COLUMN IF NOT EXISTS booster_config_json jsonb;

ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_booster_config_json_check;

ALTER TABLE app.sealed_product
  ADD CONSTRAINT sealed_product_booster_config_json_check
    CHECK (
      booster_config_json IS NULL
      OR (
        jsonb_typeof(booster_config_json) = 'object'
        AND jsonb_typeof(booster_config_json->'variants') = 'array'
        AND jsonb_array_length(booster_config_json->'variants') > 0
      )
    );

GRANT SELECT (booster_config_json) ON app.sealed_product TO authenticated;

ALTER TABLE app.booster_product
  ADD COLUMN IF NOT EXISTS sealed_product_id uuid
    REFERENCES app.sealed_product(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS booster_product_sealed_product_id_idx
  ON app.booster_product (sealed_product_id)
  WHERE sealed_product_id IS NOT NULL;

-- Deterministic per-set, per-product booster draw using MTGJSON weighted variants,
-- weighted sheets (app.sealed_product_sheet), and exact ordered slots -> revealTree.
CREATE OR REPLACE FUNCTION app.draw_sealed_product_v1(
  p_sealed_product_id uuid,
  p_seed bytea
) RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  sp app.sealed_product;
  config jsonb;
  total_variant_weight numeric := 0;
  variant jsonb;
  chosen_variant jsonb;
  variant_roll numeric;
  running_weight numeric;
  counter bigint := 0;
  draw_res record;
  slot jsonb;
  slot_sheet_key text;
  slot_count integer;
  slot_chapter integer;
  sheet app.sealed_product_sheet;
  entry jsonb;
  entry_weight numeric;
  entry_printing text;
  sheet_entries jsonb;
  picked_in_sheet text[];
  available_weight numeric;
  card_roll numeric;
  picked_printing text;
  reveal_cards jsonb := '[]'::jsonb;
  counts jsonb := '{}'::jsonb;
  contents jsonb := '[]'::jsonb;
  k text;
  i integer;
BEGIN
  IF p_sealed_product_id IS NULL OR p_seed IS NULL OR octet_length(p_seed) <> 32 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid sealed product draw input';
  END IF;

  SELECT * INTO STRICT sp
  FROM app.sealed_product
  WHERE id = p_sealed_product_id AND active;

  config := sp.booster_config_json;
  IF config IS NULL OR jsonb_typeof(config->'variants') <> 'array' OR jsonb_array_length(config->'variants') = 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'sealed product has no booster collation config';
  END IF;

  -- Sum variant weights and pick one booster variant deterministically.
  FOR variant IN SELECT value FROM jsonb_array_elements(config->'variants') LOOP
    total_variant_weight := total_variant_weight + COALESCE((variant->>'weight')::numeric, 1);
  END LOOP;
  IF total_variant_weight <= 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'sealed product booster variant weights are invalid';
  END IF;

  SELECT s.sample, s.next_counter INTO draw_res
  FROM app.pack_sample_v1(p_seed, counter, total_variant_weight) s;
  variant_roll := draw_res.sample;
  counter := draw_res.next_counter;

  running_weight := 0;
  chosen_variant := NULL;
  FOR variant IN SELECT value FROM jsonb_array_elements(config->'variants') LOOP
    running_weight := running_weight + COALESCE((variant->>'weight')::numeric, 1);
    IF variant_roll < running_weight THEN
      chosen_variant := variant;
      EXIT;
    END IF;
  END LOOP;
  IF chosen_variant IS NULL THEN
    chosen_variant := (config->'variants')->0;
  END IF;

  -- Draw each slot in exact per-set, per-product pack order.
  FOR slot IN SELECT value FROM jsonb_array_elements(chosen_variant->'slots') LOOP
    slot_sheet_key := slot->>'sheetKey';
    slot_count := GREATEST(0, COALESCE((slot->>'count')::integer, 0));
    IF slot_count = 0 THEN
      CONTINUE;
    END IF;

    SELECT * INTO STRICT sheet
    FROM app.sealed_product_sheet
    WHERE sealed_product_id = sp.id AND sheet_key = slot_sheet_key;

    slot_chapter := COALESCE((slot->>'chapter')::integer, sheet.reveal_chapter, 0);
    sheet_entries := sheet.entries_json;
    picked_in_sheet := ARRAY[]::text[];

    FOR i IN 1..slot_count LOOP
      -- Compute remaining eligible weight (excluding prior picks in this sheet when allow_duplicates = false).
      available_weight := 0;
      FOR entry IN SELECT value FROM jsonb_array_elements(sheet_entries) LOOP
        entry_printing := entry->>'printingId';
        IF sheet.allow_duplicates OR NOT (entry_printing = ANY(picked_in_sheet)) THEN
          available_weight := available_weight + COALESCE((entry->>'weight')::numeric, 1);
        END IF;
      END LOOP;

      -- If pool is exhausted (smaller than slot_count), allow fallback draw from full sheet.
      IF available_weight <= 0 THEN
        picked_in_sheet := ARRAY[]::text[];
        available_weight := sheet.total_weight;
      END IF;

      SELECT s.sample, s.next_counter INTO draw_res
      FROM app.pack_sample_v1(p_seed, counter, available_weight) s;
      card_roll := draw_res.sample;
      counter := draw_res.next_counter;

      running_weight := 0;
      picked_printing := NULL;
      FOR entry IN SELECT value FROM jsonb_array_elements(sheet_entries) LOOP
        entry_printing := entry->>'printingId';
        IF NOT sheet.allow_duplicates AND (entry_printing = ANY(picked_in_sheet)) THEN
          CONTINUE;
        END IF;
        entry_weight := COALESCE((entry->>'weight')::numeric, 1);
        running_weight := running_weight + entry_weight;
        IF card_roll < running_weight THEN
          picked_printing := entry_printing;
          EXIT;
        END IF;
      END LOOP;

      IF picked_printing IS NULL THEN
        picked_printing := (sheet_entries->0)->>'printingId';
      END IF;

      picked_in_sheet := array_append(picked_in_sheet, picked_printing);
      reveal_cards := reveal_cards || jsonb_build_array(
        jsonb_build_object(
          'printingId', picked_printing,
          'finishKind', sheet.finish_kind,
          'chapter', LEAST(32, GREATEST(0, slot_chapter))
        )
      );
      counts := jsonb_set(
        counts,
        ARRAY[picked_printing],
        to_jsonb(COALESCE((counts->>picked_printing)::integer, 0) + 1),
        true
      );
    END LOOP;
  END LOOP;

  -- Build deterministic printing-ID-ordered contents array for ledger postings.
  FOR k IN SELECT key FROM jsonb_each(counts) ORDER BY key LOOP
    contents := contents || jsonb_build_array(
      jsonb_build_object('printingId', k, 'quantity', (counts->>k))
    );
  END LOOP;

  IF jsonb_array_length(contents) = 0 OR jsonb_array_length(reveal_cards) = 0 THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'sealed product draw produced empty contents';
  END IF;

  RETURN jsonb_build_object(
    'contents', contents,
    'revealTree', jsonb_build_object(
      'packs', jsonb_build_array(
        jsonb_build_object(
          'packCode', sp.sku_key,
          'setCode', upper(sp.set_code),
          'cards', reveal_cards
        )
      )
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.draw_sealed_product_v1(uuid, bytea)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Upgrade app.open_pack to use per-set sealed_product collation + revealTree when available,
-- while preserving 100% compatibility with legacy v1 booster_recipe openings.
CREATE OR REPLACE FUNCTION app.open_pack(p_actor uuid, p_inventory uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  command app.command_receipt;
  recipe app.booster_recipe;
  pack app.inventory_asset;
  owner uuid;
  seed bytea;
  contents jsonb;
  reveal_tree jsonb := NULL;
  collation_sp_id uuid := NULL;
  drawn jsonb;
  line jsonb;
  card uuid;
  ids uuid[];
  inventory uuid;
  available numeric;
  operation uuid := gen_random_uuid();
  opened uuid := gen_random_uuid();
  result jsonb;
  is_container_sku boolean := false;
BEGIN
  IF p_inventory IS NULL OR p_inventory = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack inventory identity required';
  END IF;

  -- Route container SKUs (Booster Boxes, Bundles / Fat Packs, Prerelease Packs) to container unpacking.
  SELECT EXISTS(
    SELECT 1
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    JOIN app.booster_recipe r ON r.id = d.recipe_id
    JOIN app.booster_product bp ON bp.id = r.product_id
    JOIN app.sealed_product sp ON sp.active AND sp.is_container
      AND (sp.sku_key = bp.external_product_ref OR (sp.set_id = bp.set_id AND lower(sp.title) = lower(bp.name)))
    WHERE i.id = p_inventory AND d.kind = 'pack'
  ) INTO is_container_sku;

  IF is_container_sku THEN
    RETURN app.unpack_sealed_container(p_actor, p_inventory, p_request);
  END IF;

  command := app.begin_account_command(
    p_actor,
    p_request,
    'pack_open',
    p_inventory::text,
    jsonb_build_object('inventoryAssetId', p_inventory)
  );
  IF command.state <> 'pending' THEN RETURN command.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT i.* INTO pack
  FROM app.inventory_asset i
  JOIN app.asset_owner a ON a.id = i.owner_id
  JOIN app.asset_definition d ON d.id = i.asset_definition_id
  WHERE i.id = p_inventory
    AND a.account_id = p_actor
    AND a.state = 'active'
    AND d.kind = 'pack';
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'owned pack unavailable'));
  END IF;
  owner := pack.owner_id;
  PERFORM app.lock_valuation_catalogue(false);

  SELECT r.* INTO STRICT recipe
  FROM app.booster_recipe r
  JOIN app.asset_definition d ON d.recipe_id = r.id
  WHERE d.id = pack.asset_definition_id
  FOR SHARE OF r;

  IF recipe.opening_plan IS NULL THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'opening recipe not qualified'));
  END IF;

  SELECT a.available INTO available
  FROM app.asset_availability a
  WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  -- Resolve per-set, per-product MTGJSON sealed_product collation if populated.
  SELECT sp.id INTO collation_sp_id
  FROM app.booster_product bp
  JOIN app.sealed_product sp ON sp.id = bp.sealed_product_id
  WHERE bp.id = recipe.product_id
    AND sp.active
    AND NOT sp.is_container
    AND sp.booster_config_json IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id
    )
  LIMIT 1;

  seed := app.new_pack_seed_v1();
  IF collation_sp_id IS NOT NULL THEN
    drawn := app.draw_sealed_product_v1(collation_sp_id, seed);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
  ELSE
    contents := app.draw_booster_recipe_v1(recipe.id, seed);
  END IF;

  ids := ARRAY[p_inventory];
  FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
    INSERT INTO app.asset_definition(kind, printing_id)
    VALUES('card', (line->>'printingId')::uuid)
    ON CONFLICT(printing_id) DO NOTHING;
    SELECT id INTO STRICT card
    FROM app.asset_definition
    WHERE kind = 'card' AND printing_id = (line->>'printingId')::uuid;
    inventory := app.ensure_inventory(owner, card);
    ids := array_append(ids, inventory);
  END LOOP;

  PERFORM id FROM app.inventory_asset WHERE id = ANY(ids) ORDER BY id FOR NO KEY UPDATE;

  SELECT a.available INTO available
  FROM app.asset_availability a
  WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES(operation, 'pack_open', command.id::text, 'pack_open', p_actor, clock_timestamp(), 'pending');
  UPDATE app.command_receipt SET operation_id = operation WHERE id = command.id;

  IF collation_sp_id IS NOT NULL THEN
    result := jsonb_build_object(
      'version', 'pack-result-sealed-collation-v2',
      'seed', encode(seed, 'hex'),
      'sealedProductId', collation_sp_id,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'revealTree', reveal_tree
    );
  ELSE
    result := jsonb_build_object(
      'version', 'pack-result-sha256-counter512-v1',
      'seed', encode(seed, 'hex'),
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents
    );
  END IF;

  INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, operation_id, result_ref)
  VALUES(opened, p_inventory, recipe.id, operation, result::text);

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES(operation, p_inventory, 'debit', 1, 'pack_open', opened::text);

  FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
    SELECT i.id INTO STRICT inventory
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE i.owner_id = owner AND d.printing_id = (line->>'printingId')::uuid AND d.kind = 'card';
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES(operation, inventory, 'credit', (line->>'quantity')::numeric, 'pack_open', opened::text);
  END LOOP;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  RETURN app.finish_account_command(command.id, true, jsonb_build_object('resourceId', opened));
END $function$;

-- Upgrade app.validate_pack_open to verify both v1 (booster_recipe) and v2 (sealed_product collation + revealTree).
CREATE OR REPLACE FUNCTION app.validate_pack_open(p_operation uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  opened app.pack_open_receipt;
  recipe app.booster_recipe;
  result jsonb;
  expected jsonb;
  expected_draw jsonb;
  owner uuid;
  actor uuid;
  wanted jsonb;
  actual jsonb;
BEGIN
  SELECT * INTO STRICT opened FROM app.pack_open_receipt WHERE operation_id = p_operation;
  SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = opened.recipe_id;
  SELECT i.owner_id, a.account_id INTO STRICT owner, actor
  FROM app.inventory_asset i
  JOIN app.asset_owner a ON a.id = i.owner_id
  WHERE i.id = opened.inventory_asset_id;

  result := opened.result_ref::jsonb;
  IF jsonb_typeof(result) IS DISTINCT FROM 'object'
    OR jsonb_typeof(result->'seed') IS DISTINCT FROM 'string'
    OR NOT coalesce(result->>'seed' ~ '^[0-9a-f]{64}$', false)
    OR result->>'planHash' IS DISTINCT FROM recipe.opening_plan_hash
    OR result->>'recipeQualification' IS DISTINCT FROM recipe.qualification_ref THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
  END IF;

  IF result->>'version' = 'pack-result-sealed-collation-v2' THEN
    IF result - ARRAY['version','seed','sealedProductId','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_product_v1(
      (result->>'sealedProductId')::uuid,
      decode(result->>'seed', 'hex')
    );
    expected := expected_draw->'contents';
    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM (expected_draw->'revealTree') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic sealed collation draw';
    END IF;
  ELSIF result->>'version' = 'pack-result-sha256-counter512-v1' THEN
    IF result - ARRAY['version','seed','planHash','recipeQualification','contents'] <> '{}'::jsonb THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected := app.draw_booster_recipe_v1(opened.recipe_id, decode(result->>'seed', 'hex'));
    IF result->'contents' IS DISTINCT FROM expected THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result requires its exact accepted operation';
    END IF;
  ELSE
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
  END IF;

  IF NOT EXISTS(
    SELECT 1 FROM app.ledger_operation o
    JOIN app.command_receipt c ON c.id::text = o.source_ref
    WHERE o.id = p_operation
      AND o.kind = 'pack_open'
      AND o.source_scope = 'pack_open'
      AND o.state = 'committed'
      AND o.actor_account_id = actor
      AND c.account_id = actor
      AND c.scope = 'pack_open'
      AND c.state = 'accepted'
      AND c.operation_id = o.id
      AND c.target_ref = opened.inventory_asset_id::text
      AND c.response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', opened.id))
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result requires its exact accepted operation';
  END IF;

  SELECT jsonb_object_agg(value->>'printingId', value->>'quantity') INTO wanted
  FROM jsonb_array_elements(expected);

  SELECT coalesce(jsonb_object_agg(p.printing_id::text, p.quantity::text), '{}') INTO actual
  FROM (
    SELECT d.printing_id, sum(l.quantity) AS quantity
    FROM app.ledger_posting l
    JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE l.operation_id = p_operation AND l.direction = 'credit' AND d.kind = 'card'
    GROUP BY d.printing_id
  ) p;

  IF wanted IS DISTINCT FROM actual
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation) <> jsonb_array_length(expected) + 1
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation AND direction = 'debit' AND inventory_asset_id = opened.inventory_asset_id AND quantity = 1) <> 1
    OR EXISTS(
      SELECT 1 FROM app.ledger_posting p
      JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
      JOIN app.asset_definition d ON d.id = i.asset_definition_id
      WHERE p.operation_id = p_operation AND (
        i.owner_id <> owner
        OR p.source_kind <> 'pack_open'
        OR p.source_ref <> opened.id::text
        OR NOT (
          (p.direction = 'debit' AND i.id = opened.inventory_asset_id AND p.quantity = 1)
          OR (p.direction = 'credit' AND d.kind = 'card')
        )
      )
    ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack postings differ from one consumed pack and committed contents';
  END IF;
END $function$;
