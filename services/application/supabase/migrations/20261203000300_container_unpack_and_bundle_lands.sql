-- Server-side container unpacking for Booster Boxes, Prerelease Packs, and
-- Bundles / Fat Packs:
--   - Booster Boxes / Prerelease Packs / Sealed Cases -> credit `pack_count`
--     child booster packs of the matching set into Collection Packs.
--   - Bundles / Fat Packs (`bundle`, `gift_bundle`) -> credit `pack_count`
--     child booster packs PLUS the set's authentic basic land pack (20 nonfoil
--     + 20 foil set-specific basic land printings; zero dice or cosmetics).

CREATE OR REPLACE FUNCTION app.resolve_set_basic_land_pack(
  p_set_id uuid
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  land_name text;
  nonfoil_id uuid;
  foil_id uuid;
  out_lines jsonb := '[]'::jsonb;
BEGIN
  IF p_set_id IS NULL THEN
    RETURN out_lines;
  END IF;

  FOREACH land_name IN ARRAY ARRAY['Plains', 'Island', 'Swamp', 'Mountain', 'Forest'] LOOP
    nonfoil_id := NULL;
    foil_id := NULL;

    SELECT p.id INTO nonfoil_id
    FROM app.printing p
    JOIN app.card_definition cd ON cd.id = p.definition_id
    WHERE p.set_id = p_set_id
      AND lower(cd.name) = lower(land_name)
      AND p.finish = 'nonfoil'
    ORDER BY p.collector_number NULLS LAST, p.id
    LIMIT 1;

    SELECT p.id INTO foil_id
    FROM app.printing p
    JOIN app.card_definition cd ON cd.id = p.definition_id
    WHERE p.set_id = p_set_id
      AND lower(cd.name) = lower(land_name)
      AND p.finish = 'foil'
    ORDER BY p.collector_number NULLS LAST, p.id
    LIMIT 1;

    IF nonfoil_id IS NOT NULL THEN
      out_lines := out_lines || jsonb_build_array(
        jsonb_build_object(
          'kind', 'card',
          'printingId', nonfoil_id,
          'name', land_name,
          'finish', 'nonfoil',
          'quantity', CASE WHEN foil_id IS NOT NULL THEN 4 ELSE 8 END
        )
      );
    END IF;

    IF foil_id IS NOT NULL THEN
      out_lines := out_lines || jsonb_build_array(
        jsonb_build_object(
          'kind', 'card',
          'printingId', foil_id,
          'name', land_name,
          'finish', 'foil',
          'quantity', 4
        )
      );
    END IF;
  END LOOP;

  RETURN out_lines;
END $$;

REVOKE ALL ON FUNCTION app.resolve_set_basic_land_pack(uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.unpack_sealed_container(
  p_actor uuid,
  p_inventory uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  command app.command_receipt;
  container_inv app.inventory_asset;
  container_recipe app.booster_recipe;
  container_product app.booster_product;
  sealed_row app.sealed_product;
  child_recipe_id uuid;
  child_pack_asset_id uuid;
  child_pack_inv_id uuid;
  owner uuid;
  available numeric;
  pack_qty integer;
  land_lines jsonb := '[]'::jsonb;
  line jsonb;
  card_asset_id uuid;
  card_inv_id uuid;
  ids uuid[];
  operation uuid := gen_random_uuid();
  opened uuid := gen_random_uuid();
  contents jsonb := '[]'::jsonb;
  result jsonb;
BEGIN
  IF p_inventory IS NULL OR p_inventory = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack inventory identity required';
  END IF;

  command := app.begin_account_command(
    p_actor,
    p_request,
    'pack_open',
    p_inventory::text,
    jsonb_build_object('inventoryAssetId', p_inventory)
  );
  IF command.state <> 'pending' THEN
    RETURN command.response_payload;
  END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT i.* INTO container_inv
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
  owner := container_inv.owner_id;

  PERFORM app.lock_valuation_catalogue(false);

  SELECT r.* INTO STRICT container_recipe
  FROM app.booster_recipe r
  JOIN app.asset_definition d ON d.recipe_id = r.id
  WHERE d.id = container_inv.asset_definition_id
  FOR SHARE OF r;

  SELECT bp.* INTO STRICT container_product
  FROM app.booster_product bp
  WHERE bp.id = container_recipe.product_id;

  SELECT sp.* INTO sealed_row
  FROM app.sealed_product sp
  WHERE sp.active
    AND sp.is_container
    AND (
      sp.sku_key = container_product.external_product_ref
      OR (sp.set_id = container_product.set_id AND lower(sp.title) = lower(container_product.name))
    )
  LIMIT 1;

  IF sealed_row.id IS NULL THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'container product definition unavailable'));
  END IF;

  pack_qty := coalesce(sealed_row.pack_count, 1);

  -- Resolve the set's child booster pack recipe (preferring Play/Draft/Set/Collector booster).
  SELECT br.id INTO child_recipe_id
  FROM app.booster_product bp
  JOIN app.booster_recipe br ON br.product_id = bp.id
  WHERE bp.set_id = coalesce(sealed_row.set_id, container_product.set_id)
    AND bp.id <> container_product.id
    AND br.qualified_at IS NOT NULL
    AND br.opening_plan IS NOT NULL
  ORDER BY
    CASE
      WHEN lower(bp.name) LIKE '%play booster%' THEN 0
      WHEN lower(bp.name) LIKE '%draft booster%' THEN 1
      WHEN lower(bp.name) LIKE '%set booster%' THEN 2
      WHEN lower(bp.name) LIKE '%collector booster%' THEN 3
      ELSE 4
    END,
    br.id
  LIMIT 1;

  IF child_recipe_id IS NULL THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'child booster recipe unavailable for set'));
  END IF;

  SELECT a.available INTO available FROM app.asset_availability a WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  -- Ensure child booster pack asset_definition + inventory row.
  INSERT INTO app.asset_definition(kind, recipe_id)
  VALUES ('pack', child_recipe_id)
  ON CONFLICT (recipe_id) DO NOTHING;

  SELECT id INTO STRICT child_pack_asset_id
  FROM app.asset_definition
  WHERE kind = 'pack' AND recipe_id = child_recipe_id;

  child_pack_inv_id := app.ensure_inventory(owner, child_pack_asset_id);
  ids := ARRAY[p_inventory, child_pack_inv_id];

  -- Bundles / Fat Packs also include authentic set-specific basic lands (no dice/cosmetics).
  IF sealed_row.product_line IN ('bundle', 'gift_bundle') THEN
    land_lines := app.resolve_set_basic_land_pack(coalesce(sealed_row.set_id, container_product.set_id));
    FOR line IN SELECT value FROM jsonb_array_elements(land_lines) LOOP
      INSERT INTO app.asset_definition(kind, printing_id)
      VALUES ('card', (line->>'printingId')::uuid)
      ON CONFLICT (printing_id) DO NOTHING;

      SELECT id INTO STRICT card_asset_id
      FROM app.asset_definition
      WHERE kind = 'card' AND printing_id = (line->>'printingId')::uuid;

      card_inv_id := app.ensure_inventory(owner, card_asset_id);
      ids := array_append(ids, card_inv_id);
    END LOOP;
  END IF;

  -- Lock all involved inventory rows in deterministic order.
  PERFORM id FROM app.inventory_asset WHERE id = ANY(ids) ORDER BY id FOR NO KEY UPDATE;

  SELECT a.available INTO available FROM app.asset_availability a WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  contents := jsonb_build_array(
    jsonb_build_object(
      'kind', 'pack',
      'recipeId', child_recipe_id,
      'assetId', child_pack_asset_id,
      'quantity', pack_qty
    )
  ) || land_lines;

  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES (operation, 'pack_open', command.id::text, 'pack_open', p_actor, clock_timestamp(), 'pending');
  UPDATE app.command_receipt SET operation_id = operation WHERE id = command.id;

  result := jsonb_build_object(
    'version', 'container-unpack-v1',
    'sealedProductId', sealed_row.id,
    'productLine', sealed_row.product_line,
    'contents', contents
  );

  INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, operation_id, result_ref)
  VALUES (opened, p_inventory, container_recipe.id, operation, result::text);

  -- Debit 1 container
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (operation, p_inventory, 'debit', 1, 'pack_open', opened::text);

  -- Credit child booster packs
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (operation, child_pack_inv_id, 'credit', pack_qty, 'pack_open', opened::text);

  -- Credit set-specific basic lands for Bundles / Fat Packs (zero dice/cosmetics)
  FOR line IN SELECT value FROM jsonb_array_elements(land_lines) LOOP
    SELECT i.id INTO STRICT card_inv_id
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE i.owner_id = owner
      AND d.printing_id = (line->>'printingId')::uuid
      AND d.kind = 'card';

    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (operation, card_inv_id, 'credit', (line->>'quantity')::numeric, 'pack_open', opened::text);
  END LOOP;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  RETURN app.finish_account_command(command.id, true, jsonb_build_object('resourceId', opened));
END $$;

REVOKE ALL ON FUNCTION app.unpack_sealed_container(uuid, uuid, uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Update economy_command dispatch so `container_unpack` calls `app.unpack_sealed_container`
-- and `open_pack` automatically routes container SKUs to `app.unpack_sealed_container`.
CREATE OR REPLACE FUNCTION app.open_pack(p_actor uuid, p_inventory uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE command app.command_receipt; recipe app.booster_recipe; pack app.inventory_asset; owner uuid;
 seed bytea; contents jsonb; line jsonb; card uuid; ids uuid[]; inventory uuid; available numeric;
 operation uuid:=gen_random_uuid(); opened uuid:=gen_random_uuid(); result jsonb;
 is_container_sku boolean := false;
BEGIN
 IF p_inventory IS NULL OR p_inventory='00000000-0000-0000-0000-000000000000'::uuid THEN
  RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='pack inventory identity required';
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

 command:=app.begin_account_command(p_actor,p_request,'pack_open',p_inventory::text,jsonb_build_object('inventoryAssetId',p_inventory));
 IF command.state<>'pending' THEN RETURN command.response_payload; END IF;
 PERFORM id FROM app.account WHERE id=p_actor AND state='active' FOR NO KEY UPDATE;
 IF NOT FOUND THEN RETURN app.finish_account_command(command.id,false,jsonb_build_object('account','account unavailable')); END IF;
 SELECT i.* INTO pack FROM app.inventory_asset i JOIN app.asset_owner a ON a.id=i.owner_id
 JOIN app.asset_definition d ON d.id=i.asset_definition_id WHERE i.id=p_inventory AND a.account_id=p_actor AND a.state='active' AND d.kind='pack';
 IF NOT FOUND THEN RETURN app.finish_account_command(command.id,false,jsonb_build_object('pack','owned pack unavailable')); END IF;
 owner:=pack.owner_id;
 PERFORM app.lock_valuation_catalogue(false);
 SELECT r.* INTO STRICT recipe FROM app.booster_recipe r JOIN app.asset_definition d ON d.recipe_id=r.id
 WHERE d.id=pack.asset_definition_id FOR SHARE OF r;
 IF recipe.opening_plan IS NULL THEN RETURN app.finish_account_command(command.id,false,jsonb_build_object('pack','opening recipe not qualified')); END IF;
 SELECT a.available INTO available FROM app.asset_availability a WHERE a.inventory_asset_id=p_inventory;
 IF available<1 THEN RETURN app.finish_account_command(command.id,false,jsonb_build_object('pack','no unheld pack available')); END IF;
 seed:=app.new_pack_seed_v1(); contents:=app.draw_booster_recipe_v1(recipe.id,seed); ids:=ARRAY[p_inventory];
 FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
  INSERT INTO app.asset_definition(kind,printing_id) VALUES('card',(line->>'printingId')::uuid) ON CONFLICT(printing_id) DO NOTHING;
  SELECT id INTO STRICT card FROM app.asset_definition WHERE kind='card' AND printing_id=(line->>'printingId')::uuid;
  inventory:=app.ensure_inventory(owner,card); ids:=array_append(ids,inventory);
 END LOOP;
 PERFORM id FROM app.inventory_asset WHERE id=ANY(ids) ORDER BY id FOR NO KEY UPDATE;
 SELECT a.available INTO available FROM app.asset_availability a WHERE a.inventory_asset_id=p_inventory;
 IF available<1 THEN RETURN app.finish_account_command(command.id,false,jsonb_build_object('pack','no unheld pack available')); END IF;
 INSERT INTO app.ledger_operation(id,kind,source_ref,source_scope,actor_account_id,created_at,state)
 VALUES(operation,'pack_open',command.id::text,'pack_open',p_actor,clock_timestamp(),'pending');
 UPDATE app.command_receipt SET operation_id=operation WHERE id=command.id;
 result:=jsonb_build_object('version','pack-result-sha256-counter512-v1','seed',encode(seed,'hex'),
 'planHash',recipe.opening_plan_hash,'recipeQualification',recipe.qualification_ref,'contents',contents);
 INSERT INTO app.pack_open_receipt(id,inventory_asset_id,recipe_id,operation_id,result_ref) VALUES(opened,p_inventory,recipe.id,operation,result::text);
 INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref)
 VALUES(operation,p_inventory,'debit',1,'pack_open',opened::text);
 FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
  SELECT i.id INTO STRICT inventory FROM app.inventory_asset i JOIN app.asset_definition d ON d.id=i.asset_definition_id
  WHERE i.owner_id=owner AND d.printing_id=(line->>'printingId')::uuid AND d.kind='card';
  INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref)
  VALUES(operation,inventory,'credit',(line->>'quantity')::numeric,'pack_open',opened::text);
 END LOOP;
 UPDATE app.ledger_operation SET state='committed' WHERE id=operation;
 RETURN app.finish_account_command(command.id,true,jsonb_build_object('resourceId',opened));
END $function$;
