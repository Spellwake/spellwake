-- Enable opening any owned `d.kind = 'sealed_product'` (single boosters,
-- Booster Boxes, Bundles, Prerelease Packs, Scene Boxes, Decks) via `app.open_pack`
-- with deterministic multi-pack replay and `SealedRevealTree` validation.
BEGIN;

CREATE OR REPLACE FUNCTION app.draw_sealed_container_v1(
  p_sealed_product_id uuid,
  p_recipe_id uuid,
  p_pack_count integer,
  p_seed bytea
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  sp app.sealed_product;
  collation_sp_id uuid := NULL;
  pack_idx integer;
  pack_seed bytea;
  one_draw jsonb;
  one_pack jsonb;
  one_cards jsonb;
  card_line jsonb;
  copy_idx integer;
  qty integer;
  counts jsonb := '{}'::jsonb;
  contents jsonb := '[]'::jsonb;
  tree_packs jsonb := '[]'::jsonb;
  k text;
  set_code_upper text;
  sku_clean text;
  recipe_matches_set boolean := false;
  set_printings uuid[];
  pool_len integer := 0;
  slot_idx integer;
  slot_hash bytea;
  pick_idx integer;
  picked_id uuid;
BEGIN
  IF p_sealed_product_id IS NULL OR p_recipe_id IS NULL
    OR p_pack_count IS NULL OR p_pack_count NOT BETWEEN 1 AND 36
    OR p_seed IS NULL
  THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid sealed container draw parameters';
  END IF;

  SELECT * INTO STRICT sp FROM app.sealed_product WHERE id = p_sealed_product_id;
  set_code_upper := upper(sp.set_code);
  sku_clean := lower(regexp_replace(sp.sku_key, '[^a-z0-9_-]', '-', 'gi'));

  SELECT EXISTS (
    SELECT 1
    FROM app.booster_recipe br
    JOIN app.booster_product bp ON bp.id = br.product_id
    LEFT JOIN app.card_set cs ON cs.id = bp.set_id
    WHERE br.id = p_recipe_id
      AND (bp.set_id = sp.set_id OR (cs.code IS NOT NULL AND upper(cs.code) = set_code_upper))
  ) INTO recipe_matches_set;

  -- Prefer the product's own MTGJSON sheet collation, or the matching single booster's collation in this set.
  IF NOT sp.is_container
    AND sp.booster_config_json IS NOT NULL
    AND EXISTS (SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id)
  THEN
    collation_sp_id := sp.id;
  ELSE
    SELECT child.id INTO collation_sp_id
    FROM app.sealed_product child
    WHERE upper(child.set_code) = set_code_upper
      AND NOT child.is_container
      AND child.booster_config_json IS NOT NULL
      AND EXISTS (SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = child.id)
    ORDER BY
      CASE
        WHEN lower(sp.title) LIKE '%collector%' AND child.product_line = 'collector_booster' THEN 0
        WHEN child.product_line IN ('play_booster', 'draft_booster', 'set_booster') THEN 1
        ELSE 2
      END,
      child.id
    LIMIT 1;
  END IF;

  IF collation_sp_id IS NULL AND NOT recipe_matches_set THEN
    SELECT array_agg(p.id ORDER BY p.id) INTO set_printings
    FROM app.printing p
    JOIN app.card_set cs ON cs.id = p.set_id
    WHERE upper(cs.code) = set_code_upper
      AND app.catalogue_source_visible(p.catalogue_receipt_id);
    pool_len := coalesce(array_length(set_printings, 1), 0);
    IF pool_len = 0 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'no printings available for sealed product set';
    END IF;
  END IF;

  FOR pack_idx IN 0..(p_pack_count - 1) LOOP
    pack_seed := sha256(p_seed || convert_to(':' || pack_idx::text, 'UTF8'));
    IF collation_sp_id IS NOT NULL THEN
      one_draw := app.draw_sealed_product_v1(collation_sp_id, pack_seed);
      one_pack := one_draw->'revealTree'->'packs'->0;
      one_cards := one_pack->'cards';
      tree_packs := tree_packs || jsonb_build_array(
        jsonb_build_object(
          'packCode', coalesce(one_pack->>'packCode', 'pack') || '-' || (pack_idx + 1)::text,
          'setCode', coalesce(one_pack->>'setCode', set_code_upper),
          'cards', one_cards
        )
      );
      FOR card_line IN SELECT value FROM jsonb_array_elements(one_draw->'contents') LOOP
        counts := jsonb_set(
          counts,
          ARRAY[card_line->>'printingId'],
          to_jsonb(coalesce((counts->>(card_line->>'printingId'))::integer, 0) + (card_line->>'quantity')::integer),
          true
        );
      END LOOP;
    ELSIF recipe_matches_set THEN
      one_draw := app.draw_booster_recipe_v1(p_recipe_id, pack_seed);
      one_cards := '[]'::jsonb;
      FOR card_line IN SELECT value FROM jsonb_array_elements(one_draw) LOOP
        qty := (card_line->>'quantity')::integer;
        counts := jsonb_set(
          counts,
          ARRAY[card_line->>'printingId'],
          to_jsonb(coalesce((counts->>(card_line->>'printingId'))::integer, 0) + qty),
          true
        );
        FOR copy_idx IN 1..qty LOOP
          one_cards := one_cards || jsonb_build_array(
            jsonb_build_object('printingId', card_line->>'printingId')
          );
        END LOOP;
      END LOOP;
      tree_packs := tree_packs || jsonb_build_array(
        jsonb_build_object(
          'packCode', 'pack-' || (pack_idx + 1)::text,
          'setCode', set_code_upper,
          'cards', one_cards
        )
      );
    ELSE
      one_cards := '[]'::jsonb;
      FOR slot_idx IN 0..13 LOOP
        slot_hash := sha256(pack_seed || convert_to(':' || slot_idx::text, 'UTF8'));
        pick_idx := (
          ((get_byte(slot_hash, 0)::bigint << 24)
           | (get_byte(slot_hash, 1)::bigint << 16)
           | (get_byte(slot_hash, 2)::bigint << 8)
           | get_byte(slot_hash, 3)::bigint) % pool_len
        )::integer + 1;
        picked_id := set_printings[pick_idx];
        counts := jsonb_set(
          counts,
          ARRAY[picked_id::text],
          to_jsonb(coalesce((counts->>(picked_id::text))::integer, 0) + 1),
          true
        );
        one_cards := one_cards || jsonb_build_array(
          jsonb_build_object('printingId', picked_id::text)
        );
      END LOOP;
      tree_packs := tree_packs || jsonb_build_array(
        jsonb_build_object(
          'packCode', 'pack-' || (pack_idx + 1)::text,
          'setCode', set_code_upper,
          'cards', one_cards
        )
      );
    END IF;
  END LOOP;

  FOR k IN SELECT key FROM jsonb_each(counts) ORDER BY key LOOP
    contents := contents || jsonb_build_array(
      jsonb_build_object('printingId', k, 'quantity', (counts->>k))
    );
  END LOOP;

  RETURN jsonb_build_object(
    'contents', contents,
    'revealTree', jsonb_build_object(
      'containerSkuKey', left(sku_clean, 96),
      'packs', tree_packs
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.draw_sealed_container_v1(uuid, uuid, integer, bytea)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.guard_pack_open_receipt() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_OP <> 'INSERT' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'accepted pack outcome is immutable';
  END IF;
  IF NOT EXISTS (
    SELECT 1
    FROM app.ledger_operation o
    JOIN app.command_receipt c ON c.id::text = o.source_ref
    JOIN app.inventory_asset i ON i.id = NEW.inventory_asset_id
    JOIN app.asset_owner a ON a.id = i.owner_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE o.id = NEW.operation_id
      AND o.kind = 'pack_open'
      AND o.source_scope = 'pack_open'
      AND o.state = 'pending'
      AND o.actor_account_id = a.account_id
      AND c.account_id = a.account_id
      AND c.scope = 'pack_open'
      AND c.state = 'pending'
      AND c.operation_id = o.id
      AND c.target_ref = i.id::text
      AND (
        (d.kind = 'pack' AND d.recipe_id = NEW.recipe_id)
        OR (d.kind = 'sealed_product' AND d.sealed_product_id IS NOT NULL)
      )
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack receipt requires its pending actor and inventory source';
  END IF;
  RETURN NEW;
END $$;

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
  def app.asset_definition;
  sp app.sealed_product;
  owner uuid;
  seed bytea;
  contents jsonb;
  reveal_tree jsonb := NULL;
  collation_sp_id uuid := NULL;
  container_pack_count integer := 1;
  drawn jsonb;
  line jsonb;
  card uuid;
  ids uuid[];
  inventory uuid;
  available numeric;
  operation uuid := gen_random_uuid();
  opened uuid := gen_random_uuid();
  result jsonb;
  is_legacy_container_sku boolean := false;
BEGIN
  IF p_inventory IS NULL OR p_inventory = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack inventory identity required';
  END IF;

  -- Legacy pack-kind container routing (if any exist).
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
      -- Starter/Commander/Box sets without a booster_recipe still open deterministically
      -- from their own set's app.printing rows; pick any qualified recipe_id for receipt FK.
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

    container_pack_count := greatest(1, least(36, coalesce(sp.pack_count, sp.pack_equivalent_units, 1)));
    IF container_pack_count = 1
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
  IF def.kind = 'sealed_product' AND (container_pack_count > 1 OR sp.is_container OR collation_sp_id IS NULL) THEN
    drawn := app.draw_sealed_container_v1(sp.id, recipe.id, container_pack_count, seed);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
    result := jsonb_build_object(
      'version', 'pack-result-sealed-container-v1',
      'seed', encode(seed, 'hex'),
      'sealedProductId', sp.id,
      'packCount', container_pack_count,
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

  IF result->>'version' = 'pack-result-sealed-container-v1' THEN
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
      WHERE p.operation_id = p_operation AND (i.owner_id <> owner OR p.source_kind <> 'pack_open' OR p.source_ref <> opened.id::text)
    ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack opening postings do not match committed outcome';
  END IF;
END $function$;

COMMIT;
