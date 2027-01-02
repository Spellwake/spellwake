-- Exercise both native authoring paths on an empty or populated catalogue.
BEGIN;
DO $test$
DECLARE
  code text := 'Q' || upper(left(md5(gen_random_uuid()::text), 5));
  pack app.sealed_product;
  box app.sealed_product;
  card uuid;
  role_name text;
BEGIN
  FOREACH role_name IN ARRAY ARRAY['anon','authenticated','service_role'] LOOP
    IF has_function_privilege(role_name, 'app.sealed_opening_kind(app.sealed_product,uuid[])', 'EXECUTE')
       OR has_function_privilege(role_name, 'app.sealed_plan_hash(app.sealed_product)', 'EXECUTE')
       OR has_function_privilege(role_name, 'app.qualify_sealed_sheet()', 'EXECUTE') THEN
      RAISE EXCEPTION 'private qualification helpers exposed to %', role_name;
    END IF;
  END LOOP;

  WITH s AS (
    INSERT INTO app.card_set(external_set_ref, name) VALUES(gen_random_uuid()::text, 'Test set') RETURNING id
  ), d AS (
    INSERT INTO app.card_definition(oracle_ref, name) VALUES(gen_random_uuid()::text, 'Test card') RETURNING id
  )
  INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,image_ref)
  SELECT d.id,s.id,gen_random_uuid()::text,'common','nonfoil','fixture' FROM d,s RETURNING id INTO card;

  INSERT INTO app.sealed_product(sku_key,set_code,title,product_line,physical_model_kind,
    msrp_usd_cents,base_price_coins,pack_equivalent_units,recipe_json,active,is_container,booster_config_json)
  VALUES(lower(code)||'-play',code,'Star Trek Play Booster Pack','play_booster','booster_pack',
    549,1000,1,'[{"kind":"fixed_set"}]',true,false,
    '{"variants":[{"weight":1,"slots":[{"sheetKey":"common","count":14}]}]}')
  RETURNING * INTO pack;
  INSERT INTO app.sealed_product(sku_key,set_code,title,product_line,physical_model_kind,
    msrp_usd_cents,base_price_coins,pack_equivalent_units,recipe_json,active,is_container,pack_count)
  VALUES(lower(code)||'-box',code,'Star Trek Play Booster Box','booster_box','booster_box',
    14999,30000,30,'[{"kind":"fixed_set"}]',true,true,30)
  RETURNING * INTO box;

  INSERT INTO app.sealed_product_sheet(sealed_product_id,sheet_key,entries_json,total_weight)
  VALUES(pack.id,'common',jsonb_build_array(jsonb_build_object('printingId',gen_random_uuid())),1);
  IF app.sealed_opening_kind(pack) IS NOT NULL OR app.sealed_opening_kind(box) IS NOT NULL THEN
    RAISE EXCEPTION 'unknown printing qualified a pack or its parent';
  END IF;
  IF NOT EXISTS (
    SELECT FROM jsonb_array_elements(app.list_uncollated_sealed_products(50)) batch,
      jsonb_array_elements(batch->'products') item WHERE item->>'id' = pack.id::text
  ) THEN
    RAISE EXCEPTION 'partial collation missing from repair queue';
  END IF;
  UPDATE app.sealed_product_sheet SET entries_json = jsonb_build_array(jsonb_build_object('printingId',card))
    WHERE sealed_product_id = pack.id;
  IF app.sealed_opening_kind(pack) IS DISTINCT FROM 'collation'
     OR app.sealed_opening_kind(box) IS DISTINCT FROM 'container' THEN
    RAISE EXCEPTION 'complete native pack and parent require no legacy booster recipe';
  END IF;

  -- JSONB equality ignores numeric scale, but opening casts the text to integer.
  pack.booster_config_json := '{"variants":[
    {"slots":[{"sheetKey":"common","count":1}]},
    {"slots":[{"sheetKey":"common","count":1.0}]}
  ]}';
  IF app.sealed_opening_kind(pack) IS NOT NULL THEN
    RAISE EXCEPTION 'integer variant masked a fractional count in another variant';
  END IF;

  UPDATE app.sealed_product SET authored_contents_json = jsonb_build_object(
    'sealedGrants',jsonb_build_array(jsonb_build_object('skuKey',box.sku_key,'quantity',1))
  ) WHERE id = pack.id RETURNING * INTO pack;
  IF app.sealed_opening_kind(pack) IS NOT NULL THEN
    RAISE EXCEPTION 'recursive authored grant qualified';
  END IF;
  UPDATE app.sealed_product SET authored_contents_json = jsonb_build_object(
    'fixedCards',jsonb_build_array(jsonb_build_object('printingId',card,'quantity',1))
  ) WHERE id = pack.id RETURNING * INTO pack;
  IF app.sealed_opening_kind(pack) IS DISTINCT FROM 'authored' THEN
    RAISE EXCEPTION 'authored cards must take precedence over collation';
  END IF;
END;
$test$;
ROLLBACK;
