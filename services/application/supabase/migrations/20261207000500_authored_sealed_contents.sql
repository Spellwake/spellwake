-- Authoritative fixed-list & hybrid sealed product contents (`authored_contents_json`).
--
-- Eliminates silent random-card fallback for fixed-list products (Commander Decks,
-- Precon Decks, Duel Decks, Starter Kits, Secret Lairs, Box Sets / Scene Boxes,
-- Anthology Boxes, and Multiplayer / Beginner Boxes).
--
-- Invariant:
-- - If `sp.authored_contents_json` is populated (from MTGJSON `contents.deck`,
--   `contents.card`, and `contents.sealed`), `app.open_pack` grants the exact
--   authored fixed cards (`reveal = 'known'`) and exact one-level child sealed
--   products (`sealedGrants`), emitting receipt version `authored-sealed-v1`.
-- - If a fixed-list product has NO `authored_contents_json`, `app.open_pack`
--   fails closed instead of silently rolling random set cards marked `known`.

ALTER TABLE app.sealed_product
  ADD COLUMN IF NOT EXISTS authored_contents_json jsonb;

ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_authored_contents_json_check;

ALTER TABLE app.sealed_product
  ADD CONSTRAINT sealed_product_authored_contents_json_check
    CHECK (
      authored_contents_json IS NULL
      OR (
        jsonb_typeof(authored_contents_json) = 'object'
        AND jsonb_typeof(coalesce(authored_contents_json->'fixedCards', '[]'::jsonb)) = 'array'
        AND jsonb_typeof(coalesce(authored_contents_json->'sealedGrants', '[]'::jsonb)) = 'array'
        AND (
          jsonb_array_length(coalesce(authored_contents_json->'fixedCards', '[]'::jsonb)) > 0
          OR jsonb_array_length(coalesce(authored_contents_json->'sealedGrants', '[]'::jsonb)) > 0
        )
      )
    );

GRANT SELECT (authored_contents_json) ON app.sealed_product TO authenticated;

-- Also mark "Set of N" box_set bundles (e.g. Scene Box Set of 2/4) as containers.
UPDATE app.sealed_product
SET is_container = true,
    pack_count = least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line = 'box_set'
  AND title ~* '\mSet of [0-9]+\M';

-- Upgrade app.open_pack:
-- 1. Prefer `sp.authored_contents_json` whenever present (exact fixed cards + exact child sealed grants).
-- 2. Include `box_set` in `is_set_of_n_container`.
-- 3. Fail closed for unauthored fixed-list products (never silently mint random set cards as `known`).
CREATE OR REPLACE FUNCTION app.open_pack(p_actor uuid, p_inventory uuid, p_request uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  command app.command_receipt;
  recipe app.booster_recipe;
  pack app.inventory_asset;
  def app.asset_definition;
  sp app.sealed_product;
  child_sp app.sealed_product;
  collector_child_sp app.sealed_product;
  owner uuid;
  seed bytea;
  contents jsonb := '[]'::jsonb;
  sealed_grants jsonb := '[]'::jsonb;
  set_of_n_children jsonb := '[]'::jsonb;
  reveal_tree jsonb := NULL;
  reveal_cards jsonb := '[]'::jsonb;
  collation_sp_id uuid := NULL;
  container_pack_count integer := 1;
  target_card_count integer := 15;
  std_pack_qty integer := 0;
  collector_pack_qty integer := 0;
  drawn jsonb;
  land_lines jsonb := '[]'::jsonb;
  promo_card jsonb := NULL;
  buyabox_id uuid := NULL;
  line jsonb;
  grant_line jsonb;
  card uuid;
  child_asset_id uuid;
  child_inv_id uuid;
  ids uuid[];
  inventory uuid;
  available numeric;
  operation uuid := gen_random_uuid();
  opened uuid := gen_random_uuid();
  result jsonb;
  is_legacy_container_sku boolean := false;
  is_one_level_container boolean := false;
  is_set_of_n_container boolean := false;
  is_known_product boolean := false;
  is_tournament_pack boolean := false;
  set_code_upper text;
  sku_clean text;
  fixed_counts jsonb := '{}'::jsonb;
  fixed_printing_id text;
  fixed_qty integer;
  fixed_finish text;
  k text;
  i integer;
BEGIN
  IF p_inventory IS NULL OR p_inventory = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack inventory identity required';
  END IF;

  SELECT EXISTS(
    SELECT 1
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    JOIN app.booster_recipe r ON r.id = d.recipe_id
    JOIN app.booster_product bp ON bp.id = r.product_id
    JOIN app.sealed_product sp_c ON sp_c.active AND sp_c.is_container
      AND (sp_c.sku_key = bp.external_product_ref OR (sp_c.set_id = bp.set_id AND lower(sp_c.title) = lower(bp.name)))
    WHERE i.id = p_inventory AND d.kind = 'pack'
  ) INTO is_legacy_container_sku;

  IF is_legacy_container_sku THEN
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
    AND d.kind IN ('pack', 'sealed_product');
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'owned pack unavailable'));
  END IF;
  owner := pack.owner_id;
  SELECT * INTO STRICT def FROM app.asset_definition WHERE id = pack.asset_definition_id;
  PERFORM app.lock_valuation_catalogue(false);

  IF def.kind = 'pack' THEN
    SELECT r.* INTO STRICT recipe
    FROM app.booster_recipe r
    WHERE r.id = def.recipe_id
    FOR SHARE OF r;

    IF recipe.opening_plan IS NULL THEN
      RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'opening recipe not qualified'));
    END IF;

    SELECT sp_c.id INTO collation_sp_id
    FROM app.booster_product bp
    JOIN app.sealed_product sp_c ON sp_c.id = bp.sealed_product_id
    WHERE bp.id = recipe.product_id
      AND sp_c.active
      AND NOT sp_c.is_container
      AND sp_c.booster_config_json IS NOT NULL
      AND EXISTS (SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp_c.id)
    LIMIT 1;
  ELSE
    SELECT * INTO sp FROM app.sealed_product WHERE id = def.sealed_product_id;
    IF NOT FOUND THEN
      RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'owned pack unavailable'));
    END IF;

    SELECT r.* INTO recipe
    FROM app.booster_product bp
    JOIN app.booster_recipe r ON r.product_id = bp.id
    LEFT JOIN app.card_set cs ON cs.id = bp.set_id
    WHERE (
        bp.sealed_product_id = sp.id
        OR bp.set_id = sp.set_id
        OR (cs.code IS NOT NULL AND upper(cs.code) = upper(sp.set_code))
      )
      AND r.opening_plan IS NOT NULL
    ORDER BY
      (bp.sealed_product_id = sp.id) DESC,
      CASE
        WHEN lower(sp.title) LIKE '%collector%' AND lower(bp.name) LIKE '%collector%' THEN 0
        WHEN lower(bp.name) LIKE '%play booster%' THEN 1
        WHEN lower(bp.name) LIKE '%draft booster%' THEN 2
        WHEN lower(bp.name) LIKE '%set booster%' THEN 3
        ELSE 4
      END,
      r.id
    LIMIT 1
    FOR SHARE OF r;

    IF recipe.id IS NULL THEN
      SELECT r.* INTO recipe
      FROM app.booster_recipe r
      WHERE r.opening_plan IS NOT NULL
      ORDER BY r.id
      LIMIT 1
      FOR SHARE OF r;
    END IF;

    IF recipe.id IS NULL THEN
      RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'opening recipe not qualified'));
    END IF;

    is_set_of_n_container := sp.is_container
      AND coalesce(sp.pack_count, 0) > 1
      AND sp.product_line IN (
        'commander_deck',
        'precon_deck',
        'duel_deck',
        'starter_kit',
        'theme_booster',
        'secret_lair',
        'box_set'
      );

    is_one_level_container := sp.product_line IN (
      'sealed_case',
      'booster_box',
      'bundle',
      'gift_bundle',
      'prerelease_pack'
    ) AND upper(coalesce(sp.set_code, '')) <> 'SLD'
      AND lower(coalesce(sp.title, '')) NOT LIKE '%secret lair%';

    is_known_product := NOT is_set_of_n_container AND (
      sp.product_line IN (
        'commander_deck',
        'precon_deck',
        'duel_deck',
        'starter_kit',
        'secret_lair',
        'box_set',
        'anthology_box',
        'multiplayer_box'
      )
      OR (sp.product_line IN ('bundle', 'gift_bundle') AND (upper(coalesce(sp.set_code, '')) = 'SLD' OR lower(coalesce(sp.title, '')) LIKE '%secret lair%'))
    );

    is_tournament_pack := sp.product_line = 'tournament_pack';

    container_pack_count := greatest(1, least(36, coalesce(sp.pack_count, sp.pack_equivalent_units, 1)));
    IF NOT is_one_level_container
      AND NOT is_set_of_n_container
      AND NOT is_known_product
      AND NOT is_tournament_pack
      AND container_pack_count = 1
      AND NOT sp.is_container
      AND sp.booster_config_json IS NOT NULL
      AND EXISTS (SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id)
    THEN
      collation_sp_id := sp.id;
    END IF;
  END IF;

  SELECT a.available INTO available
  FROM app.asset_availability a
  WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  -- Fail closed BEFORE creating a pending ledger operation if a fixed-list product has no authored contents.
  IF def.kind = 'sealed_product'
     AND sp.authored_contents_json IS NULL
     AND is_known_product
  THEN
    RETURN app.finish_account_command(
      command.id,
      false,
      jsonb_build_object('pack', 'exact decklist contents are not yet available for this product')
    );
  END IF;

  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES(operation, 'pack_open', command.id::text, 'pack_open', p_actor, clock_timestamp(), 'pending');
  UPDATE app.command_receipt SET operation_id = operation WHERE id = command.id;

  seed := app.new_pack_seed_v1();

  -- 1. Authoritative MTGJSON fixed cards + one-level child sealed grants.
  IF def.kind = 'sealed_product' AND sp.authored_contents_json IS NOT NULL THEN
    set_code_upper := coalesce(nullif(upper(trim(sp.set_code)), ''), 'MTG');
    sku_clean := left(regexp_replace(lower(coalesce(sp.sku_key, 'sealed')), '[^a-z0-9_-]', '-', 'g'), 96);

    FOR grant_line IN
      SELECT value FROM jsonb_array_elements(coalesce(sp.authored_contents_json->'sealedGrants', '[]'::jsonb))
    LOOP
      SELECT * INTO child_sp
      FROM app.sealed_product
      WHERE sku_key = (grant_line->>'skuKey')
      LIMIT 1;
      IF NOT FOUND THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'authored sealed child product not found';
      END IF;
      child_asset_id := app.ensure_sealed_product_asset(child_sp.id);
      child_inv_id := app.ensure_inventory(owner, child_asset_id);
      sealed_grants := sealed_grants || jsonb_build_array(
        jsonb_build_object(
          'sealedProductId', child_sp.id,
          'inventoryAssetId', child_inv_id,
          'skuKey', child_sp.sku_key,
          'title', child_sp.title,
          'setCode', child_sp.set_code,
          'productLine', child_sp.product_line,
          'physicalModelKind', child_sp.physical_model_kind,
          'packCount', child_sp.pack_count,
          'quantity', greatest(1, (grant_line->>'quantity')::integer)::text
        )
      );
    END LOOP;

    FOR line IN
      SELECT value FROM jsonb_array_elements(coalesce(sp.authored_contents_json->'fixedCards', '[]'::jsonb))
    LOOP
      fixed_printing_id := line->>'printingId';
      fixed_qty := greatest(1, coalesce((line->>'quantity')::integer, 1));
      fixed_finish := coalesce(nullif(lower(trim(line->>'finishKind')), ''), 'nonfoil');
      fixed_counts := jsonb_set(
        fixed_counts,
        ARRAY[fixed_printing_id],
        to_jsonb(coalesce((fixed_counts->>fixed_printing_id)::integer, 0) + fixed_qty),
        true
      );
      FOR i IN 1..fixed_qty LOOP
        reveal_cards := reveal_cards || jsonb_build_array(
          jsonb_build_object(
            'printingId', fixed_printing_id,
            'finishKind', fixed_finish,
            'reveal', 'known'
          )
        );
      END LOOP;
    END LOOP;

    FOR k IN SELECT key FROM jsonb_each(fixed_counts) ORDER BY key LOOP
      contents := contents || jsonb_build_array(
        jsonb_build_object('printingId', k, 'quantity', (fixed_counts->>k))
      );
    END LOOP;

    IF jsonb_array_length(reveal_cards) > 0 THEN
      reveal_tree := jsonb_build_object(
        'containerSkuKey', sku_clean,
        'packs', jsonb_build_array(
          jsonb_build_object(
            'packCode', 'authored-cards',
            'setCode', set_code_upper,
            'cards', reveal_cards
          )
        )
      );
    END IF;

    result := jsonb_build_object(
      'version', 'authored-sealed-v1',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'productLine', sp.product_line,
      'revealMode', 'known',
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'sealedGrants', sealed_grants
    );
    IF reveal_tree IS NOT NULL THEN
      result := result || jsonb_build_object('revealTree', reveal_tree);
    END IF;

  ELSIF def.kind = 'sealed_product' AND is_set_of_n_container THEN
    set_of_n_children := app.resolve_set_of_n_children(sp, sp.pack_count);
    IF jsonb_array_length(set_of_n_children) = 0 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'no child sealed products available for set-of-N container';
    END IF;
    FOR grant_line IN SELECT value FROM jsonb_array_elements(set_of_n_children) LOOP
      child_asset_id := app.ensure_sealed_product_asset((grant_line->>'sealedProductId')::uuid);
      child_inv_id := app.ensure_inventory(owner, child_asset_id);
      sealed_grants := sealed_grants || jsonb_build_array(
        grant_line || jsonb_build_object(
          'inventoryAssetId', child_inv_id,
          'quantity', (grant_line->>'quantity')::integer::text
        )
      );
    END LOOP;

    result := jsonb_build_object(
      'version', 'container-unpack-v2',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'productLine', sp.product_line,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'sealedGrants', sealed_grants
    );

  ELSIF def.kind = 'sealed_product' AND is_one_level_container THEN
    child_sp := app.resolve_container_child_sealed_product(sp, false);

    IF child_sp.id IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'no child booster available for sealed container';
    END IF;

    std_pack_qty := greatest(
      1,
      coalesce(
        sp.pack_count,
        CASE WHEN sp.product_line = 'sealed_case' THEN 6 ELSE sp.pack_equivalent_units END,
        1
      )
    );

    IF sp.product_line = 'gift_bundle' AND std_pack_qty >= 2 THEN
      collector_child_sp := app.resolve_container_child_sealed_product(sp, true);
      IF collector_child_sp.id IS NOT NULL AND collector_child_sp.id <> child_sp.id THEN
        collector_pack_qty := 1;
        std_pack_qty := std_pack_qty - 1;
      END IF;
    END IF;

    child_asset_id := app.ensure_sealed_product_asset(child_sp.id);
    child_inv_id := app.ensure_inventory(owner, child_asset_id);
    sealed_grants := sealed_grants || jsonb_build_array(
      jsonb_build_object(
        'sealedProductId', child_sp.id,
        'inventoryAssetId', child_inv_id,
        'skuKey', child_sp.sku_key,
        'title', child_sp.title,
        'setCode', child_sp.set_code,
        'productLine', child_sp.product_line,
        'physicalModelKind', child_sp.physical_model_kind,
        'packCount', child_sp.pack_count,
        'quantity', std_pack_qty::text
      )
    );

    IF collector_pack_qty > 0 AND collector_child_sp.id IS NOT NULL THEN
      child_asset_id := app.ensure_sealed_product_asset(collector_child_sp.id);
      child_inv_id := app.ensure_inventory(owner, child_asset_id);
      sealed_grants := sealed_grants || jsonb_build_array(
        jsonb_build_object(
          'sealedProductId', collector_child_sp.id,
          'inventoryAssetId', child_inv_id,
          'skuKey', collector_child_sp.sku_key,
          'title', collector_child_sp.title,
          'setCode', collector_child_sp.set_code,
          'productLine', collector_child_sp.product_line,
          'physicalModelKind', collector_child_sp.physical_model_kind,
          'packCount', collector_child_sp.pack_count,
          'quantity', collector_pack_qty::text
        )
      );
    END IF;

    set_code_upper := coalesce(nullif(upper(trim(sp.set_code)), ''), 'MTG');
    sku_clean := left(regexp_replace(lower(coalesce(sp.sku_key, 'sealed')), '[^a-z0-9_-]', '-', 'g'), 96);

    IF sp.product_line = 'booster_box' THEN
      SELECT p.id INTO buyabox_id
      FROM app.printing p
      LEFT JOIN app.card_set cs ON cs.id = p.set_id
      WHERE (p.set_id = sp.set_id OR (cs.code IS NOT NULL AND upper(cs.code) = set_code_upper))
        AND p.promo_types IS NOT NULL
        AND 'buyabox' = ANY(p.promo_types)
      ORDER BY (lower(coalesce(p.finish, 'nonfoil')) <> 'nonfoil') DESC, p.id
      LIMIT 1;
      IF buyabox_id IS NOT NULL THEN
        contents := contents || jsonb_build_array(
          jsonb_build_object('printingId', buyabox_id::text, 'quantity', '1')
        );
        reveal_cards := reveal_cards || jsonb_build_array(
          jsonb_build_object(
            'printingId', buyabox_id::text,
            'finishKind', 'traditional',
            'reveal', 'known'
          )
        );
      END IF;
    END IF;

    IF sp.product_line IN ('bundle', 'gift_bundle') THEN
      land_lines := app.resolve_set_basic_land_pack(sp.set_id);
      FOR line IN SELECT value FROM jsonb_array_elements(land_lines) LOOP
        contents := contents || jsonb_build_array(
          jsonb_build_object(
            'printingId', line->>'printingId',
            'quantity', (line->>'quantity')::integer::text
          )
        );
        FOR i IN 1..(line->>'quantity')::integer LOOP
          reveal_cards := reveal_cards || jsonb_build_array(
            jsonb_build_object(
              'printingId', line->>'printingId',
              'finishKind', CASE WHEN lower(coalesce(line->>'finish', 'nonfoil')) <> 'nonfoil' THEN 'traditional' ELSE 'nonfoil' END,
              'reveal', 'known'
            )
          );
        END LOOP;
      END LOOP;
    END IF;

    IF sp.product_line = 'prerelease_pack' AND coalesce(sp.card_count, 0) > 0 THEN
      promo_card := app.roll_prerelease_promo_v1(sp.set_id, set_code_upper, seed);
      IF promo_card IS NOT NULL THEN
        contents := contents || jsonb_build_array(
          jsonb_build_object('printingId', promo_card->>'printingId', 'quantity', '1')
        );
        reveal_cards := reveal_cards || jsonb_build_array(promo_card);
      END IF;
    END IF;

    IF jsonb_array_length(reveal_cards) > 0 THEN
      reveal_tree := jsonb_build_object(
        'containerSkuKey', sku_clean,
        'packs', jsonb_build_array(
          jsonb_build_object(
            'packCode', 'container-cards',
            'setCode', set_code_upper,
            'cards', reveal_cards
          )
        )
      );
    END IF;

    result := jsonb_build_object(
      'version', 'container-unpack-v2',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'productLine', sp.product_line,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'sealedGrants', sealed_grants
    );
    IF reveal_tree IS NOT NULL THEN
      result := result || jsonb_build_object('revealTree', reveal_tree);
    END IF;

  ELSIF def.kind = 'sealed_product' AND is_tournament_pack THEN
    target_card_count := least(75, greatest(60, coalesce(sp.card_count, 60)));
    drawn := app.draw_fixed_card_count_v1(sp.id, target_card_count, seed, 'mystery');
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
    result := jsonb_build_object(
      'version', 'pack-result-fixed-count-v1',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'productLine', sp.product_line,
      'cardCount', target_card_count,
      'revealMode', 'mystery',
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'revealTree', reveal_tree
    );

  ELSIF def.kind = 'sealed_product' AND (container_pack_count > 1 OR sp.is_container OR collation_sp_id IS NULL) THEN
    drawn := app.draw_sealed_container_v2(sp.id, recipe.id, 1, seed);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
    result := jsonb_build_object(
      'version', 'pack-result-sealed-container-v2',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'packCount', 1,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'revealTree', reveal_tree
    );

  ELSIF collation_sp_id IS NOT NULL THEN
    drawn := app.draw_sealed_product_v1(collation_sp_id, seed);
    drawn := app.claim_sealed_serials_v1(collation_sp_id, operation, opened, p_actor, seed, drawn);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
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
    contents := app.draw_booster_recipe_v2(recipe.id, seed);
    result := jsonb_build_object(
      'version', 'pack-result-sha256-counter512-v2',
      'seed', encode(seed, 'hex'),
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents
    );
  END IF;

  ids := ARRAY[p_inventory];

  FOR grant_line IN SELECT value FROM jsonb_array_elements(sealed_grants) LOOP
    ids := array_append(ids, (grant_line->>'inventoryAssetId')::uuid);
  END LOOP;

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
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'no unheld pack available';
  END IF;

  INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, operation_id, result_ref)
  VALUES(opened, p_inventory, recipe.id, operation, result::text);

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES(operation, p_inventory, 'debit', 1, 'pack_open', opened::text);

  FOR grant_line IN SELECT value FROM jsonb_array_elements(sealed_grants) LOOP
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES(
      operation,
      (grant_line->>'inventoryAssetId')::uuid,
      'credit',
      (grant_line->>'quantity')::numeric,
      'pack_open',
      opened::text
    );
  END LOOP;

  FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
    SELECT i.id INTO STRICT inventory
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE i.owner_id = owner AND d.printing_id = (line->>'printingId')::uuid AND d.kind = 'card';
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES(operation, inventory, 'credit', (line->>'quantity')::numeric, 'pack_open', opened::text);
  END LOOP;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  RETURN app.finish_account_command(command.id, true, jsonb_build_object('resourceId', opened::text));
END;
$$;

-- Support `authored-sealed-v1` in app.validate_pack_open alongside all historical versions.
CREATE OR REPLACE FUNCTION app.validate_pack_open(p_operation uuid)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  opened app.pack_open_receipt;
  recipe app.booster_recipe;
  result jsonb;
  expected jsonb;
  expected_grants jsonb := '[]'::jsonb;
  expected_draw jsonb;
  expected_tree jsonb;
  expected_cards jsonb;
  claim record;
  v_slot_idx integer;
  v_slot_card jsonb;
  v_result_cards jsonb;
  v_fallback_id uuid;
  v_rebuilt_counts jsonb;
  v_rebuilt_contents jsonb;
  v_k text;
  v_any_fallback boolean := false;
  owner uuid;
  actor uuid;
  wanted jsonb;
  actual jsonb;
  wanted_grants jsonb;
  actual_grants jsonb;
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

  IF result->>'version' = 'authored-sealed-v1' THEN
    IF result - ARRAY['version','seed','sealedProductId','productLine','revealMode','planHash','recipeQualification','contents','sealedGrants','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string'
      OR jsonb_typeof(result->'contents') IS DISTINCT FROM 'array'
      OR jsonb_typeof(result->'sealedGrants') IS DISTINCT FROM 'array'
      OR (jsonb_array_length(result->'contents') = 0 AND jsonb_array_length(result->'sealedGrants') = 0) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected := result->'contents';
    expected_grants := result->'sealedGrants';

  ELSIF result->>'version' = 'container-unpack-v2' THEN
    IF result - ARRAY['version','seed','sealedProductId','productLine','planHash','recipeQualification','contents','sealedGrants','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string'
      OR jsonb_typeof(result->'sealedGrants') IS DISTINCT FROM 'array'
      OR jsonb_array_length(result->'sealedGrants') < 1
      OR jsonb_typeof(result->'contents') IS DISTINCT FROM 'array' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected := result->'contents';
    expected_grants := result->'sealedGrants';

  ELSIF result->>'version' = 'pack-result-fixed-count-v1' THEN
    IF result - ARRAY['version','seed','sealedProductId','productLine','cardCount','revealMode','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string'
      OR jsonb_typeof(result->'cardCount') IS DISTINCT FROM 'number' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_fixed_card_count_v1(
      (result->>'sealedProductId')::uuid,
      (result->>'cardCount')::integer,
      decode(result->>'seed', 'hex'),
      coalesce(result->>'revealMode', 'known')
    );
    expected := expected_draw->'contents';
    expected_tree := expected_draw->'revealTree';
    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM expected_tree THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic fixed count draw';
    END IF;

  ELSIF result->>'version' = 'pack-result-known-product-v1' THEN
    IF result - ARRAY['version','seed','sealedProductId','productLine','revealMode','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_container_v1(
      (result->>'sealedProductId')::uuid,
      opened.recipe_id,
      1,
      decode(result->>'seed', 'hex')
    );
    expected := expected_draw->'contents';
    IF result->'contents' IS DISTINCT FROM expected THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic known product draw';
    END IF;

  ELSIF result->>'version' = 'pack-result-sealed-container-v1' THEN
    IF result - ARRAY['version','seed','sealedProductId','packCount','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string'
      OR jsonb_typeof(result->'packCount') IS DISTINCT FROM 'number' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_container_v1(
      (result->>'sealedProductId')::uuid,
      opened.recipe_id,
      (result->>'packCount')::integer,
      decode(result->>'seed', 'hex')
    );
    expected := expected_draw->'contents';
    expected_tree := expected_draw->'revealTree';
    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM expected_tree THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic sealed container draw';
    END IF;

  ELSIF result->>'version' = 'pack-result-sealed-container-v2' THEN
    IF result - ARRAY['version','seed','sealedProductId','packCount','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string'
      OR jsonb_typeof(result->'packCount') IS DISTINCT FROM 'number' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_container_v2(
      (result->>'sealedProductId')::uuid,
      opened.recipe_id,
      (result->>'packCount')::integer,
      decode(result->>'seed', 'hex')
    );
    expected := expected_draw->'contents';
    expected_tree := expected_draw->'revealTree';
    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM expected_tree THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic sealed container draw';
    END IF;

  ELSIF result->>'version' = 'pack-result-sealed-collation-v2' THEN
    IF result - ARRAY['version','seed','sealedProductId','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_product_v1(
      (result->>'sealedProductId')::uuid,
      decode(result->>'seed', 'hex')
    );
    expected_tree := expected_draw->'revealTree';
    expected_cards := expected_tree->'packs'->0->'cards';

    FOR claim IN
      SELECT c.slot_index, c.printing_id, c.serial_label, c.account_id, c.pack_open_receipt_id
      FROM app.sealed_serial_claim c
      WHERE c.operation_id = p_operation
      ORDER BY c.slot_index ASC
    LOOP
      IF claim.account_id <> actor
         OR claim.pack_open_receipt_id <> opened.id
         OR claim.slot_index < 0
         OR claim.slot_index >= jsonb_array_length(expected_cards)
         OR (expected_cards->claim.slot_index->>'printingId')::uuid <> claim.printing_id THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack serial claim does not match deterministic draw';
      END IF;
      expected_cards := jsonb_set(
        expected_cards,
        ARRAY[claim.slot_index::text, 'serialNumber'],
        to_jsonb(claim.serial_label),
        true
      );
    END LOOP;

    expected_tree := jsonb_set(expected_tree, '{packs,0,cards}', expected_cards, true);

    v_result_cards := result->'revealTree'->'packs'->0->'cards';
    IF jsonb_typeof(v_result_cards) = 'array'
       AND jsonb_array_length(v_result_cards) = jsonb_array_length(expected_cards) THEN
      FOR v_slot_idx IN 0..(jsonb_array_length(expected_cards) - 1) LOOP
        v_slot_card := expected_cards->v_slot_idx;
        IF (v_slot_card->>'printingId') IS DISTINCT FROM (v_result_cards->v_slot_idx->>'printingId') THEN
          SELECT sp.fallback_printing_id INTO v_fallback_id
          FROM app.sealed_serial_pool sp
          JOIN app.sealed_product prod ON prod.id = (result->>'sealedProductId')::uuid
          WHERE sp.active
            AND sp.printing_id = (v_slot_card->>'printingId')::uuid
            AND upper(sp.set_code) = upper(prod.set_code)
            AND (sp.product_line IS NULL OR sp.product_line = prod.product_line)
            AND sp.claimed_count >= sp.total_supply
            AND sp.fallback_printing_id IS NOT NULL
          LIMIT 1;

          IF v_fallback_id IS NOT NULL
             AND v_fallback_id::text = (v_result_cards->v_slot_idx->>'printingId') THEN
            expected_cards := jsonb_set(
              expected_cards,
              ARRAY[v_slot_idx::text, 'printingId'],
              to_jsonb(v_fallback_id::text),
              true
            );
            v_any_fallback := true;
          END IF;
        END IF;
      END LOOP;
    END IF;

    IF v_any_fallback THEN
      expected_tree := jsonb_set(expected_tree, '{packs,0,cards}', expected_cards, true);
      v_rebuilt_counts := '{}'::jsonb;
      v_rebuilt_contents := '[]'::jsonb;
      FOR v_slot_card IN SELECT value FROM jsonb_array_elements(expected_cards) LOOP
        v_rebuilt_counts := jsonb_set(
          v_rebuilt_counts,
          ARRAY[v_slot_card->>'printingId'],
          to_jsonb(COALESCE((v_rebuilt_counts->>(v_slot_card->>'printingId'))::integer, 0) + 1),
          true
        );
      END LOOP;
      FOR v_k IN SELECT key FROM jsonb_each(v_rebuilt_counts) ORDER BY key LOOP
        v_rebuilt_contents := v_rebuilt_contents || jsonb_build_array(
          jsonb_build_object('printingId', v_k, 'quantity', (v_rebuilt_counts->>v_k))
        );
      END LOOP;
      expected := v_rebuilt_contents;
    ELSE
      expected := expected_draw->'contents';
    END IF;

    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM expected_tree THEN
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

  ELSIF result->>'version' = 'pack-result-sha256-counter512-v2' THEN
    IF result - ARRAY['version','seed','planHash','recipeQualification','contents'] <> '{}'::jsonb THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected := app.draw_booster_recipe_v2(opened.recipe_id, decode(result->>'seed', 'hex'));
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

  SELECT coalesce(jsonb_object_agg(value->>'printingId', value->>'quantity'), '{}'::jsonb) INTO wanted
  FROM jsonb_array_elements(expected);

  SELECT coalesce(jsonb_object_agg(p.printing_id::text, p.quantity::text), '{}'::jsonb) INTO actual
  FROM (
    SELECT d.printing_id, sum(l.quantity) AS quantity
    FROM app.ledger_posting l
    JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE l.operation_id = p_operation AND l.direction = 'credit' AND d.kind = 'card'
    GROUP BY d.printing_id
  ) p;

  SELECT coalesce(jsonb_object_agg(value->>'inventoryAssetId', value->>'quantity'), '{}'::jsonb) INTO wanted_grants
  FROM jsonb_array_elements(expected_grants);

  SELECT coalesce(jsonb_object_agg(p.inventory_asset_id::text, p.quantity::text), '{}'::jsonb) INTO actual_grants
  FROM (
    SELECT l.inventory_asset_id, sum(l.quantity) AS quantity
    FROM app.ledger_posting l
    JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE l.operation_id = p_operation AND l.direction = 'credit' AND d.kind = 'sealed_product'
    GROUP BY l.inventory_asset_id
  ) p;

  IF wanted IS DISTINCT FROM actual
    OR wanted_grants IS DISTINCT FROM actual_grants
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation)
       <> jsonb_array_length(expected) + jsonb_array_length(expected_grants) + 1
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation AND direction = 'debit' AND inventory_asset_id = opened.inventory_asset_id AND quantity = 1) <> 1
    OR EXISTS(
      SELECT 1 FROM app.ledger_posting p
      JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
      WHERE p.operation_id = p_operation AND (i.owner_id <> owner OR p.source_kind <> 'pack_open' OR p.source_ref <> opened.id::text)
    ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack opening postings do not match committed outcome';
  END IF;
END;
$$;
