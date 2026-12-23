-- Run inside the isolated test transaction with one selected printing.
DO $test$
DECLARE
  fixture record;
  selected jsonb;
  alternate_set text := left(md5(gen_random_uuid()::text), 12);
  another_ref text := gen_random_uuid()::text;
  marked jsonb := '{"borderColor":"black","watermarks":["izzet"],"isAcorn":false}';
  corrected jsonb := '{"borderColor":"silver","watermarks":[null],"isAcorn":true}';
  input jsonb;
  expected jsonb;
  snapshot jsonb;
  receipt jsonb;
  sample record;
BEGIN
  SELECT * INTO STRICT fixture FROM pg_temp.selected_printing_fixture;
  INSERT INTO app.card_set(external_set_ref, name, code)
    VALUES (gen_random_uuid()::text, 'Printing rules regression', alternate_set);
  SELECT jsonb_build_object('externalPrintingRef', p.external_printing_ref, 'finish', p.finish,
      'oracleRef', d.oracle_ref, 'setCode', coalesce(s.code, alternate_set),
      'imageRef', p.image_ref, 'rarity', p.rarity)
    INTO STRICT selected FROM app.printing p JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id WHERE p.id = fixture.printing_id;
  FOR sample IN SELECT * FROM (VALUES
      (1, jsonb_build_object('printingRules', marked), marked),
      (2, '{}'::jsonb, marked),
      (3, jsonb_build_object('printingRules', corrected, 'setCode', alternate_set), corrected),
      (4, jsonb_build_object('printingRules', NULL), NULL::jsonb),
      (5, '{}'::jsonb, NULL::jsonb),
      (6, jsonb_build_object('printingRules', marked), marked)
  ) AS cases(seq, changes, result) ORDER BY seq LOOP
    input := selected || sample.changes;
    expected := sample.result;
    receipt := app.upsert_dynamic_catalogue_cards('[]', jsonb_build_array(
      input, input, selected || jsonb_build_object('externalPrintingRef', another_ref, 'printingRules', corrected)
    ));
    IF receipt->'printingRulesVersion' IS DISTINCT FROM '1'::jsonb
       OR receipt->'printingsUpserted' IS DISTINCT FROM '2'::jsonb THEN
      RAISE EXCEPTION 'missing printing rules receipt';
    END IF;
    SELECT entry->'printing' INTO STRICT snapshot
      FROM jsonb_array_elements(app.native_deck_source(fixture.release_id, fixture.revision_id)) entry
      WHERE entry->'printing'->>'id' = fixture.printing_id::text LIMIT 1;
    IF snapshot->'rules' IS DISTINCT FROM expected THEN
      RAISE EXCEPTION 'selected printing rule mismatch at step %', sample.seq;
    END IF;
    IF NOT EXISTS (SELECT FROM app.printing WHERE external_printing_ref = another_ref AND printing_rules = corrected) THEN
      RAISE EXCEPTION 'same-oracle reprint overwritten';
    END IF;
  END LOOP;
  FOR input IN SELECT value FROM jsonb_array_elements(
      '[{"unexpected":true},{"isAcorn":"false"},{"watermarks":[42]},{"watermarks":[]},{"borderColor":false}]'
    ) LOOP
    BEGIN
      PERFORM app.upsert_dynamic_catalogue_cards('[]', jsonb_build_array(
        selected || jsonb_build_object('printingRules', marked || input)
      ));
      RAISE EXCEPTION 'malformed printing metadata accepted';
    EXCEPTION WHEN check_violation THEN NULL;
    END;
  END LOOP;
  IF NOT EXISTS (SELECT FROM app.printing WHERE id = fixture.printing_id AND printing_rules = marked) THEN
    RAISE EXCEPTION 'rejected metadata changed selected printing';
  END IF;
END;
$test$;
