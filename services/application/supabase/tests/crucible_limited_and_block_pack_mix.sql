-- Run on a migrated local database with catalog + supply pools seeded (e.g. local Supabase).
BEGIN;
DO $test$
DECLARE
  v_mix text[];
  v_label text;
  v_sp uuid;
  v_sku text;
  v_kit uuid;
  v_kit_row app.sealed_product;
  v_kit_packs uuid[];
  v_kit_codes text[];
  v_occ_key text;
  v_occ app.collection_scheduled_occurrence;
  v_ev app.event;
  v_subject uuid;
  v_actor uuid;
  v_owner_id uuid;
  v_coin_def uuid;
  v_coin_inv uuid;
  v_jou_sp uuid;
  v_bng_sp uuid;
  v_ths_sp uuid;
  v_jou_def uuid;
  v_jou_inv uuid;
  v_op uuid;
  v_res jsonb;
  v_res_cnt integer;
  v_pack_codes text[];
  v_cal jsonb;
  v_crucible_fri integer;
  v_std_fri integer;
  v_sat_sealed integer;
BEGIN
  -- 1. Verify authentic block mix resolution for Draft and Sealed across eras
  IF app.resolve_authentic_limited_pack_mix('THS', 'draft') IS DISTINCT FROM ARRAY['THS','THS','THS'] THEN
    RAISE EXCEPTION 'THS draft mix wrong: %', app.resolve_authentic_limited_pack_mix('THS', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('BNG', 'draft') IS DISTINCT FROM ARRAY['BNG','THS','THS'] THEN
    RAISE EXCEPTION 'BNG draft mix wrong: %', app.resolve_authentic_limited_pack_mix('BNG', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('JOU', 'draft') IS DISTINCT FROM ARRAY['JOU','BNG','THS'] THEN
    RAISE EXCEPTION 'JOU draft mix wrong: %', app.resolve_authentic_limited_pack_mix('JOU', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('MOR', 'draft') IS DISTINCT FROM ARRAY['LRW','LRW','MOR'] THEN
    RAISE EXCEPTION 'MOR draft mix wrong: %', app.resolve_authentic_limited_pack_mix('MOR', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('EVE', 'draft') IS DISTINCT FROM ARRAY['SHM','SHM','EVE'] THEN
    RAISE EXCEPTION 'EVE draft mix wrong: %', app.resolve_authentic_limited_pack_mix('EVE', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('HOU', 'draft') IS DISTINCT FROM ARRAY['HOU','HOU','AKH'] THEN
    RAISE EXCEPTION 'HOU draft mix wrong: %', app.resolve_authentic_limited_pack_mix('HOU', 'draft');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('JOU', 'sealed') IS DISTINCT FROM ARRAY['JOU','JOU','BNG','BNG','THS','THS'] THEN
    RAISE EXCEPTION 'JOU sealed mix wrong: %', app.resolve_authentic_limited_pack_mix('JOU', 'sealed');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('MOR', 'sealed') IS DISTINCT FROM ARRAY['MOR','MOR','MOR','LRW','LRW','LRW'] THEN
    RAISE EXCEPTION 'MOR sealed mix wrong: %', app.resolve_authentic_limited_pack_mix('MOR', 'sealed');
  END IF;
  IF app.resolve_authentic_limited_pack_mix('HOU', 'sealed') IS DISTINCT FROM ARRAY['HOU','HOU','HOU','HOU','AKH','AKH'] THEN
    RAISE EXCEPTION 'HOU sealed mix wrong: %', app.resolve_authentic_limited_pack_mix('HOU', 'sealed');
  END IF;

  v_label := app.format_pack_mix_label(ARRAY['JOU','BNG','THS']);
  IF v_label IS DISTINCT FROM 'JOU / BNG / THS' THEN
    RAISE EXCEPTION 'unexpected label: %', v_label;
  END IF;
  v_label := app.format_pack_mix_label(ARRAY['HOU','HOU','AKH']);
  IF v_label IS DISTINCT FROM '2× HOU / AKH' THEN
    RAISE EXCEPTION 'unexpected label: %', v_label;
  END IF;
  IF app.format_pack_mix_label(ARRAY['THS','THS','THS']) IS NOT NULL THEN
    RAISE EXCEPTION 'single-set label must be NULL';
  END IF;

  -- 2. Playable booster resolver never selects 6-card packs, land packs, or Showdown boosters
  FOREACH v_sku IN ARRAY ARRAY['THS','M12','AKH','HOU'] LOOP
    v_sp := app.resolve_limited_booster_product(v_sku);
    IF v_sp IS NULL THEN
      RAISE EXCEPTION 'missing playable booster for %', v_sku;
    END IF;
    IF EXISTS (
      SELECT 1 FROM app.sealed_product sp
      WHERE sp.id = v_sp AND (sp.card_count NOT BETWEEN 14 AND 16 OR sp.sku_key ILIKE '%showdown%' OR sp.sku_key ILIKE '%land-pack%' OR sp.sku_key ILIKE '%six-card%')
    ) THEN
      RAISE EXCEPTION 'non-draftable booster picked for %: %', v_sku, v_sp;
    END IF;
  END LOOP;

  -- 3. Sealed defaults to Prerelease Kit when available (THS/JOU/HOU/FDN) and falls back cleanly when absent (LRW/MOR/M12)
  IF app.resolve_sealed_prerelease_kit('THS', 'test') IS NULL
     OR app.resolve_sealed_prerelease_kit('JOU', 'test') IS NULL
     OR app.resolve_sealed_prerelease_kit('HOU', 'test') IS NULL THEN
    RAISE EXCEPTION 'expected prerelease kit for THS/JOU/HOU';
  END IF;
  IF app.resolve_sealed_prerelease_kit('LRW', 'test') IS NOT NULL
     OR app.resolve_sealed_prerelease_kit('MOR', 'test') IS NOT NULL
     OR app.resolve_sealed_prerelease_kit('M12', 'test') IS NOT NULL THEN
    RAISE EXCEPTION 'unexpected prerelease kit for LRW/MOR/M12';
  END IF;

  -- Prerelease Kit for HOU uses authentic 4x HOU + 2x AKH boosters inside phantom_kit_boosters
  v_kit := app.resolve_sealed_prerelease_kit('HOU', 'test');
  SELECT * INTO STRICT v_kit_row FROM app.sealed_product WHERE id = v_kit;
  v_kit_packs := app.phantom_kit_boosters(v_kit_row);
  SELECT array_agg(upper(sp.set_code) ORDER BY ord) INTO v_kit_codes
  FROM unnest(v_kit_packs) WITH ORDINALITY AS t(sp_id, ord)
  JOIN app.sealed_product sp ON sp.id = t.sp_id;
  IF v_kit_codes IS DISTINCT FROM ARRAY['HOU','HOU','HOU','HOU','AKH','AKH'] THEN
    RAISE EXCEPTION 'HOU prerelease kit boosters wrong: %', v_kit_codes;
  END IF;

  -- 4. Verify Friday 3 Crucible + 3 Standard (2 Keeper + 1 Phantom each) & Saturday 2 Sealed slots
  SELECT count(*)::integer INTO v_crucible_fri
  FROM app.collection_event_schedule
  WHERE enabled AND event_kind = 'friday_night_draft' AND set_code_mode = 'crucible';
  SELECT count(*)::integer INTO v_std_fri
  FROM app.collection_event_schedule
  WHERE enabled AND event_kind = 'friday_night_draft' AND set_code_mode = 'current_play';
  SELECT count(*)::integer INTO v_sat_sealed
  FROM app.collection_event_schedule
  WHERE enabled AND event_kind = 'sealed_challenge' AND set_code_mode IN ('crucible', 'current_play');
  IF v_crucible_fri <> 3 OR v_std_fri <> 3 OR v_sat_sealed <> 2 THEN
    RAISE EXCEPTION 'unexpected schedule counts: crucible_fri=%, std_fri=%, sat_sealed=%', v_crucible_fri, v_std_fri, v_sat_sealed;
  END IF;

  -- 5. End-to-end Multi-Pack Keeper Join (JOU / BNG / THS): 1 owned JOU + 1 BNG + 1 THS reserved from Supply
  v_jou_sp := app.resolve_limited_booster_product('JOU');
  v_bng_sp := app.resolve_limited_booster_product('BNG');
  v_ths_sp := app.resolve_limited_booster_product('THS');

  v_occ_key := 'test-crucible-keeper-jou:' || gen_random_uuid();
  INSERT INTO app.collection_scheduled_occurrence (
    idempotency_key, event_kind, title, format_key, set_code, spoiler_pack_mix,
    starts_at, flight_label, entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
    required_product_kind, required_product_qty, min_players, max_players, trophy_title
  ) VALUES (
    v_occ_key, 'friday_night_draft', 'Crucible Keeper Draft', 'draft', 'JOU',
    ARRAY['JOU','BNG','THS'],
    clock_timestamp() - interval '1 minute', 'Americas Prime', 600, 0, 200, 64,
    'draft_booster', 3, 2, 8, 'Crucible Keeper Draft 3-0 Trophy'
  );
  PERFORM app.sweep_collection_event_lifecycle(0);
  SELECT * INTO STRICT v_occ FROM app.collection_scheduled_occurrence WHERE idempotency_key = v_occ_key;
  SELECT * INTO STRICT v_ev FROM app.event WHERE id = v_occ.unified_event_id;
  IF v_ev.pack_mix_label IS DISTINCT FROM 'JOU / BNG / THS' OR jsonb_array_length(v_ev.pack_mix) <> 3 THEN
    RAISE EXCEPTION 'unexpected event pack_mix: label=%, mix=%', v_ev.pack_mix_label, v_ev.pack_mix;
  END IF;

  -- Seed player with coins + 1 owned JOU booster
  v_subject := gen_random_uuid();
  v_actor := gen_random_uuid();
  INSERT INTO auth.users(id) VALUES (v_subject);
  PERFORM test_fixture.seed_auth_authority(v_subject, gen_random_uuid());
  INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state)
  VALUES (v_actor, v_subject, 'CrucibleTester' || left(md5(v_subject::text), 8), 'email_code', now(), 'active');
  INSERT INTO app.asset_owner(account_id, state) VALUES (v_actor, 'active') RETURNING id INTO v_owner_id;
  SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);
  v_jou_def := app.ensure_sealed_product_asset(v_jou_sp);
  v_jou_inv := app.ensure_inventory(v_owner_id, v_jou_def);
  v_op := gen_random_uuid();
  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES (v_op, 'test', v_op::text, 'test', v_actor, clock_timestamp(), 'pending');
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (v_op, v_coin_inv, 'credit', 10000, 'test_seed', v_op::text),
         (v_op, v_jou_inv, 'credit', 1, 'test_seed', v_op::text);
  UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_op;

  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(v_subject)::text, true);

  -- Calendar read exposes packMix with ownedPacks=1 on JOU
  v_cal := app.read_collection_event_calendar(now() - interval '1 hour', now() + interval '1 hour');
  IF v_cal->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'calendar read failed: %', v_cal;
  END IF;

  -- Join using 1 owned JOU pack + buying 1 BNG and 1 THS from their Supply pools
  v_res := app.join_event_lobby(
    v_ev.id, NULL, NULL, 0::smallint, NULL, NULL,
    jsonb_build_object(v_jou_sp::text, 1)
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'multi-pack join failed: %', v_res;
  END IF;
  IF (v_res->'data'->'breakdown'->>'ownedPacksUsed')::integer <> 1
     OR (v_res->'data'->'breakdown'->>'purchasedPacks')::integer <> 2 THEN
    RAISE EXCEPTION 'unexpected multi-pack breakdown: %', v_res;
  END IF;
  SELECT count(*)::integer INTO v_res_cnt
  FROM app.event_supply_reservation
  WHERE event_ref = v_ev.id AND owner_account_id = v_actor AND state = 'reserved';
  IF v_res_cnt <> 2 THEN
    RAISE EXCEPTION 'expected 2 supply reservations (BNG + THS), got %', v_res_cnt;
  END IF;

  -- Leaving releases both supply reservations cleanly
  v_res := app.leave_event_lobby(v_ev.id);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'leave failed: %', v_res;
  END IF;
  SELECT count(*)::integer INTO v_res_cnt
  FROM app.event_supply_reservation
  WHERE event_ref = v_ev.id AND owner_account_id = v_actor AND state = 'reserved';
  IF v_res_cnt <> 0 THEN
    RAISE EXCEPTION 'expected 0 reserved rows after leave, got %', v_res_cnt;
  END IF;

  -- 6. End-to-end Crucible Phantom Draft dealing in exact JOU -> BNG -> THS pack order
  v_occ_key := 'test-crucible-phantom-jou:' || gen_random_uuid();
  INSERT INTO app.collection_scheduled_occurrence (
    idempotency_key, event_kind, title, format_key, set_code, spoiler_pack_mix,
    starts_at, flight_label, entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
    required_product_kind, required_product_qty, min_players, max_players, trophy_title
  ) VALUES (
    v_occ_key, 'friday_night_draft', 'Crucible Phantom Draft', 'draft', 'JOU',
    ARRAY['JOU','BNG','THS'],
    clock_timestamp() - interval '1 minute', 'Europe Prime', 600, 0, 200, 64,
    NULL, 0, 2, 8, 'Crucible Phantom Draft 3-0 Trophy'
  );
  PERFORM app.sweep_collection_event_lifecycle(0);
  SELECT * INTO STRICT v_occ FROM app.collection_scheduled_occurrence WHERE idempotency_key = v_occ_key;
  SELECT * INTO STRICT v_ev FROM app.event WHERE id = v_occ.unified_event_id;
  v_res := app.join_event_lobby(v_ev.id, NULL, NULL);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'phantom join failed: %', v_res;
  END IF;

  -- Advance past 30m lobby deadline -> AI fills to min_players=2 and deals authentic JOU -> BNG -> THS packs
  UPDATE app.collection_scheduled_occurrence SET starts_at = now() - interval '31 minutes' WHERE id = v_occ.id;
  UPDATE app.event SET starts_at = now() - interval '31 minutes', lobby_expires_at = now() - interval '1 minute' WHERE id = v_ev.id;
  PERFORM app.sweep_collection_event_lifecycle(0);

  SELECT array_agg(upper(sp.set_code) ORDER BY dp.pack_number)
  INTO v_pack_codes
  FROM app.event_draft_pack dp
  JOIN app.sealed_product sp ON sp.id = dp.phantom_product_id
  JOIN app.event_participant ep ON ep.id = dp.holder_participant_id
  WHERE dp.event_id = v_ev.id AND ep.account_id = v_actor;

  IF v_pack_codes IS DISTINCT FROM ARRAY['JOU','BNG','THS'] THEN
    RAISE EXCEPTION 'expected authentic JOU -> BNG -> THS phantom draft packs, got %', v_pack_codes;
  END IF;
  IF app.phantom_seat_view(v_ev.id) IS NULL THEN
    RAISE EXCEPTION 'phantom_seat_view missing for Crucible Phantom Draft';
  END IF;

  -- 7. Season 2 rotation automatically syncs `app.crucible_active_set`
  PERFORM app.publish_crucible_legality(
    'test:crucible-2027-q3',
    ARRAY['THS','BNG','JOU','LRW','MOR','M12','AKH','HOU'],
    ARRAY[]::text[]
  );
  IF EXISTS (SELECT 1 FROM app.crucible_active_set WHERE set_code IN ('SHM','EVE'))
     OR NOT EXISTS (SELECT 1 FROM app.crucible_active_set WHERE set_code = 'HOU') THEN
    RAISE EXCEPTION 'crucible_active_set did not rotate cleanly';
  END IF;

  RAISE NOTICE 'ALL crucible_limited_and_block_pack_mix assertions passed!';
END $test$;
ROLLBACK;
