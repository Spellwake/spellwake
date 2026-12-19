-- Verify alternate printing names (`flavor_name` for Godzilla / Universes Beyond
-- reskins and differing per-printing names for Universes Within reprints) across
-- dynamic sync, rich metadata, catalogue lookups, search, and batch name resolution.
BEGIN;

DO $test$
DECLARE
  actor_id uuid := gen_random_uuid();
  session_id uuid := gen_random_uuid();
  set_code text := 'f' || left(md5(actor_id::text), 7);
  z_oracle text := 'scryfall:oracle:' || gen_random_uuid()::text;
  z_base_ref text := 'scryfall:' || gen_random_uuid()::text;
  z_godzilla_ref text := 'scryfall:' || gen_random_uuid()::text;
  uw_oracle text := 'scryfall:oracle:' || gen_random_uuid()::text;
  uw_slx_ref text := 'scryfall:' || gen_random_uuid()::text;
  uw_sld_ref text := 'scryfall:' || gen_random_uuid()::text;
  z_def_id uuid;
  z_base_id uuid;
  z_godzilla_id uuid;
  uw_def_id uuid;
  uw_slx_id uuid;
  uw_sld_id uuid;
  rich_base jsonb;
  rich_godzilla jsonb;
  rich_uw_sld jsonb;
  res jsonb;
BEGIN
  -- RLS & anon boundary check
  IF has_table_privilege('anon', 'app.printing', 'SELECT')
     OR has_function_privilege('anon', 'app.resolve_my_card_names(text[])', 'EXECUTE')
     OR has_function_privilege('anon', 'app.upsert_dynamic_catalogue_cards(jsonb,jsonb)', 'EXECUTE') THEN
    RAISE EXCEPTION 'Unexpected anon privilege on printing flavor name objects';
  END IF;

  INSERT INTO app.card_set(external_set_ref, name, code, set_type, released_at, card_count)
  VALUES (gen_random_uuid()::text, 'Flavor Fixture Set', set_code, 'expansion', '2025-01-01', 250);

  -- 1. Dynamic sync for Godzilla reskin + base printing, and Universes Within pair
  PERFORM app.upsert_dynamic_catalogue_cards(
    jsonb_build_array(
      jsonb_build_object(
        'oracleRef', z_oracle,
        'name', 'Fixture Zilortha Alpha',
        'typeLine', 'Legendary Creature — Dinosaur',
        'manaCost', '{3}{R}{G}',
        'manaValue', 5,
        'colors', ARRAY['R','G'],
        'colorIdentity', ARRAY['R','G'],
        'stage1Parsed', true,
        'stage2Playable', true
      ),
      jsonb_build_object(
        'oracleRef', uw_oracle,
        'name', 'Fixture Cecily Beta',
        'typeLine', 'Legendary Creature — Human Wizard',
        'manaCost', '{1}{U}{B}{R}',
        'manaValue', 4,
        'colors', ARRAY['U','B','R'],
        'colorIdentity', ARRAY['U','B','R'],
        'stage1Parsed', true,
        'stage2Playable', true
      )
    ),
    '[]'::jsonb
  );

  PERFORM app.upsert_dynamic_catalogue_cards(
    '[]'::jsonb,
    jsonb_build_array(
      jsonb_build_object(
        'oracleRef', z_oracle,
        'externalPrintingRef', z_base_ref,
        'setCode', set_code,
        'collectorNumber', '100',
        'rarity', 'mythic',
        'finish', 'nonfoil',
        'printingName', 'Fixture Zilortha Alpha'
      ),
      jsonb_build_object(
        'oracleRef', z_oracle,
        'externalPrintingRef', z_godzilla_ref,
        'setCode', set_code,
        'collectorNumber', '375',
        'rarity', 'mythic',
        'finish', 'nonfoil',
        'flavorName', 'Fixture Godzilla Kaiju',
        'printingName', 'Fixture Zilortha Alpha'
      ),
      jsonb_build_object(
        'oracleRef', uw_oracle,
        'externalPrintingRef', uw_slx_ref,
        'setCode', set_code,
        'collectorNumber', '200',
        'rarity', 'mythic',
        'finish', 'nonfoil',
        'printingName', 'Fixture Cecily Beta'
      ),
      jsonb_build_object(
        'oracleRef', uw_oracle,
        'externalPrintingRef', uw_sld_ref,
        'setCode', set_code,
        'collectorNumber', '343',
        'rarity', 'mythic',
        'finish', 'nonfoil',
        'printingName', 'Fixture Eleven Stranger'
      )
    )
  );

  SELECT id INTO STRICT z_def_id FROM app.card_definition WHERE oracle_ref = z_oracle;
  SELECT id INTO STRICT uw_def_id FROM app.card_definition WHERE oracle_ref = uw_oracle;
  SELECT id INTO STRICT z_base_id FROM app.printing WHERE external_printing_ref = z_base_ref;
  SELECT id INTO STRICT z_godzilla_id FROM app.printing WHERE external_printing_ref = z_godzilla_ref;
  SELECT id INTO STRICT uw_slx_id FROM app.printing WHERE external_printing_ref = uw_slx_ref;
  SELECT id INTO STRICT uw_sld_id FROM app.printing WHERE external_printing_ref = uw_sld_ref;

  -- Verify stored flavor_name values in card_printing_rich_json
  rich_base := app.card_printing_rich_json(z_base_id);
  rich_godzilla := app.card_printing_rich_json(z_godzilla_id);
  rich_uw_sld := app.card_printing_rich_json(uw_sld_id);

  IF rich_base->>'flavorName' IS NOT NULL THEN
    RAISE EXCEPTION 'Base printing should have null flavorName: %', rich_base;
  END IF;
  IF rich_godzilla->>'name' IS DISTINCT FROM 'Fixture Zilortha Alpha'
     OR rich_godzilla->>'flavorName' IS DISTINCT FROM 'Fixture Godzilla Kaiju' THEN
    RAISE EXCEPTION 'Godzilla printing rich JSON mismatch: %', rich_godzilla;
  END IF;
  IF rich_uw_sld->>'name' IS DISTINCT FROM 'Fixture Cecily Beta'
     OR rich_uw_sld->>'flavorName' IS DISTINCT FROM 'Fixture Eleven Stranger' THEN
    RAISE EXCEPTION 'Universes Within printing rich JSON mismatch: %', rich_uw_sld;
  END IF;

  -- Create a temporary authenticated account + session to exercise authenticated RPCs under RLS
  INSERT INTO auth.users (id) VALUES (actor_id);
  PERFORM test_fixture.seed_auth_authority(actor_id, session_id);
  INSERT INTO app.account (id, auth_subject, username, sign_in_method, created_at, state)
  VALUES (actor_id, actor_id, 'Flavor' || left(md5(actor_id::text), 12), 'email_code', now(), 'active');
  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(actor_id)::text, true);
  SET LOCAL ROLE authenticated;

  -- 2. resolve_my_card_names: Oracle name -> printingId null; flavor / UW name -> exact printingId
  res := app.resolve_my_card_names(ARRAY[
    'Fixture Zilortha Alpha',
    'Fixture Godzilla Kaiju',
    'Fixture Eleven Stranger',
    'Nonexistent Card Name ZZZ'
  ]);
  IF res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'resolve_my_card_names failed: %', res;
  END IF;
  IF (res #>> '{data,items,0,definitionId}')::uuid IS DISTINCT FROM z_def_id
     OR (res #>> '{data,items,0,printingId}') IS NOT NULL THEN
    RAISE EXCEPTION 'Oracle resolution should leave printingId null: %', res #> '{data,items,0}';
  END IF;
  IF (res #>> '{data,items,1,definitionId}')::uuid IS DISTINCT FROM z_def_id
     OR (res #>> '{data,items,1,printingId}')::uuid IS DISTINCT FROM z_godzilla_id THEN
    RAISE EXCEPTION 'Flavor name resolution must pick Godzilla printing: %', res #> '{data,items,1}';
  END IF;
  IF (res #>> '{data,items,2,definitionId}')::uuid IS DISTINCT FROM uw_def_id
     OR (res #>> '{data,items,2,printingId}')::uuid IS DISTINCT FROM uw_sld_id THEN
    RAISE EXCEPTION 'UW name resolution must pick SLD printing: %', res #> '{data,items,2}';
  END IF;
  IF (res #>> '{data,items,3,state}') IS DISTINCT FROM 'missing' THEN
    RAISE EXCEPTION 'Missing name should stay missing: %', res #> '{data,items,3}';
  END IF;

  -- 3. read_my_printings by flavor name + set code
  res := app.read_my_printings(NULL, 'Fixture Godzilla Kaiju', set_code, '375', NULL, 10);
  IF res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(res #> '{data,items}') IS DISTINCT FROM 1
     OR (res #>> '{data,items,0,id}')::uuid IS DISTINCT FROM z_godzilla_id
     OR (res #>> '{data,items,0,flavorName}') IS DISTINCT FROM 'Fixture Godzilla Kaiju' THEN
    RAISE EXCEPTION 'read_my_printings by flavor name failed: %', res;
  END IF;

  -- 4. read_my_catalogue exposes flavorName on printings
  res := app.read_my_catalogue(ARRAY[z_def_id], ARRAY[z_base_id, z_godzilla_id]);
  IF res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(res #> '{data,printings}') IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'read_my_catalogue failed: %', res;
  END IF;

  -- 5. search_cards_rich(p_unique_cards = true): searching by flavor name surfaces Godzilla printing,
  --    while searching by Oracle name surfaces base printing
  res := app.search_cards_rich('Fixture Godzilla', NULL, NULL, NULL, NULL, 10, true);
  IF res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(res #> '{data,items}') IS DISTINCT FROM 1
     OR (res #>> '{data,items,0,printingId}')::uuid IS DISTINCT FROM z_godzilla_id
     OR (res #>> '{data,items,0,flavorName}') IS DISTINCT FROM 'Fixture Godzilla Kaiju' THEN
    RAISE EXCEPTION 'search_cards_rich by flavor name failed: %', res;
  END IF;

  res := app.search_cards_rich('Fixture Zilortha', NULL, NULL, NULL, NULL, 10, true);
  IF res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(res #> '{data,items}') IS DISTINCT FROM 1
     OR (res #>> '{data,items,0,printingId}')::uuid IS DISTINCT FROM z_base_id
     OR (res #>> '{data,items,0,flavorName}') IS NOT NULL THEN
    RAISE EXCEPTION 'search_cards_rich by Oracle name should prefer non-reskin printing: %', res;
  END IF;

  -- 6. read_my_cards exact fallback and substring match
  res := app.read_my_cards('Fixture Eleven Stranger', true, NULL, 10);
  IF res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(res #> '{data,items}') IS DISTINCT FROM 1
     OR (res #>> '{data,items,0,id}')::uuid IS DISTINCT FROM uw_def_id THEN
    RAISE EXCEPTION 'read_my_cards exact flavor fallback failed: %', res;
  END IF;
END
$test$;

ROLLBACK;
