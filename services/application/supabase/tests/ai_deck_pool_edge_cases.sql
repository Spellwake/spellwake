-- Exhaustive SQL edge-case test suite for dynamic AI deck pool ingestion,
-- format legality, Commander brackets, reconciliation/pruning, selection,
-- and host-to-AI deck lending.
--
-- Run on any migrated database inside a rolled-back transaction:
--   psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f services/application/supabase/tests/ai_deck_pool_edge_cases.sql
BEGIN;

DO $test$
DECLARE
  v_set_id uuid;
  v_rev_id uuid;
  v_rev_newer_id uuid;
  v_restricted_id uuid;
  v_canlander_pts_rev1 uuid;
  v_canlander_pts_rev2 uuid;

  v_fmt_cmd uuid;
  v_fmt_modern uuid;
  v_fmt_vintage uuid;
  v_fmt_pdh uuid;
  v_fmt_oath uuid;
  v_fmt_tlr uuid;
  v_fmt_canlander uuid;

  -- Synthetic card definitions (isolated inside this transaction)
  d_basic_island uuid;
  d_basic_plains uuid;
  d_basic_snow_island uuid;
  d_exact uuid;
  d_exact_dfc uuid;
  d_dfc_only uuid;
  d_dfc_land_cmd uuid;
  d_pw_noncmd uuid;
  d_pw_teferi uuid;
  d_bg_only uuid;
  d_cmd_a uuid;
  d_cmd_b uuid;
  d_cmd_colorless uuid;
  d_cmd_ub uuid;
  d_cmd_uncommon_pdh uuid;
  d_cmd_rare_pdh uuid;
  d_oath_pw_u uuid;
  d_oath_sig_u uuid;
  d_oath_sig_r uuid;
  d_tlr_cmd uuid;
  d_tlr_mv4 uuid;
  d_tlr_mv_null uuid;
  d_relentless uuid;
  d_templar uuid;
  d_cid uuid;
  d_vintage_restricted uuid;
  d_cmd_restricted_only uuid;
  d_stage2_null uuid;
  d_stage2_flip uuid;
  d_gc_card uuid;
  d_mld_card uuid;
  d_canlander_pt_a uuid;
  d_canlander_pt_b uuid;
  d_common_filler uuid[] := '{}';
  d_filler_id uuid;

  v_res jsonb;
  v_sel jsonb;
  v_rec jsonb;
  v_pruned int;
  v_entry record;
  v_cards jsonb;
  v_i int;
BEGIN
  ---------------------------------------------------------------------------
  -- 1. Privilege, SECURITY DEFINER search_path, VOLATILE & Legacy Cleanup
  ---------------------------------------------------------------------------
  IF EXISTS (
    SELECT 1 FROM pg_proc p
    WHERE p.pronamespace = 'app'::regnamespace
      AND p.proname IN (
        'normalize_card_lookup_name',
        'ai_pool_bracket_rules',
        'import_ai_pool_deck',
        'import_ai_pool_deck_v2',
        'select_ai_pool_deck',
        'reconcile_ai_system_pool_legality',
        'prune_illegal_ai_system_pool_decks',
        'provision_event_backing_room'
      )
      AND (
        has_function_privilege('anon', p.oid, 'EXECUTE')
        OR has_function_privilege('authenticated', p.oid, 'EXECUTE')
        OR has_function_privilege('supabase_auth_admin', p.oid, 'EXECUTE')
        OR NOT has_function_privilege('service_role', p.oid, 'EXECUTE')
        OR (p.proname <> 'normalize_card_lookup_name' AND NOT p.prosecdef)
        OR NOT ('search_path=""' = ANY(p.proconfig))
      )
  ) THEN
    RAISE EXCEPTION 'T1 failed: AI pool RPC privileges or search_path drifted';
  END IF;

  IF EXISTS (
    SELECT 1 FROM pg_proc
    WHERE pronamespace = 'app'::regnamespace
      AND proname = 'select_ai_pool_deck'
      AND provolatile <> 'v'
  ) THEN
    RAISE EXCEPTION 'T1 failed: select_ai_pool_deck must be VOLATILE';
  END IF;

  IF EXISTS (
    SELECT 1 FROM pg_proc
    WHERE pronamespace = 'app'::regnamespace
      AND proname IN (
        'adopt_native_response_wait',
        'begin_commander_pilot_catalogue',
        'deliver_native_between_decision',
        'dispatch_validated_countdowns',
        'enqueue_private_eight_format_pilot_wake',
        'pause_native_host_exit',
        'read_native_countdown_work',
        'read_native_restore_original',
        'register_native_host_watch',
        'reserve_native_entropy_seed'
      )
  ) THEN
    RAISE EXCEPTION 'T1 failed: dropped legacy native function still exists';
  END IF;

  ---------------------------------------------------------------------------
  -- 2. Malformed JSONB cast safety (import_ai_pool_deck_v2 & select_ai_pool_deck)
  ---------------------------------------------------------------------------
  IF (app.import_ai_pool_deck_v2(NULL, NULL, NULL)->>'reason') IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: NULL candidate must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('[]'::jsonb, NULL, NULL)->>'reason') IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: array candidate must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"commander","sourceProvider":"edhrec_bracket","sourceDeckRef":"bad:1","name":"Bad","commanderBracket":"not-a-num","cards":[{"name":"Island","quantity":100,"section":"main"}]}'::jsonb, NULL, NULL)->>'reason')
     IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: non-numeric commanderBracket must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"commander","sourceProvider":"edhrec_bracket","sourceDeckRef":"bad:2","name":"Bad","commanderBracket":99,"cards":[{"name":"Island","quantity":100,"section":"main"}]}'::jsonb, NULL, NULL)->>'reason')
     IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: out-of-range commanderBracket must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"modern","sourceProvider":"mtgtop8","sourceDeckRef":"bad:3","name":"Bad","cards":[{"name":"Island","quantity":"sixty","section":"main"}]}'::jsonb, NULL, NULL)->>'reason')
     IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: non-numeric card quantity must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"modern","sourceProvider":"mtgtop8","sourceDeckRef":"bad:4","name":"Bad","cards":[{"name":"Island","quantity":-5,"section":"main"}]}'::jsonb, NULL, NULL)->>'reason')
     IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: negative card quantity must return invalid_payload';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"modern","sourceProvider":"mtgtop8","sourceDeckRef":"bad:5","name":"Bad","cards":"not-array"}'::jsonb, NULL, NULL)->>'reason')
     IS DISTINCT FROM 'invalid_payload' THEN
    RAISE EXCEPTION 'T2 failed: non-array cards must return invalid_payload';
  END IF;

  -- select_ai_pool_deck malformed inputs must never throw 22P02
  IF (app.select_ai_pool_deck('{"formatId":"not-a-uuid"}'::jsonb)->>'reason') IS DISTINCT FROM 'invalid_query' THEN
    RAISE EXCEPTION 'T2 failed: malformed formatId in select_ai_pool_deck';
  END IF;
  IF (app.select_ai_pool_deck('{"formatKey":"commander","targetBracket":"high"}'::jsonb)->>'reason') IS DISTINCT FROM 'invalid_query' THEN
    RAISE EXCEPTION 'T2 failed: malformed targetBracket in select_ai_pool_deck';
  END IF;
  IF (app.select_ai_pool_deck('{"formatKey":"commander","allowUniversesBeyond":"maybe"}'::jsonb)->>'reason') IS DISTINCT FROM 'invalid_query' THEN
    RAISE EXCEPTION 'T2 failed: malformed allowUniversesBeyond in select_ai_pool_deck';
  END IF;
  IF (app.select_ai_pool_deck('{"formatKey":"commander","excludeDeckIds":["not-a-uuid"]}'::jsonb)->>'reason') IS DISTINCT FROM 'invalid_query' THEN
    RAISE EXCEPTION 'T2 failed: malformed excludeDeckIds in select_ai_pool_deck';
  END IF;

  ---------------------------------------------------------------------------
  -- 3. Card name normalization & LIKE-escape safety
  ---------------------------------------------------------------------------
  IF app.normalize_card_lookup_name(E'Lim-D\u00fbl\u2019s Vault') <> 'lim-dul''s vault' THEN
    RAISE EXCEPTION 'T3 failed: diacritic + curly quote normalization mismatch: %', app.normalize_card_lookup_name(E'Lim-D\u00fbl\u2019s Vault');
  END IF;
  IF app.normalize_card_lookup_name('Fire/Ice') <> 'fire // ice'
     OR app.normalize_card_lookup_name('Fire / Ice') <> 'fire // ice' THEN
    RAISE EXCEPTION 'T3 failed: single-slash normalization mismatch';
  END IF;

  ---------------------------------------------------------------------------
  -- Seed isolated synthetic cards, set, legality revision, & manifests
  ---------------------------------------------------------------------------
  SELECT id INTO STRICT v_fmt_cmd FROM app.format WHERE key = 'commander';
  SELECT id INTO STRICT v_fmt_modern FROM app.format WHERE key = 'modern';
  SELECT id INTO STRICT v_fmt_vintage FROM app.format WHERE key = 'vintage';
  SELECT id INTO STRICT v_fmt_pdh FROM app.format WHERE key = 'paupercommander';
  SELECT id INTO STRICT v_fmt_oath FROM app.format WHERE key = 'oathbreaker';
  SELECT id INTO STRICT v_fmt_tlr FROM app.format WHERE key = 'tlr';
  SELECT id INTO STRICT v_fmt_canlander FROM app.format WHERE key = 'canadian-highlander';

  INSERT INTO app.card_set(external_set_ref, name, code, set_type, released_at)
  VALUES ('test:edge:set:' || gen_random_uuid()::text, 'Edge Case Test Set', 'EDG', 'expansion', '2026-01-01')
  RETURNING id INTO v_set_id;

  -- Fresh legality revision timestamped slightly ahead of existing rows so it is active for all formats in this tx.
  INSERT INTO app.legality_revision(source_ref, effective_at, imported_at)
  VALUES ('test:edge:rev1:' || gen_random_uuid()::text, clock_timestamp() - interval '10 seconds', clock_timestamp())
  RETURNING id INTO v_rev_id;

  -- Helper inserts for synthetic definitions + common/uncommon/rare printings
  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Basic Island', 'Basic Land — Island', 0, ARRAY['U'], true, true)
  RETURNING id INTO d_basic_island;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_basic_island, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Basic Plains', 'Basic Land — Plains', 0, ARRAY['W'], true, true)
  RETURNING id INTO d_basic_plains;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_basic_plains, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Snow Island', 'Basic Snow Land — Island', 0, ARRAY['U'], true, true)
  RETURNING id INTO d_basic_snow_island;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_basic_snow_island, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  -- Exact vs DFC front-face priority pair
  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Exact Probe', 'Instant', 1, ARRAY['U'], true, true)
  RETURNING id INTO d_exact;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_exact, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Exact Probe // Edge Back Face', 'Creature — Wizard', 3, ARRAY['R'], true, true)
  RETURNING id INTO d_exact_dfc;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_exact_dfc, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Dfc Front // Edge Dfc Back', 'Sorcery // Land', 2, ARRAY['U'], true, true)
  RETURNING id INTO d_dfc_only;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_dfc_only, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  -- Front-face Land // Back-face Legendary Creature (like Westvale Abbey)
  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Abbey // Edge Demon', 'Land // Legendary Creature — Demon', 0, ARRAY['U'], true, true)
  RETURNING id INTO d_dfc_land_cmd;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_dfc_land_cmd, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  -- Non-commander Planeswalker vs official Commander Planeswalker
  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Noncmd Jace', 'Legendary Planeswalker — Jace', 4, ARRAY['U'], true, true)
  RETURNING id INTO d_pw_noncmd;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_pw_noncmd, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'mythic', 'nonfoil');

  -- Use existing Teferi or insert synthetic if absent
  SELECT id INTO d_pw_teferi FROM app.card_definition
  WHERE app.normalize_card_lookup_name(name) = 'teferi, temporal archmage' LIMIT 1;
  IF d_pw_teferi IS NULL THEN
    INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
    VALUES ('test:edge:' || gen_random_uuid()::text, 'Teferi, Temporal Archmage', 'Legendary Planeswalker — Teferi', 6, ARRAY['U'], true, true)
    RETURNING id INTO d_pw_teferi;
    INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
    VALUES (d_pw_teferi, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'mythic', 'nonfoil');
  ELSE
    UPDATE app.card_definition SET stage2_playable = true WHERE id = d_pw_teferi;
  END IF;

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Background Enchantment', 'Legendary Enchantment — Background', 2, ARRAY['W'], true, true)
  RETURNING id INTO d_bg_only;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_bg_only, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'uncommon', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Commander Alpha', 'Legendary Creature — Wizard', 3, ARRAY['U'], true, true)
  RETURNING id INTO d_cmd_a;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_a, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Commander Beta', 'Legendary Creature — Knight', 3, ARRAY['W'], true, true)
  RETURNING id INTO d_cmd_b;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_b, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Colorless Titan', 'Legendary Artifact Creature — Construct', 4, ARRAY[]::text[], true, true)
  RETURNING id INTO d_cmd_colorless;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_colorless, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'mythic', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, ub_only_oracle, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge UB Hero', 'Legendary Creature — Human', 3, ARRAY['U'], true, true, true)
  RETURNING id INTO d_cmd_ub;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish, is_universes_beyond)
  VALUES (d_cmd_ub, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'mythic', 'nonfoil', true);

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge PDH Uncommon', 'Creature — Elf Druid', 3, ARRAY['U'], true, true)
  RETURNING id INTO d_cmd_uncommon_pdh;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_uncommon_pdh, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'uncommon', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge PDH Rare', 'Legendary Creature — Dragon', 5, ARRAY['U'], true, true)
  RETURNING id INTO d_cmd_rare_pdh;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_rare_pdh, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Oathbreaker Jace', 'Legendary Planeswalker — Jace', 3, ARRAY['U'], true, true)
  RETURNING id INTO d_oath_pw_u;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_oath_pw_u, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'mythic', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Blue Sig Spell', 'Instant', 1, ARRAY['U'], true, true)
  RETURNING id INTO d_oath_sig_u;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_oath_sig_u, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Red Sig Spell', 'Sorcery', 1, ARRAY['R'], true, true)
  RETURNING id INTO d_oath_sig_r;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_oath_sig_r, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Tiny Commander', 'Legendary Creature — Fox', 2, ARRAY['W'], true, true)
  RETURNING id INTO d_tlr_cmd;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_tlr_cmd, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge MV4 Card', 'Sorcery', 4, ARRAY['W'], true, true)
  RETURNING id INTO d_tlr_mv4;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_tlr_mv4, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge MV Null Card', 'Instant', NULL, ARRAY['W'], true, true)
  RETURNING id INTO d_tlr_mv_null;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_tlr_mv_null, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  SELECT id INTO d_templar FROM app.card_definition WHERE app.normalize_card_lookup_name(name) = 'templar knight' LIMIT 1;
  IF d_templar IS NULL THEN
    INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
    VALUES ('test:edge:' || gen_random_uuid()::text, 'Templar Knight', 'Creature — Human Knight', 2, ARRAY['W'], true, true)
    RETURNING id INTO d_templar;
    INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
    VALUES (d_templar, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'uncommon', 'nonfoil');
  ELSE
    UPDATE app.card_definition SET stage2_playable = true WHERE id = d_templar;
  END IF;

  SELECT id INTO d_cid FROM app.card_definition WHERE app.normalize_card_lookup_name(name) = 'cid, timeless artificer' LIMIT 1;
  IF d_cid IS NULL THEN
    INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
    VALUES ('test:edge:' || gen_random_uuid()::text, 'Cid, Timeless Artificer', 'Legendary Creature — Human Artificer', 4, ARRAY['W','U'], true, true)
    RETURNING id INTO d_cid;
    INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
    VALUES (d_cid, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'uncommon', 'nonfoil');
  ELSE
    UPDATE app.card_definition SET stage2_playable = true WHERE id = d_cid;
  END IF;

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Vintage Restricted', 'Artifact', 0, ARRAY[]::text[], true, true)
  RETURNING id INTO d_vintage_restricted;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_vintage_restricted, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Cmd Restricted Only', 'Legendary Creature — Human', 2, ARRAY['U'], true, true)
  RETURNING id INTO d_cmd_restricted_only;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_cmd_restricted_only, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Stage2 Null', 'Instant', 1, ARRAY['U'], true, NULL)
  RETURNING id INTO d_stage2_null;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_stage2_null, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Stage2 Flippable', 'Instant', 1, ARRAY['U'], true, true)
  RETURNING id INTO d_stage2_flip;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_stage2_flip, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'common', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, is_game_changer, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge Game Changer', 'Instant', 2, ARRAY['U'], true, true, true)
  RETURNING id INTO d_gc_card;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_gc_card, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge MLD Spell', 'Sorcery', 4, ARRAY['W'], true, true)
  RETURNING id INTO d_mld_card;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_mld_card, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge CanLander Power A', 'Artifact', 0, ARRAY[]::text[], true, true)
  RETURNING id INTO d_canlander_pt_a;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_canlander_pt_a, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
  VALUES ('test:edge:' || gen_random_uuid()::text, 'Edge CanLander Power B', 'Instant', 1, ARRAY['U'], true, true)
  RETURNING id INTO d_canlander_pt_b;
  INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (d_canlander_pt_b, v_set_id, 'test:edge:p:' || gen_random_uuid()::text, 'rare', 'nonfoil');

  -- 100 colorless common fillers (MV 1) so singleton 100-card decks need zero real catalog dependency
  FOR v_i IN 1..100 LOOP
    INSERT INTO app.card_definition(oracle_ref, name, type_line, mana_value, color_identity, stage1_parsed, stage2_playable)
    VALUES ('test:edge:f:' || v_i || ':' || gen_random_uuid()::text, 'Edge Filler ' || lpad(v_i::text, 3, '0'), 'Artifact', 1, ARRAY[]::text[], true, true)
    RETURNING id INTO d_filler_id;
    INSERT INTO app.printing(definition_id, set_id, external_printing_ref, rarity, finish)
    VALUES (d_filler_id, v_set_id, 'test:edge:fp:' || gen_random_uuid()::text, 'common', 'nonfoil');
    d_common_filler := array_append(d_common_filler, d_filler_id);
  END LOOP;

  -- Register legalities across all tested formats for v_rev_id
  INSERT INTO app.card_legality(definition_id, format_id, legality_revision_id, status)
  SELECT def_id, fmt_id, v_rev_id, 'legal'
  FROM unnest(ARRAY[
    d_basic_island, d_basic_plains, d_basic_snow_island, d_exact, d_exact_dfc, d_dfc_only,
    d_dfc_land_cmd, d_pw_noncmd, d_pw_teferi, d_bg_only, d_cmd_a, d_cmd_b, d_cmd_colorless,
    d_cmd_ub, d_cmd_uncommon_pdh, d_cmd_rare_pdh, d_oath_pw_u, d_oath_sig_u, d_oath_sig_r,
    d_tlr_cmd, d_tlr_mv4, d_tlr_mv_null, d_templar, d_cid, d_stage2_null, d_stage2_flip, d_gc_card,
    d_mld_card, d_canlander_pt_a, d_canlander_pt_b
  ] || d_common_filler) AS def_id
  CROSS JOIN unnest(ARRAY[v_fmt_cmd, v_fmt_modern, v_fmt_vintage, v_fmt_pdh, v_fmt_oath, v_fmt_tlr]) AS fmt_id;

  -- Special statuses: Vintage restricted card & Commander-restricted-only card
  INSERT INTO app.card_legality(definition_id, format_id, legality_revision_id, status)
  VALUES
    (d_vintage_restricted, v_fmt_vintage, v_rev_id, 'restricted'),
    (d_cmd_restricted_only, v_fmt_cmd, v_rev_id, 'restricted');

  -- Trailing backslash must never trigger LIKE error 22025
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'modern',
    'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:backslash',
    'name', 'Backslash Probe',
    'cards', jsonb_build_array(jsonb_build_object('name', E'Broken\\', 'quantity', 60, 'section', 'main'))
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'unresolved_cards' THEN
    RAISE EXCEPTION 'T3 failed: trailing backslash must return unresolved_cards, got %', v_res;
  END IF;

  -- Publish synthetic Commander bracket manifest marking Edge MLD Spell as MLD
  INSERT INTO app.commander_bracket_manifest(
    source_digest, mld_card_names, extra_turn_card_names, nonland_tutor_card_names, two_card_combos, game_changer_count
  ) VALUES (
    'sha256:' || repeat('e', 64),
    ARRAY['edge mld spell'],
    ARRAY[]::text[],
    ARRAY[]::text[],
    '[]'::jsonb,
    1
  );

  ---------------------------------------------------------------------------
  -- 3b. Exact name beats DFC front-face & DFC front-face fallback works
  ---------------------------------------------------------------------------
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'modern',
    'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:exact-vs-dfc',
    'name', 'Exact vs DFC',
    'tier', 'competitive',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Exact Probe', 'quantity', 4, 'section', 'main'),
      jsonb_build_object('name', 'Edge Dfc Front', 'quantity', 4, 'section', 'main'),
      jsonb_build_object('name', 'Edge Snow Island', 'quantity', 52, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T3b failed: exact + DFC front-face deck rejected: %', v_res;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM app.deck_entry
    WHERE revision_id = (v_res->>'deckRevisionId')::uuid AND definition_id = d_exact
  ) OR EXISTS (
    SELECT 1 FROM app.deck_entry
    WHERE revision_id = (v_res->>'deckRevisionId')::uuid AND definition_id = d_exact_dfc
  ) THEN
    RAISE EXCEPTION 'T3b failed: exact match did not win over DFC front-face';
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM app.deck_entry
    WHERE revision_id = (v_res->>'deckRevisionId')::uuid AND definition_id = d_dfc_only
  ) THEN
    RAISE EXCEPTION 'T3b failed: DFC front-face lookup failed';
  END IF;

  ---------------------------------------------------------------------------
  -- 4. Commander & Partner / Background / Planeswalker / DFC Front-Face Rules
  ---------------------------------------------------------------------------
  -- 4a. Reject Land // Legendary Creature front-face DFC as commander
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:dfc-land-cmd', 'name', 'Bad DFC Cmd', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Abbey // Edge Demon', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'invalid_commander' THEN
    RAISE EXCEPTION 'T4a failed: Land // Legendary Creature must fail invalid_commander, got %', v_res;
  END IF;

  -- 4b. Reject non-commander Planeswalker
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:pw-noncmd', 'name', 'Bad PW Cmd', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Noncmd Jace', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'invalid_commander' THEN
    RAISE EXCEPTION 'T4b failed: non-commander Planeswalker must fail invalid_commander, got %', v_res;
  END IF;

  -- 4c. Accept official Commander Planeswalker (Teferi, Temporal Archmage)
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:pw-teferi', 'name', 'Teferi Cmd', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Teferi, Temporal Archmage', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T4c failed: Teferi, Temporal Archmage must be accepted, got %', v_res;
  END IF;

  -- 4d. Reject solo Background and double Background
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:solo-bg', 'name', 'Solo BG', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Background Enchantment', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'invalid_commander' THEN
    RAISE EXCEPTION 'T4d failed: solo Background must fail invalid_commander, got %', v_res;
  END IF;

  -- 4e. Accept Creature + Background pair
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:cmd-bg', 'name', 'Cmd + BG', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Alpha', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Background Enchantment', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 50, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 48, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T4e failed: Creature + Background must be accepted, got %', v_res;
  END IF;

  -- 4f. Reject 2x same commander (normal -> copy_limit_violation; Cid -> invalid_commander)
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:2x-cmd', 'name', '2x Same Cmd', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Alpha', 'quantity', 2, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 98, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'copy_limit_violation' THEN
    RAISE EXCEPTION 'T4f failed: qty=2 normal commander must fail copy_limit_violation, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:2x-cid-cmd', 'name', '2x Cid Cmd', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Cid, Timeless Artificer', 'quantity', 2, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 98, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'invalid_commander' THEN
    RAISE EXCEPTION 'T4f failed: qty=2 Cid commander must fail invalid_commander, got %', v_res;
  END IF;

  -- 4g. Accept 2-commander Partner pair & verify commander_names + color_identity
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:partner-pair', 'name', 'Partner Pair', 'commanderBracket', 5,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Alpha', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Commander Beta', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 50, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 48, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T4g failed: Partner pair must be accepted, got %', v_res;
  END IF;
  SELECT * INTO v_entry FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid;
  IF cardinality(v_entry.commander_names) <> 2 OR NOT (v_entry.color_identity @> ARRAY['U','W']) THEN
    RAISE EXCEPTION 'T4g failed: partner metadata incomplete: % / %', v_entry.commander_names, v_entry.color_identity;
  END IF;

  ---------------------------------------------------------------------------
  -- 5. Copy-limit exceptions (Templar Knight), Vintage restricted, Commander restricted
  ---------------------------------------------------------------------------
  -- 5a. Templar Knight >4 copies allowed
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'modern', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:templar', 'name', 'Templar Stack',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Templar Knight', 'quantity', 20, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 40, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T5a failed: Templar Knight >4 copies must be allowed, got %', v_res;
  END IF;

  -- 5b. Vintage restricted: 2 copies rejected, 1 copy accepted
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'vintage', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:vintage-2x-rest', 'name', '2x Restricted',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Vintage Restricted', 'quantity', 2, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 58, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'copy_limit_violation' THEN
    RAISE EXCEPTION 'T5b failed: 2x Vintage restricted must fail copy_limit_violation, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'vintage', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:vintage-1x-rest', 'name', '1x Restricted',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Vintage Restricted', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 59, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T5b failed: 1x Vintage restricted must succeed, got %', v_res;
  END IF;

  -- 5c. Commander restricted status is commander-only (rejected in main)
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:cmd-rest-main', 'name', 'Restricted In Main', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Alpha', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Cmd Restricted Only', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 98, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF (v_res->>'reason') IS DISTINCT FROM 'illegal_cards' THEN
    RAISE EXCEPTION 'T5c failed: restricted card in Commander main must fail illegal_cards, got %', v_res;
  END IF;

  ---------------------------------------------------------------------------
  -- 6. PDH, Oathbreaker, Tiny Leaders Reborn, & Canadian Highlander
  ---------------------------------------------------------------------------
  -- 6a. Pauper Commander: reject Rare commander, accept Uncommon commander + common 99
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'paupercommander', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:pdh-rare', 'name', 'PDH Rare Cmd',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge PDH Rare', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'invalid_commander' THEN
    RAISE EXCEPTION 'T6a failed: Rare PDH commander must fail invalid_commander, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'paupercommander', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:pdh-ok', 'name', 'PDH Uncommon Cmd',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge PDH Uncommon', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T6a failed: valid PDH deck must be admitted, got %', v_res;
  END IF;

  -- 6b. Oathbreaker: Signature Spell outside PW color identity must fail; matching must pass
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'oathbreaker', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:oath-bad-ci', 'name', 'Oath Bad CI',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Oathbreaker Jace', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Red Sig Spell', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 58, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'color_identity_violation' THEN
    RAISE EXCEPTION 'T6b failed: off-color Signature Spell must fail color_identity_violation, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'oathbreaker', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:oath-ok', 'name', 'Oath Valid',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Oathbreaker Jace', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Blue Sig Spell', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 58, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T6b failed: valid Oathbreaker deck must be admitted, got %', v_res;
  END IF;

  -- 6c. Tiny Leaders Reborn: reject MV=4, reject MV IS NULL, accept MV<=3 (50 + 10 sb)
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'tlr', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:tlr-mv4', 'name', 'TLR MV4',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Tiny Commander', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge MV4 Card', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 48, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'tlr_mana_value_exceeded' THEN
    RAISE EXCEPTION 'T6c failed: TLR MV=4 must fail tlr_mana_value_exceeded, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'tlr', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:tlr-mvnull', 'name', 'TLR MV Null',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Tiny Commander', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge MV Null Card', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 48, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'tlr_mana_value_exceeded' THEN
    RAISE EXCEPTION 'T6c failed: TLR NULL mana_value must fail closed with tlr_mana_value_exceeded, got %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'tlr', 'sourceProvider', 'archidekt',
    'sourceDeckRef', 'test:edge:tlr-ok', 'name', 'TLR Valid',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Tiny Commander', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 49, 'section', 'main')
    )
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T6c failed: valid TLR deck must be admitted, got %', v_res;
  END IF;

  -- 6d. Canadian Highlander: points manifest enforcement & separate-revision pruning
  INSERT INTO app.legality_revision(source_ref, effective_at, imported_at)
  VALUES ('test:edge:canlander-pts-1:' || gen_random_uuid()::text, clock_timestamp() - interval '5 seconds', clock_timestamp())
  RETURNING id INTO v_canlander_pts_rev1;

  INSERT INTO app.format_card_points(format_id, legality_revision_id, definition_id, points)
  VALUES
    (v_fmt_canlander, v_canlander_pts_rev1, d_canlander_pt_a, 6),
    (v_fmt_canlander, v_canlander_pts_rev1, d_canlander_pt_b, 5);

  INSERT INTO app.canlander_points_sync_run(source_url, content_digest, entry_count, status, legality_revision_id, checked_at)
  VALUES ('https://test.local/canlander/v1', 'sha256:' || repeat('1', 64), 20, 'published', v_canlander_pts_rev1, clock_timestamp() - interval '5 seconds');

  -- 6 + 5 = 11 points > 10 -> rejected
  SELECT jsonb_agg(card_obj) INTO v_cards FROM (
    SELECT jsonb_build_object('name', 'Edge CanLander Power A', 'quantity', 1, 'section', 'main') AS card_obj
    UNION ALL SELECT jsonb_build_object('name', 'Edge CanLander Power B', 'quantity', 1, 'section', 'main')
    UNION ALL SELECT jsonb_build_object('name', 'Edge Filler ' || lpad(g::text, 3, '0'), 'quantity', 1, 'section', 'main') FROM generate_series(1, 98) g
  ) s;
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'canadian-highlander', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:canlander-11pts', 'name', 'CanLander 11pts', 'cards', v_cards
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'canlander_points_exceeded' THEN
    RAISE EXCEPTION 'T6d failed: 11-point CanLander deck must fail canlander_points_exceeded, got %', v_res;
  END IF;

  -- 6 points <= 10 -> admitted with points_total = 6
  SELECT jsonb_agg(card_obj) INTO v_cards FROM (
    SELECT jsonb_build_object('name', 'Edge CanLander Power A', 'quantity', 1, 'section', 'main') AS card_obj
    UNION ALL SELECT jsonb_build_object('name', 'Edge Filler ' || lpad(g::text, 3, '0'), 'quantity', 1, 'section', 'main') FROM generate_series(1, 99) g
  ) s;
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'canadian-highlander', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:canlander-6pts', 'name', 'CanLander 6pts', 'cards', v_cards
  ), NULL, NULL);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T6d failed: 6-point CanLander deck must be admitted, got %', v_res;
  END IF;
  SELECT * INTO v_entry FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid;
  IF v_entry.points_total <> 6 THEN
    RAISE EXCEPTION 'T6d failed: expected points_total=6, got %', v_entry.points_total;
  END IF;

  -- The points publication is newer than Vintage legality. Only entries on
  -- the Vintage revision should count towards the CanLander watermark.
  v_rec := app.ai_pool_bracket_rules();
  IF v_rec->'canlanderPoints'->>'edge canlander power a' IS DISTINCT FROM '6'
     OR v_rec->'manifest'->>'sourceDigest' IS DISTINCT FROM 'sha256:' || repeat('e', 64) THEN
    RAISE EXCEPTION 'T6d failed: missing published points or bracket manifest';
  END IF;
  SELECT coalesce(sum((b->>'activeCount')::int), 0) INTO v_i
  FROM jsonb_array_elements(v_rec->'poolInventory') b
  WHERE b->>'formatKey' = 'canadian-highlander';
  UPDATE app.ai_system_pool_entry SET legality_revision_id = v_canlander_pts_rev1
  WHERE deck_id = v_entry.deck_id;
  IF v_i <> 1 + (
    SELECT coalesce(sum((b->>'activeCount')::int), 0)
    FROM jsonb_array_elements(app.ai_pool_bracket_rules()->'poolInventory') b
    WHERE b->>'formatKey' = 'canadian-highlander'
  ) THEN
    RAISE EXCEPTION 'T6d failed: inventory must exclude stale CanLander legality';
  END IF;
  UPDATE app.ai_system_pool_entry SET legality_revision_id = v_rev_id
  WHERE deck_id = v_entry.deck_id;

  -- Now publish a newer CanLander points revision assigning 6 + 5 = 11 points to cards in that deck, and prune!
  INSERT INTO app.legality_revision(source_ref, effective_at, imported_at)
  VALUES ('test:edge:canlander-pts-2:' || gen_random_uuid()::text, clock_timestamp(), clock_timestamp())
  RETURNING id INTO v_canlander_pts_rev2;
  INSERT INTO app.format_card_points(format_id, legality_revision_id, definition_id, points)
  VALUES
    (v_fmt_canlander, v_canlander_pts_rev2, d_canlander_pt_a, 6),
    (v_fmt_canlander, v_canlander_pts_rev2, d_common_filler[1], 5);
  INSERT INTO app.canlander_points_sync_run(source_url, content_digest, entry_count, status, legality_revision_id, checked_at)
  VALUES ('https://test.local/canlander/v2', 'sha256:' || repeat('2', 64), 20, 'published', v_canlander_pts_rev2, clock_timestamp());

  v_pruned := app.prune_illegal_ai_system_pool_decks(v_fmt_canlander, v_rev_id);
  IF v_pruned < 1 OR EXISTS (
    SELECT 1 FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid AND active
  ) THEN
    RAISE EXCEPTION 'T6d failed: CanLander deck was not pruned after points revision bump (pruned=%)', v_pruned;
  END IF;

  ---------------------------------------------------------------------------
  -- 7. Bracket Floor Enforcement, NULL stage2 Rejection, & Reconciliation
  ---------------------------------------------------------------------------
  -- 7a. Precon with MLD card forced to Bracket >= 4 and tier = 'competitive'
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'mtgjson_precon',
    'sourceDeckRef', 'test:edge:precon-mld', 'name', 'Precon With MLD',
    'tier', 'starter', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Beta', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge MLD Spell', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Plains', 'quantity', 98, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T7a failed: precon with MLD rejected: %', v_res;
  END IF;
  SELECT * INTO v_entry FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid;
  IF v_entry.commander_bracket <> 5 OR v_entry.tier <> 'competitive' THEN
    RAISE EXCEPTION 'T7a failed: MLD precon must clamp to B5 competitive, got B% %', v_entry.commander_bracket, v_entry.tier;
  END IF;

  -- 7b. Non-Commander card with stage2_playable IS NULL must be rejected fail-closed
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'modern', 'sourceProvider', 'mtgtop8',
    'sourceDeckRef', 'test:edge:stage2-null', 'name', 'Null Stage2',
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Stage2 Null', 'quantity', 4, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 56, 'section', 'main')
    )
  ), NULL, NULL);
  IF (v_res->>'reason') IS DISTINCT FROM 'unsupported_engine_cards' THEN
    RAISE EXCEPTION 'T7b failed: NULL stage2_playable must fail unsupported_engine_cards, got %', v_res;
  END IF;

  -- 7c. Reconciliation: stage2 flip clears stage2_verified, Game Changer re-brackets,
  --     and p_commander_legality keeps Commander decks pinned to active release revision
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'mtgjson_precon',
    'sourceDeckRef', 'test:edge:reconcile-cmd', 'name', 'Reconcile Target', 'archetypeTags', jsonb_build_array('edge-revision-probe'),
    'tier', 'starter', 'commanderBracket', 2,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge Commander Alpha', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Stage2 Flippable', 'quantity', 1, 'section', 'main'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 98, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T7c setup failed: %', v_res;
  END IF;

  -- Insert a newer Commander legality revision, then reconcile pinned to v_rev_id
  INSERT INTO app.legality_revision(source_ref, effective_at, imported_at)
  VALUES ('test:edge:rev-newer:' || gen_random_uuid()::text, clock_timestamp() + interval '1 millisecond', clock_timestamp())
  RETURNING id INTO v_rev_newer_id;
  INSERT INTO app.card_legality(definition_id, format_id, legality_revision_id, status)
  VALUES
    (d_cmd_a, v_fmt_cmd, v_rev_newer_id, 'legal'),
    (d_stage2_flip, v_fmt_cmd, v_rev_newer_id, 'legal'),
    (d_basic_island, v_fmt_cmd, v_rev_newer_id, 'legal');

  -- A different catalogue revision alone neither admits nor rejects the deck.
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_rev_newer_id, 'archetypeTag', 'edge-revision-probe'));
  IF v_sel->>'deckId' IS DISTINCT FROM v_res->>'deckId' THEN
    RAISE EXCEPTION 'T7c: compatible revision rejected %', v_sel;
  END IF;
  INSERT INTO app.legality_revision(source_ref, effective_at, imported_at)
  VALUES ('test:edge:restricted:' || gen_random_uuid()::text, clock_timestamp(), clock_timestamp())
  RETURNING id INTO v_restricted_id;
  INSERT INTO app.card_legality(definition_id, format_id, legality_revision_id, status)
  VALUES
    (d_cmd_a, v_fmt_cmd, v_restricted_id, 'legal'),
    (d_stage2_flip, v_fmt_cmd, v_restricted_id, 'legal'),
    (d_basic_island, v_fmt_cmd, v_restricted_id, 'restricted');
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_restricted_id, 'archetypeTag', 'edge-revision-probe'));
  IF v_sel->>'found' IS DISTINCT FROM 'false' THEN
    RAISE EXCEPTION 'T7c: restricted main deck accepted %', v_sel;
  END IF;
  -- Promote Edge Stage2 Flippable to Game Changer and verify reconciliation re-brackets to B3 competitive
  -- while staying pinned on v_rev_id
  UPDATE app.card_definition SET is_game_changer = true WHERE id = d_stage2_flip;
  v_rec := app.reconcile_ai_system_pool_legality(v_rev_id);
  SELECT * INTO v_entry FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid;
  IF NOT v_entry.active OR v_entry.legality_revision_id <> v_rev_id OR v_entry.commander_bracket < 3 OR v_entry.tier <> 'competitive' OR v_entry.game_changer_count <> 1 THEN
    RAISE EXCEPTION 'T7c failed: pinned commander reconciliation mismatch: active=% rev=% B% tier=% gc=%',
      v_entry.active, v_entry.legality_revision_id, v_entry.commander_bracket, v_entry.tier, v_entry.game_changer_count;
  END IF;

  -- Cards in separate decks cannot satisfy a combo. A matching pair in
  -- this deck must raise the floor exactly once, even with duplicate pairs.
  INSERT INTO app.commander_bracket_manifest(source_digest, two_card_combos)
  VALUES ('sha256:' || repeat('a', 64),
          '[{"cardA":"Edge Stage2 Flippable","cardB":"Edge Commander Beta","earlyGame":false}]');
  PERFORM app.reconcile_ai_system_pool_legality(v_rev_id);
  IF (SELECT commander_bracket FROM app.ai_system_pool_entry WHERE deck_id = v_entry.deck_id) IS DISTINCT FROM 3 THEN
    RAISE EXCEPTION 'T7c failed: combo matched across decks';
  END IF;
  INSERT INTO app.commander_bracket_manifest(source_digest, two_card_combos)
  VALUES ('sha256:' || repeat('b', 64),
          '[{"cardA":"Edge Stage2 Flippable","cardB":"EDGE COMMANDER ALPHA","earlyGame":false},
            {"cardA":"Edge Stage2 Flippable","cardB":"Edge Commander Alpha","earlyGame":true}]');
  PERFORM app.reconcile_ai_system_pool_legality(v_rev_id);
  IF NOT EXISTS (
    SELECT FROM app.ai_system_pool_entry
    WHERE deck_id = v_entry.deck_id AND commander_bracket = 4 AND game_changer_count = 1
  ) THEN
    RAISE EXCEPTION 'T7c failed: same-deck combo did not raise the floor to four';
  END IF;

  -- Now disable stage2_playable and verify active=false AND stage2_verified=false
  UPDATE app.card_definition SET stage2_playable = false WHERE id = d_stage2_flip;
  PERFORM app.reconcile_ai_system_pool_legality(v_rev_id);
  SELECT * INTO v_entry FROM app.ai_system_pool_entry WHERE deck_id = (v_res->>'deckId')::uuid;
  IF v_entry.active OR v_entry.stage2_verified THEN
    RAISE EXCEPTION 'T7c failed: stage2_playable=false must clear both active and stage2_verified';
  END IF;

  ---------------------------------------------------------------------------
  -- 8. select_ai_pool_deck edge cases (colorless [], UB filter, Collection tier,
  --    non-Commander exactBracket, Partner commander exclusion)
  ---------------------------------------------------------------------------
  -- Admit a colorless Commander deck and a UB Commander deck on v_rev_id
  SELECT jsonb_agg(card_obj) INTO v_cards FROM (
    SELECT jsonb_build_object('name', 'Edge Colorless Titan', 'quantity', 1, 'section', 'commander') AS card_obj
    UNION ALL SELECT jsonb_build_object('name', 'Edge Filler ' || lpad(g::text, 3, '0'), 'quantity', 1, 'section', 'main') FROM generate_series(1, 99) g
  ) s;
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:colorless-cmd', 'name', 'Colorless EDH',
    'tier', 'starter', 'commanderBracket', 2, 'archetypeTags', jsonb_build_array('edge-colorless-probe'),
    'cards', v_cards
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T8 setup colorless failed: %', v_res;
  END IF;

  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:ub-cmd', 'name', 'UB EDH',
    'tier', 'starter', 'commanderBracket', 2, 'archetypeTags', jsonb_build_array('edge-ub-probe'),
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Edge UB Hero', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T8 setup UB failed: %', v_res;
  END IF;

  -- 8a. colorIdentity: [] must strictly return ONLY colorless decks
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_rev_id,
    'colorIdentity', '[]'::jsonb, 'archetypeTag', 'edge-ub-probe'
  ));
  IF coalesce((v_sel->>'found')::boolean, false) THEN
    RAISE EXCEPTION 'T8a failed: colorIdentity:[] matched a Blue deck: %', v_sel;
  END IF;

  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_rev_id,
    'colorIdentity', '[]'::jsonb, 'archetypeTag', 'edge-colorless-probe'
  ));
  IF NOT coalesce((v_sel->>'found')::boolean, false) THEN
    RAISE EXCEPTION 'T8a failed: colorIdentity:[] failed to match colorless deck: %', v_sel;
  END IF;

  -- 8b. allowUniversesBeyond: false excludes UB deck
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_rev_id,
    'allowUniversesBeyond', false, 'archetypeTag', 'edge-ub-probe'
  ));
  IF coalesce((v_sel->>'found')::boolean, false) THEN
    RAISE EXCEPTION 'T8b failed: allowUniversesBeyond:false matched UB deck: %', v_sel;
  END IF;

  -- 8c. Collection playMode welcomeMilestonesActive enforces starter vs competitive
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'modern', 'legalityRevisionId', v_rev_id,
    'playMode', 'collection', 'welcomeMilestonesActive', true
  ));
  IF coalesce((v_sel->>'found')::boolean, false) AND (v_sel->>'tier') <> 'starter' THEN
    RAISE EXCEPTION 'T8c failed: collection welcome picked non-starter tier: %', v_sel;
  END IF;

  -- 8d. exactBracket:true on non-Commander format is ignored safely
  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'modern', 'legalityRevisionId', v_rev_id,
    'targetBracket', 3, 'exactBracket', true
  ));
  IF NOT coalesce((v_sel->>'found')::boolean, false) THEN
    RAISE EXCEPTION 'T8d failed: exactBracket:true broke non-Commander query: %', v_sel;
  END IF;

  -- 8e. Excluding ONE partner commander skips the partner deck when another B5 deck exists
  v_res := app.import_ai_pool_deck_v2(jsonb_build_object(
    'formatKey', 'commander', 'sourceProvider', 'edhrec_bracket',
    'sourceDeckRef', 'test:edge:teferi-b5', 'name', 'Teferi cEDH',
    'tier', 'competitive', 'commanderBracket', 5,
    'cards', jsonb_build_array(
      jsonb_build_object('name', 'Teferi, Temporal Archmage', 'quantity', 1, 'section', 'commander'),
      jsonb_build_object('name', 'Edge Basic Island', 'quantity', 99, 'section', 'main')
    )
  ), NULL, v_rev_id);
  IF NOT coalesce((v_res->>'admitted')::boolean, false) THEN
    RAISE EXCEPTION 'T8e setup failed: %', v_res;
  END IF;

  v_sel := app.select_ai_pool_deck(jsonb_build_object(
    'formatKey', 'commander', 'legalityRevisionId', v_rev_id,
    'targetBracket', 5, 'exactBracket', true,
    'excludeCommanderDefinitionIds', jsonb_build_array(d_cmd_b)
  ));
  IF NOT coalesce((v_sel->>'found')::boolean, false)
     OR v_sel->'commanderNames' @> to_jsonb('Edge Commander Alpha'::text) THEN
    RAISE EXCEPTION 'T8e failed: partner deck was not skipped when one partner was excluded: %', v_sel;
  END IF;

  RAISE NOTICE 'ALL AI DECK POOL EDGE-CASE ASSERTIONS PASSED';
END $test$;

ROLLBACK;
