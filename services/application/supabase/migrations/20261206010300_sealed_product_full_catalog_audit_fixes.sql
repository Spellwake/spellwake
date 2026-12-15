-- Full sealed_product catalog audit fixes:
-- 1. Align multiplayer_box / multiplayer_board_box (Game Night, Planechase, Archenemy)
--    between DB and classifyMtgjsonProductLine so Supply and Packs render the same 3D model.
-- 2. Fix 9 Commander Decks and 12 Commander Kits/Packs with card_count = 1 -> 100 cards,
--    and fix box_set / precon_deck rows with erroneously tiny card_count (1-2 cards).
-- 3. Fix authentic pack_count on Set Booster Boxes (30 / 24 / 18) and Jumpstart Booster Boxes (24 / 18).
-- 4. Fix g17 / g18 Gift Packs (fixed card box sets, not 10-pack gift bundles) and
--    Reality Fracture Secret Lair Bundle.
-- 5. Turn all "Set of N" multi-deck / multi-theme-booster bundles into true one-level
--    containers that unpack into their N individual child sealed products!

-- 1. Multiplayer box sets (Game Night, Planechase, Archenemy) -> multiplayer_box / multiplayer_board_box
UPDATE app.sealed_product
SET product_line = 'multiplayer_box',
    physical_model_kind = 'multiplayer_board_box'
WHERE product_line = 'box_set'
  AND (
    lower(title) LIKE '%game night%'
    OR lower(title) LIKE '%planechase%'
    OR lower(title) LIKE '%archenemy%'
  );

-- 2. Commander Kits / Packs & Commander Decks with bogus card_count <= 3 -> 100 cards
UPDATE app.sealed_product
SET card_count = 100
WHERE product_line = 'commander_deck'
  AND coalesce(card_count, 0) <= 3;

UPDATE app.sealed_product
SET product_line = 'commander_deck',
    physical_model_kind = 'commander_precon_box',
    is_container = false,
    card_count = 100
WHERE product_line = 'box_set'
  AND coalesce(card_count, 0) <= 3
  AND (lower(title) LIKE '%commander kit%' OR lower(title) LIKE '%commander pack%');

UPDATE app.sealed_product
SET card_count = 125
WHERE sku_key = 'fin-final-fantasy-deck-builder-box'
  AND coalesce(card_count, 0) <= 3;

-- Remaining box_set rows with bogus card_count <= 3 (tins, play packs, deluxe collections, figure sets)
UPDATE app.sealed_product
SET card_count = least(400, greatest(60, coalesce(pack_equivalent_units, 4) * 15))
WHERE product_line = 'box_set'
  AND coalesce(card_count, 0) <= 3;

-- 3. Authentic Set Booster Box and Jumpstart Booster Box pack counts
UPDATE app.sealed_product
SET pack_count = CASE
      WHEN upper(set_code) = 'CLB' THEN 18
      WHEN upper(set_code) IN ('CMM', 'MH2', 'DMR') THEN 24
      ELSE 30
    END,
    pack_equivalent_units = CASE
      WHEN upper(set_code) = 'CLB' THEN 18
      WHEN upper(set_code) IN ('CMM', 'MH2', 'DMR') THEN 24
      ELSE 30
    END
WHERE product_line = 'booster_box'
  AND lower(title) LIKE '%set booster box%'
  AND pack_count = 36;

UPDATE app.sealed_product
SET pack_count = CASE
      WHEN upper(set_code) IN ('DMU', 'BRO', 'ONE', 'MOM', 'LTR') THEN 18
      ELSE 24
    END,
    pack_equivalent_units = CASE
      WHEN upper(set_code) IN ('DMU', 'BRO', 'ONE', 'MOM', 'LTR') THEN 18
      ELSE 24
    END
WHERE product_line = 'booster_box'
  AND lower(title) LIKE '%jumpstart%'
  AND pack_count NOT IN (18, 24);

-- 4. Fix 2017/2018 Gift Packs (5 foil promos + 4 packs -> box_set, 65 cards) and non-SLD Secret Lair Bundle
UPDATE app.sealed_product
SET product_line = 'box_set',
    physical_model_kind = 'collector_vault_box',
    is_container = false,
    pack_count = NULL,
    card_count = 65
WHERE sku_key IN ('g17-2017-gift-pack', 'g18-2018-gift-pack');

-- 5. Mark "Set of N" multi-deck / multi-theme-booster bundles as one-level containers
UPDATE app.sealed_product
SET is_container = true,
    pack_count = least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
WHERE active
  AND product_line IN ('commander_deck', 'precon_deck', 'duel_deck', 'starter_kit', 'theme_booster', 'secret_lair')
  AND title ~* '\mSet of [0-9]+\M';

-- 6. Helper: resolve N child sealed products for a "Set of N" multi-deck / multi-pack bundle.
CREATE OR REPLACE FUNCTION app.resolve_set_of_n_children(
  p_container app.sealed_product,
  p_count integer
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  want_collector boolean := lower(coalesce(p_container.title, '')) LIKE '%collector%';
  want_foil boolean := lower(coalesce(p_container.title, '')) LIKE '%foil%'
    AND lower(coalesce(p_container.title, '')) NOT LIKE '%non-foil%'
    AND lower(coalesce(p_container.title, '')) NOT LIKE '%non foil%';
  child record;
  grants jsonb := '[]'::jsonb;
  matched_count integer := 0;
  first_child app.sealed_product;
  remainder integer;
BEGIN
  FOR child IN
    SELECT sp.*
    FROM app.sealed_product sp
    WHERE sp.active
      AND sp.id <> p_container.id
      AND NOT sp.is_container
      AND upper(sp.set_code) = upper(p_container.set_code)
      AND sp.product_line = p_container.product_line
      AND sp.title !~* '\mSet of [0-9]+\M'
      AND lower(sp.title) NOT LIKE '%display%'
      AND lower(sp.title) NOT LIKE '%case%'
    ORDER BY
      CASE
        WHEN want_collector AND lower(sp.title) LIKE '%collector%' THEN 0
        WHEN NOT want_collector AND lower(sp.title) NOT LIKE '%collector%' THEN 0
        ELSE 1
      END,
      CASE
        WHEN want_foil AND lower(sp.title) LIKE '%foil%' THEN 0
        WHEN NOT want_foil AND lower(sp.title) NOT LIKE '%foil%' THEN 0
        ELSE 1
      END,
      sp.title,
      sp.id
    LIMIT p_count
  LOOP
    IF matched_count = 0 THEN
      first_child := child;
    END IF;
    matched_count := matched_count + 1;
    grants := grants || jsonb_build_array(
      jsonb_build_object(
        'sealedProductId', child.id,
        'skuKey', child.sku_key,
        'title', child.title,
        'setCode', child.set_code,
        'productLine', child.product_line,
        'physicalModelKind', child.physical_model_kind,
        'packCount', child.pack_count,
        'quantity', 1
      )
    );
  END LOOP;

  -- If the set has fewer distinct child SKUs than N (e.g. a generic single theme booster SKU),
  -- top up the first child's quantity so total granted items equals p_count.
  IF matched_count > 0 AND matched_count < p_count THEN
    remainder := p_count - matched_count;
    grants := jsonb_set(
      grants,
      '{0,quantity}',
      to_jsonb(1 + remainder),
      true
    );
  END IF;

  RETURN grants;
END;
$$;

-- 7. Update app.open_pack to also unpack "Set of N" multi-deck / multi-pack containers one level!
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
      AND sp.product_line IN ('commander_deck', 'precon_deck', 'duel_deck', 'starter_kit', 'theme_booster', 'secret_lair');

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

  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES(operation, 'pack_open', command.id::text, 'pack_open', p_actor, clock_timestamp(), 'pending');
  UPDATE app.command_receipt SET operation_id = operation WHERE id = command.id;

  seed := app.new_pack_seed_v1();

  IF def.kind = 'sealed_product' AND is_set_of_n_container THEN
    set_of_n_children := app.resolve_set_of_n_children(sp, sp.pack_count);
    IF jsonb_array_length(set_of_n_children) > 0 THEN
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
    ELSE
      -- Fallback if no child SKUs exist for this set: draw fixed card count * pack_count (capped at 400).
      target_card_count := least(400, greatest(1, coalesce(sp.card_count, 60) * greatest(1, sp.pack_count)));
      drawn := app.draw_fixed_card_count_v1(sp.id, target_card_count, seed, 'known');
      contents := drawn->'contents';
      reveal_tree := drawn->'revealTree';
      result := jsonb_build_object(
        'version', 'pack-result-fixed-count-v1',
        'seed', encode(seed, 'hex'),
        'sealedProductId', sp.id,
        'productLine', sp.product_line,
        'cardCount', target_card_count,
        'revealMode', 'known',
        'planHash', recipe.opening_plan_hash,
        'recipeQualification', recipe.qualification_ref,
        'contents', contents,
        'revealTree', reveal_tree
      );
    END IF;

  ELSIF def.kind = 'sealed_product' AND is_one_level_container THEN
    child_sp := app.resolve_container_child_sealed_product(sp, false);

    IF child_sp.id IS NOT NULL THEN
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
    ELSE
      target_card_count := least(400, greatest(1, coalesce(sp.card_count, 60)));
      drawn := app.draw_fixed_card_count_v1(sp.id, target_card_count, seed, 'known');
      contents := drawn->'contents';
      reveal_tree := drawn->'revealTree';
      result := jsonb_build_object(
        'version', 'pack-result-fixed-count-v1',
        'seed', encode(seed, 'hex'),
        'sealedProductId', sp.id,
        'productLine', sp.product_line,
        'cardCount', target_card_count,
        'revealMode', 'known',
        'planHash', recipe.opening_plan_hash,
        'recipeQualification', recipe.qualification_ref,
        'contents', contents,
        'revealTree', reveal_tree
      );
    END IF;

  ELSIF def.kind = 'sealed_product' AND (is_known_product OR is_tournament_pack) THEN
    target_card_count := least(
      400,
      greatest(
        1,
        coalesce(
          sp.card_count,
          CASE
            WHEN lower(sp.title) LIKE '%beginner box%' THEN 200
            WHEN sp.product_line = 'commander_deck' THEN 100
            WHEN sp.product_line IN ('duel_deck', 'starter_kit') THEN 120
            WHEN sp.product_line IN ('precon_deck', 'tournament_pack') THEN 60
            WHEN sp.product_line = 'secret_lair' THEN 5
            ELSE greatest(60, coalesce(sp.pack_equivalent_units, 4) * 15)
          END
        )
      )
    );
    drawn := app.draw_fixed_card_count_v1(
      sp.id,
      target_card_count,
      seed,
      CASE WHEN is_known_product THEN 'known' ELSE 'mystery' END
    );
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
    result := jsonb_build_object(
      'version', 'pack-result-fixed-count-v1',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'productLine', sp.product_line,
      'cardCount', target_card_count,
      'revealMode', CASE WHEN is_known_product THEN 'known' ELSE 'mystery' END,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'revealTree', reveal_tree
    );

  ELSIF def.kind = 'sealed_product' AND (container_pack_count > 1 OR sp.is_container OR collation_sp_id IS NULL) THEN
    drawn := app.draw_sealed_container_v1(sp.id, recipe.id, 1, seed);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
    result := jsonb_build_object(
      'version', 'pack-result-sealed-container-v1',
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
    contents := app.draw_booster_recipe_v1(recipe.id, seed);
    result := jsonb_build_object(
      'version', 'pack-result-sha256-counter512-v1',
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
