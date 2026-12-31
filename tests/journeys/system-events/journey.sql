-- Full-System Black-Box Journey 2: System-Hosted Events, AI Limited Parity, Swiss Payout & Ops Pulse
-- Exercises real production RPCs across real Postgres roles (anon, authenticated, service_role, owner):
--   1. Exact 10-RPC GRANT matrix (anon/authenticated/service_role boundaries) + 13 real human accounts + Collection decks
--   2. sweep_collection_event_lifecycle Stage 1 opens 4 system-hosted occurrences (min 8, max 128, 1000-coin entry):
--      Event A (0 humans), Event B (10 humans: 6 ready / 4 unready), Event C (1 ready human), Event D (2 humans: 0 ready!)
--   3. sweep_collection_event_lifecycle Stage 2 at timer 0 + immediate idempotency replay:
--      - Event A -> canceled_zero_humans = true, 0 AI bots
--      - Event D -> 2 unready booted + both 1000-coin holds RELEASED (balance 14,500) -> canceled_zero_humans = true, 0 AI bots
--      - Event B -> 4 unready booted + 4 holds RELEASED (balance 14,500) + 6 holds CONSUMED (balance 13,500) + strictly 2 System Advanced AI bots
--      - Event C -> 1 hold CONSUMED (balance 13,500) + strictly 7 System Advanced AI bots (NEVER 127!)
--      - 2HG odd-human parity backfill (3 ready humans -> +1 bot = 4)
--   4. Full AI Draft parity: pick_and_burn (atomic missing/duplicate burn reject, pack rotation, auto-deckbuilding) &
--      two_pick (single-pick reject, illegal burn-in-two-pick reject, duplicate-id reject, 2-seat rotation & finish)
--   5. Full AI Sealed/Limited Deckbuilding: over-pool reject, <40 reject, valid 40-card build with drafted+added basics
--      (Mountain=19, Bear=20), work-queue removal, and duplicate-submit reject
--   6. Constructed Bo3 (printing_id=NULL, basics-injection reject, <60 reject, multiset reject, valid swap + post-conditions + stale rev)
--      & Limited Bo3 (forged non-basic reject, <40 reject, valid swap + post-conditions)
--   7. Real Swiss Round Advance (Event B R1 -> R2 -> Human 3-0 1st -> trophy + event completed) AND
--      AI-Finishes-1st Swiss Finalization (Event C: 4 R1 pairings, exact 13,500 -> 14,900 balance, rank 1 AI = 0 coins,
--      rank 2 human = 1,400 coins, app.event completed + active_commitment cleared + replay idempotency)
--   8. Daily Pulse attendance report (read_event_attendance_report(7)) exact summary, aiFilledEvents, and unfiredSlots

\set ON_ERROR_STOP on

DO $journey2$
DECLARE
  v_back uuid;
  v_sleeve uuid;
  v_dice uuid;
  v_fmt_std uuid;
  v_fmt_draft uuid;
  v_prof_duel uuid;
  v_prof_2hg uuid;
  v_set_id uuid;
  v_card_mtn uuid;
  v_card_isl uuid;
  v_card_bolt uuid;
  v_card_bear uuid;
  v_card_counter uuid;
  v_card_duress uuid;
  v_print_mtn uuid;
  v_print_isl uuid;
  v_print_bolt uuid;
  v_print_bear uuid;
  v_print_counter uuid;
  v_print_duress uuid;

  v_subs uuid[] := ARRAY[]::uuid[];
  v_sess uuid[] := ARRAY[]::uuid[];
  v_accts uuid[] := ARRAY[]::uuid[];
  v_claims text[] := ARRAY[]::text[];
  v_decks uuid[] := ARRAY[]::uuid[];
  v_revs uuid[] := ARRAY[]::uuid[];
  v_sub uuid;
  v_ses uuid;
  v_acc uuid;
  v_dk uuid;
  v_rv uuid;
  v_i integer;
  v_res jsonb;
  v_rpc_cnt integer;

  v_occ_a uuid;
  v_occ_b uuid;
  v_occ_c uuid;
  v_occ_d uuid;
  v_ev_a uuid;
  v_ev_b uuid;
  v_ev_c uuid;
  v_ev_d uuid;
  v_tourn_b uuid;
  v_tourn_c uuid;
  v_ev_2hg uuid;
  v_2hg_added integer;
  v_unready_held integer;
  v_unready_released integer;
  v_unready_consumed integer;
  v_ai_sys_deck uuid;
  v_ai_sys_rev uuid;

  -- Step 4 & 5: AI Draft + Limited Deckbuild
  v_ev_draft uuid;
  v_ev_two uuid;
  v_p_draft_h uuid;
  v_p_draft_ai uuid;
  v_p_two_ai1 uuid;
  v_p_two_ai2 uuid;
  v_pack1 uuid;
  v_pack_two uuid;
  v_di1 uuid;
  v_di2 uuid;
  v_di3 uuid;
  v_two1 uuid;
  v_two2 uuid;
  v_two3 uuid;
  v_work jsonb;
  v_pool_cnt integer;
  v_built_rev uuid;

  -- Step 6: Constructed & Limited Bo3 Sideboard
  v_legality_id uuid;
  v_m_const uuid;
  v_g_const uuid;
  v_s_const_ai uuid;
  v_d_const uuid;
  v_r_const uuid;
  v_dec_const uuid;
  v_new_const_rev uuid;
  v_m_lim uuid;
  v_g_lim uuid;
  v_s_lim_ai uuid;
  v_dec_lim uuid;
  v_new_lim_rev uuid;

  -- Step 7: Swiss round advance & finalization
  v_human_bal_before numeric;
  v_human_bal_after numeric;
  v_ai_payouts numeric;
  v_ai_trophies integer;
  v_human_trophies integer;

  -- Step 8: Daily Pulse Attendance Report
  v_report jsonb;
BEGIN
  -- -------------------------------------------------------------------------
  -- 1. Exact 10-RPC GRANT Matrix + 13 Real Human Accounts + Collection Decks
  -- -------------------------------------------------------------------------
  SELECT count(DISTINCT p.proname) INTO v_rpc_cnt
  FROM pg_catalog.pg_proc p
  JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
  WHERE n.nspname = 'app'
    AND p.proname IN (
      'sweep_collection_event_lifecycle',
      'backfill_system_event_advanced_ai',
      'advance_or_finalize_swiss_tournament',
      'read_event_attendance_report',
      'read_native_ai_draft_work',
      'submit_native_ai_draft_pick',
      'read_native_ai_deckbuild_work',
      'submit_native_ai_limited_deck',
      'read_native_ai_between_game_work',
      'submit_native_ai_between_game_reply'
    );
  IF v_rpc_cnt IS DISTINCT FROM 10 THEN
    RAISE EXCEPTION 'Expected all 10 audited backend RPCs to exist in app schema, found %', v_rpc_cnt;
  END IF;

  IF EXISTS (
    SELECT 1
    FROM pg_catalog.pg_proc p
    JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
    WHERE n.nspname = 'app'
      AND p.proname IN (
        'sweep_collection_event_lifecycle',
        'backfill_system_event_advanced_ai',
        'advance_or_finalize_swiss_tournament',
        'read_event_attendance_report',
        'read_native_ai_draft_work',
        'submit_native_ai_draft_pick',
        'read_native_ai_deckbuild_work',
        'submit_native_ai_limited_deck',
        'read_native_ai_between_game_work',
        'submit_native_ai_between_game_reply'
      )
      AND (
        has_function_privilege('anon', p.oid, 'EXECUTE')
        OR has_function_privilege('authenticated', p.oid, 'EXECUTE')
      )
  ) THEN
    RAISE EXCEPTION 'SECURITY: anon or authenticated has EXECUTE on a system-event or AI limited backend RPC!';
  END IF;

  -- Owner-only pg_cron RPCs must ALSO be revoked from service_role!
  IF EXISTS (
    SELECT 1
    FROM pg_catalog.pg_proc p
    JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
    WHERE n.nspname = 'app'
      AND p.proname IN ('sweep_collection_event_lifecycle', 'backfill_system_event_advanced_ai')
      AND has_function_privilege('service_role', p.oid, 'EXECUTE')
  ) THEN
    RAISE EXCEPTION 'SECURITY: service_role unexpectedly has EXECUTE on owner-only pg_cron RPC!';
  END IF;

  SELECT id INTO STRICT v_back FROM app.cosmetic WHERE kind = 'back' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_sleeve FROM app.cosmetic WHERE kind = 'sleeve' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_dice FROM app.cosmetic WHERE kind = 'dice' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_fmt_std FROM app.format WHERE key = 'standard' LIMIT 1;
  SELECT id INTO STRICT v_fmt_draft FROM app.format WHERE key = 'draft' LIMIT 1;
  SELECT id INTO STRICT v_prof_duel FROM app.table_profile_revision WHERE key = 'duel_1v1' AND engine_supported ORDER BY revision_ref DESC LIMIT 1;
  SELECT id INTO STRICT v_prof_2hg FROM app.table_profile_revision WHERE key = 'two_headed_giant' AND engine_supported ORDER BY revision_ref DESC LIMIT 1;

  INSERT INTO app.card_set (external_set_ref, code, name)
  VALUES ('journey2-set-ref', 'J2T', 'Journey 2 Test Set')
  ON CONFLICT (external_set_ref) DO UPDATE SET name = EXCLUDED.name
  RETURNING id INTO v_set_id;

  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-mountain', 'Mountain', 'Basic Land — Mountain', 0, '')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_mtn;
  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-island', 'Island', 'Basic Land — Island', 0, '')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_isl;
  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-bolt', 'Lightning Bolt', 'Instant', 1, '{R}')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_bolt;
  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-bear', 'Grizzly Bears', 'Creature — Bear', 2, '{1}{G}')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_bear;
  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-counter', 'Counterspell', 'Instant', 2, '{U}{U}')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_counter;
  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('j2-duress', 'Duress', 'Sorcery', 1, '{B}')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name RETURNING id INTO v_card_duress;

  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_mtn, v_set_id, 'j2-p-mtn', 'common', 'nonfoil') RETURNING id INTO v_print_mtn;
  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_isl, v_set_id, 'j2-p-isl', 'common', 'nonfoil') RETURNING id INTO v_print_isl;
  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_bolt, v_set_id, 'j2-p-bolt', 'uncommon', 'nonfoil') RETURNING id INTO v_print_bolt;
  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_bear, v_set_id, 'j2-p-bear', 'common', 'nonfoil') RETURNING id INTO v_print_bear;
  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_counter, v_set_id, 'j2-p-counter', 'uncommon', 'nonfoil') RETURNING id INTO v_print_counter;
  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_duress, v_set_id, 'j2-p-duress', 'common', 'nonfoil') RETURNING id INTO v_print_duress;

  INSERT INTO app.deck (source_kind, account_id, system_pool_ref, source_manifest_ref, mode, format_id, name, back_id, sleeve_id, dice_id)
  VALUES ('system_pool', NULL, 'j2-sys-ai-std', 'j2-manifest-v1', 'open', v_fmt_std, 'J2 System AI Standard', v_back, v_sleeve, v_dice)
  RETURNING id INTO v_ai_sys_deck;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at)
  VALUES (v_ai_sys_deck, 1, clock_timestamp(), NULL) RETURNING id INTO v_ai_sys_rev;
  INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
  VALUES (v_ai_sys_rev, 'main', v_card_mtn, v_print_mtn, 60);
  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = v_ai_sys_rev;
  UPDATE app.deck SET current_revision_id = v_ai_sys_rev WHERE id = v_ai_sys_deck;

  -- Lobby admission requires a published, legal bot deck.
  INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
    VALUES(gen_random_uuid()::text,now(),now()) RETURNING id INTO v_legality_id;
  INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
    VALUES(v_card_mtn,v_fmt_std,v_legality_id,'legal');
  UPDATE app.card_definition SET stage2_playable=true WHERE id=v_card_mtn;
  INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,
                                       stage2_verified,active,legality_revision_id)
    VALUES(v_ai_sys_deck,'standard','curated_seed','src:'||v_ai_sys_deck,'competitive',true,true,v_legality_id);

  -- Register 13 real human players via register_account_command (each gets 14,500 welcome coins!)
  FOR v_i IN 1..13 LOOP
    v_sub := gen_random_uuid();
    v_ses := gen_random_uuid();
    INSERT INTO auth.users (id, email)
    VALUES (v_sub, 'j2-player-' || v_i || '-' || left(md5(v_sub::text), 6) || '@example.com');
    PERFORM test_fixture.seed_auth_authority(v_sub, v_ses);

    SET LOCAL ROLE service_role;
    v_res := app.register_account_command(v_sub, v_ses, 'J2P' || v_i || '_' || left(md5(v_sub::text), 6), v_back, v_sleeve, v_dice);
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN
      RAISE EXCEPTION 'register_account_command failed for player %: %', v_i, v_res;
    END IF;
    v_acc := (v_res#>>'{data,accountId}')::uuid;

    v_res := app.create_deck_command(v_sub, v_ses, gen_random_uuid(), 'J2 Deck ' || v_i, 'collection', v_fmt_std);
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN
      RAISE EXCEPTION 'create_deck_command failed for player %: %', v_i, v_res;
    END IF;
    v_dk := (v_res#>>'{data,resourceId}')::uuid;

    v_res := app.save_deck_command(
      v_sub, v_ses, gen_random_uuid(), v_dk, NULL,
      jsonb_build_array(jsonb_build_object(
        'section', 'main', 'definitionId', v_card_mtn, 'printingId', v_print_mtn, 'quantity', '60'
      ))
    );
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN
      RAISE EXCEPTION 'save_deck_command failed for player %: %', v_i, v_res;
    END IF;
    v_rv := (v_res#>>'{data,resourceId}')::uuid;
    RESET ROLE;

    v_subs := array_append(v_subs, v_sub);
    v_sess := array_append(v_sess, v_ses);
    v_accts := array_append(v_accts, v_acc);
    v_claims := array_append(v_claims, test_fixture.claims_for_subject(v_sub)::text);
    v_decks := array_append(v_decks, v_dk);
    v_revs := array_append(v_revs, v_rv);
  END LOOP;

  RAISE NOTICE 'JOURNEY_PASS: Step 1 exact 10-RPC GRANT matrix, 13 real human accounts, Collection decks, and catalog seeded';

  -- -------------------------------------------------------------------------
  -- 2. System-Hosted Scheduled Events: Open 4 Occurrences via Stage 1 & Join Humans
  -- -------------------------------------------------------------------------
  -- Clear any default migration-seeded occurrences inside the window so Step 8 counts are 100% exact!
  DELETE FROM app.collection_scheduled_occurrence
  WHERE starts_at >= clock_timestamp() - interval '90 days'
    AND starts_at <= clock_timestamp() + interval '1 day';

  INSERT INTO app.collection_scheduled_occurrence (
    idempotency_key, event_kind, title, format_key, starts_at,
    min_players, max_players, entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
    trophy_title, flight_label, state
  ) VALUES
    ('j2-empty-0h', 'weekly_swiss', 'J2 Empty 0-Human Event', 'standard', clock_timestamp() - interval '5 minutes',
     8, 128, 1000, 100, 500, 64, 'Empty Trophy', 'Flight A', 'scheduled'),
    ('j2-boot-10h', 'weekly_swiss', 'J2 Unready Boot + Fill Event', 'standard', clock_timestamp() - interval '5 minutes',
     8, 128, 1000, 100, 500, 64, 'Boot Champion', 'Flight B', 'scheduled'),
    ('j2-solo-1h', 'weekly_swiss', 'J2 Solo Human 128-Cap Event', 'standard', clock_timestamp() - interval '5 minutes',
     8, 128, 1000, 100, 500, 64, 'Solo Champion', 'Flight C', 'scheduled'),
    ('j2-all-unready', 'weekly_swiss', 'J2 All Unready Humans Event', 'standard', clock_timestamp() - interval '5 minutes',
     8, 128, 1000, 100, 500, 64, 'Unready Trophy', 'Flight D', 'scheduled');

  SELECT id INTO STRICT v_occ_a FROM app.collection_scheduled_occurrence WHERE idempotency_key = 'j2-empty-0h';
  SELECT id INTO STRICT v_occ_b FROM app.collection_scheduled_occurrence WHERE idempotency_key = 'j2-boot-10h';
  SELECT id INTO STRICT v_occ_c FROM app.collection_scheduled_occurrence WHERE idempotency_key = 'j2-solo-1h';
  SELECT id INTO STRICT v_occ_d FROM app.collection_scheduled_occurrence WHERE idempotency_key = 'j2-all-unready';

  -- Stage 1 runs via pg_cron as postgres owner
  v_res := app.sweep_collection_event_lifecycle(0);
  IF (v_res->>'opened')::int IS DISTINCT FROM 4 THEN
    RAISE EXCEPTION 'sweep Stage 1 expected opened=4, got: %', v_res;
  END IF;

  SELECT unified_event_id INTO STRICT v_ev_a FROM app.collection_scheduled_occurrence WHERE id = v_occ_a;
  SELECT unified_event_id, swiss_tournament_id INTO STRICT v_ev_b, v_tourn_b FROM app.collection_scheduled_occurrence WHERE id = v_occ_b;
  SELECT unified_event_id, swiss_tournament_id INTO STRICT v_ev_c, v_tourn_c FROM app.collection_scheduled_occurrence WHERE id = v_occ_c;
  SELECT unified_event_id INTO STRICT v_ev_d FROM app.collection_scheduled_occurrence WHERE id = v_occ_d;

  -- Event B: 10 humans join; players 1..6 ready up, players 7..10 stay UNREADY!
  FOR v_i IN 1..10 LOOP
    PERFORM set_config('request.jwt.claims', v_claims[v_i], true);
    SET LOCAL ROLE authenticated;
    v_res := app.join_event_lobby(v_ev_b, NULL, v_revs[v_i], 0::smallint, NULL, NULL);
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN
      RAISE EXCEPTION 'join_event_lobby failed for player % on Event B: %', v_i, v_res;
    END IF;
    IF v_i <= 6 THEN
      v_res := app.select_event_deck(v_ev_b, v_revs[v_i]);
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'select_event_deck failed for player % on Event B: %', v_i, v_res;
      END IF;
      v_res := app.set_event_ready(v_ev_b, true);
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'set_event_ready failed for player % on Event B: %', v_i, v_res;
      END IF;
    END IF;
    RESET ROLE;
  END LOOP;

  -- Event C: 1 solo ready human (player 11) in a min=8, max=128 event!
  PERFORM set_config('request.jwt.claims', v_claims[11], true);
  SET LOCAL ROLE authenticated;
  v_res := app.join_event_lobby(v_ev_c, NULL, v_revs[11], 0::smallint, NULL, NULL);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'join_event_lobby failed for player 11: %', v_res; END IF;
  v_res := app.select_event_deck(v_ev_c, v_revs[11]);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'select_event_deck failed for player 11: %', v_res; END IF;
  v_res := app.set_event_ready(v_ev_c, true);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_event_ready failed for player 11: %', v_res; END IF;
  RESET ROLE;

  -- Event D: 2 humans (players 12 & 13) join, ZERO ready up!
  FOR v_i IN 12..13 LOOP
    PERFORM set_config('request.jwt.claims', v_claims[v_i], true);
    SET LOCAL ROLE authenticated;
    v_res := app.join_event_lobby(v_ev_d, NULL, v_revs[v_i], 0::smallint, NULL, NULL);
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'join_event_lobby failed for player % on Event D: %', v_i, v_res; END IF;
    RESET ROLE;
  END LOOP;

  SELECT count(*) INTO v_unready_held
  FROM app.asset_hold ah
  JOIN app.asset_owner ao ON ao.id = ah.owner_id
  WHERE ao.account_id = ANY(v_accts[7:10] || v_accts[12:13]) AND ah.state = 'held';
  IF v_unready_held IS DISTINCT FROM 6 THEN
    RAISE EXCEPTION 'Expected 6 held entry holds for unready players 7..10 + 12..13, got %', v_unready_held;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 2 sweep Stage 1 opened 4 system events and 13 humans joined via authenticated RPCs';

  -- -------------------------------------------------------------------------
  -- 3. Timer Hits 0 -> Stage 2 + Strict Coin Hold Verification + Replay + 2HG Parity
  -- -------------------------------------------------------------------------
  UPDATE app.collection_scheduled_occurrence
  SET starts_at = clock_timestamp() - interval '35 minutes'
  WHERE id IN (v_occ_a, v_occ_b, v_occ_c, v_occ_d);

  v_res := app.sweep_collection_event_lifecycle(0);

  -- Event A (0 signups): canceled_zero_humans = true, 0 AI bots
  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence
    WHERE id = v_occ_a AND state = 'canceled' AND canceled_zero_humans = true AND system_ai_fill_count = 0 AND unready_kicked_count = 0
  ) OR EXISTS (SELECT 1 FROM app.event_participant WHERE event_id = v_ev_a AND controller_kind = 'ai') THEN
    RAISE EXCEPTION 'Event A (0 humans) failed clean zero-AI cancellation! sweep=%', v_res;
  END IF;

  -- Event D (2 signups, ALL unready -> 0 ready remain!): MUST boot 2, cancel with canceled_zero_humans = true, 0 AI bots!
  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence
    WHERE id = v_occ_d AND state = 'canceled' AND canceled_zero_humans = true AND unready_kicked_count = 2 AND system_ai_fill_count = 0
  ) OR EXISTS (SELECT 1 FROM app.event_participant WHERE event_id = v_ev_d AND controller_kind = 'ai') THEN
    RAISE EXCEPTION 'Event D (all unready) failed clean zero-AI cancellation! sweep=%', v_res;
  END IF;

  -- Event B (10 joined, 4 unready booted -> 6 ready, min 8 -> +2 System Advanced AI bots!):
  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence
    WHERE id = v_occ_b AND state = 'running' AND unready_kicked_count = 4 AND human_entrants_at_start = 6 AND system_ai_fill_count = 2 AND canceled_zero_humans = false
  ) OR (SELECT count(*) FROM app.event_participant WHERE event_id = v_ev_b AND NOT dropped) IS DISTINCT FROM 8
    OR (SELECT count(*) FROM app.event_participant WHERE event_id = v_ev_b AND controller_kind = 'ai' AND is_system_ai_fill AND sponsor_account_id IS NULL AND ai_tier = 'advanced' AND NOT dropped) IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'Event B telemetry or roster mismatch after boot + backfill!';
  END IF;

  -- Strict Coin Conservation for ALL 6 booted unready humans (7..10 from B + 12..13 from D):
  -- MUST have state = 'released' = 6, consumed = 0, held = 0, AND owned_quantity = 14,500!
  SELECT
    count(*) FILTER (WHERE ah.state = 'released'),
    count(*) FILTER (WHERE ah.state = 'consumed'),
    count(*) FILTER (WHERE ah.state = 'held')
  INTO v_unready_released, v_unready_consumed, v_unready_held
  FROM app.asset_hold ah
  JOIN app.asset_owner ao ON ao.id = ah.owner_id
  WHERE ao.account_id = ANY(v_accts[7:10] || v_accts[12:13]);
  IF v_unready_released IS DISTINCT FROM 6 OR v_unready_consumed IS DISTINCT FROM 0 OR v_unready_held IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'Booted unready holds mismatch (released=%, consumed=%, held=%)', v_unready_released, v_unready_consumed, v_unready_held;
  END IF;
  IF EXISTS (
    SELECT 1 FROM app.inventory_asset ia
    JOIN app.asset_owner ao ON ao.id = ia.owner_id
    JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
    WHERE ao.account_id = ANY(v_accts[7:10] || v_accts[12:13]) AND ad.kind = 'coin'
      AND ia.owned_quantity IS DISTINCT FROM 4500
  ) THEN
    RAISE EXCEPTION 'BUG: Booted unready player lost coins (expected 4500)!';
  END IF;

  -- Ready players (1..6 and 11) MUST have their 1000-coin entry holds CONSUMED (balance = 3,500)!
  IF EXISTS (
    SELECT 1 FROM app.inventory_asset ia
    JOIN app.asset_owner ao ON ao.id = ia.owner_id
    JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
    WHERE ao.account_id = ANY(v_accts[1:6] || ARRAY[v_accts[11]]) AND ad.kind = 'coin'
      AND ia.owned_quantity IS DISTINCT FROM 3500
  ) THEN
    RAISE EXCEPTION 'BUG: Ready entrant entry fee (1000 coins) was not cleanly debited from 4500 -> 3500!';
  END IF;

  -- Event C (1 ready human, min 8, max 128 -> strictly 7 System Advanced AI bots, NOT 127!):
  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence
    WHERE id = v_occ_c AND state = 'running' AND human_entrants_at_start = 1 AND system_ai_fill_count = 7 AND unready_kicked_count = 0
  ) OR (SELECT count(*) FROM app.event_participant WHERE event_id = v_ev_c AND NOT dropped) IS DISTINCT FROM 8
    OR (SELECT count(*) FROM app.event_participant WHERE event_id = v_ev_c AND controller_kind = 'ai' AND is_system_ai_fill AND ai_tier = 'advanced' AND NOT dropped) IS DISTINCT FROM 7 THEN
    RAISE EXCEPTION 'Event C filled wrong seat count (must be 8 total = 1 human + 7 AI, never 128)!';
  END IF;

  -- Immediate sweep replay MUST be an idempotent no-op (zero duplicate AI bots / zero double-debits!)
  v_res := app.sweep_collection_event_lifecycle(0);
  IF (v_res->>'opened')::int IS DISTINCT FROM 0
     OR (v_res->>'started')::int IS DISTINCT FROM 0
     OR (v_res->>'canceled')::int IS DISTINCT FROM 0
     OR (SELECT count(*) FROM app.event_participant WHERE event_id = v_ev_c AND NOT dropped) IS DISTINCT FROM 8 THEN
    RAISE EXCEPTION 'Sweep Stage 2 replay was not idempotent: %', v_res;
  END IF;

  -- 2HG odd-human parity: 3 ready humans (plus 1 unready ignored!) -> backfill adds strictly 1 bot!
  INSERT INTO app.event (
    origin, schedule_occurrence_key, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, target_seats, min_seats,
    allow_ai_bots, is_two_headed_giant, state, lobby_expires_at
  ) VALUES (
    'system_scheduled', 'j2-2hg-parity', 'open', 'open', 'J2 2HG Parity Event', 'constructed', 'swiss',
    v_prof_2hg, v_fmt_std, 8, 2, false, true, 'lobby', clock_timestamp() + interval '1 hour'
  ) RETURNING id INTO v_ev_2hg;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev_2hg, 0, 'human', v_accts[7], true),
    (v_ev_2hg, 1, 'human', v_accts[8], true),
    (v_ev_2hg, 2, 'human', v_accts[9], true);
  v_2hg_added := app.backfill_system_event_advanced_ai(v_ev_2hg, NULL, NULL, 2, true);
  IF v_2hg_added IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION '2HG odd-human backfill expected 1 bot (3 -> 4), got %', v_2hg_added;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 3 0-human & all-unready cancels, strict coin conservation (4,500 refunded / 3,500 debited), min-only AI fill, replay idempotency, and 2HG parity verified';

  -- -------------------------------------------------------------------------
  -- 4. Full AI Draft Parity: pick_and_burn & two_pick (All Negative Guards + Rotation)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, schedule_occurrence_key, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, target_seats, min_seats,
    allow_ai_bots, state, draft_pick_mode, draft_picks_per_pack, lobby_expires_at
  ) VALUES (
    'system_scheduled', 'j2-draft-pnb', 'open', 'open', 'J2 Pick-and-Burn Draft', 'booster_draft', 'swiss',
    v_prof_duel, v_fmt_draft, 2, 2, false, 'drafting', 'pick_and_burn', 1, clock_timestamp() + interval '1 hour'
  ) RETURNING id INTO v_ev_draft;

  INSERT INTO app.event_participant (event_id, seat_index, pod_index, controller_kind, account_id, is_ready)
  VALUES (v_ev_draft, 0, 0, 'human', v_accts[10], true) RETURNING id INTO v_p_draft_h;
  INSERT INTO app.event_participant (event_id, seat_index, pod_index, controller_kind, account_id, is_system_ai_fill, ai_tier, is_ready)
  VALUES (v_ev_draft, 1, 0, 'ai', NULL, true, 'advanced', true) RETURNING id INTO v_p_draft_ai;

  INSERT INTO app.event_draft_pack (event_id, pod_index, pack_number, origin_seat_index, holder_participant_id, pick_step, awaiting_pick)
  VALUES (v_ev_draft, 0, 1, 1, v_p_draft_ai, 1, true) RETURNING id INTO v_pack1;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack1, 0, v_card_bolt, v_print_bolt) RETURNING id INTO v_di1;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack1, 1, v_card_bear, v_print_bear) RETURNING id INTO v_di2;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack1, 2, v_card_counter, v_print_counter) RETURNING id INTO v_di3;

  SET LOCAL ROLE service_role;
  v_work := app.read_native_ai_draft_work(32);
  IF v_work->>'status' IS DISTINCT FROM 'success'
     OR NOT EXISTS (
       SELECT 1 FROM jsonb_array_elements(v_work->'data'->'items') it
       WHERE (it->>'eventId')::uuid = v_ev_draft
         AND it->>'pickMode' = 'pick_and_burn'
         AND (it->>'picksRequired')::int = 1
         AND (it->>'burnRequired')::boolean = true
         AND it->>'passDirection' = 'left'
         AND jsonb_array_length(it->'pack') = 3
     ) THEN
    RAISE EXCEPTION 'read_native_ai_draft_work missing expected pick_and_burn work item: %', v_work;
  END IF;

  IF app.submit_native_ai_draft_pick(v_ev_draft, v_p_draft_ai, ARRAY[v_di1], NULL)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'pick_and_burn without burn card MUST fail';
  END IF;
  IF app.submit_native_ai_draft_pick(v_ev_draft, v_p_draft_ai, ARRAY[v_di1], v_di1)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'pick_and_burn burning the picked card MUST fail';
  END IF;
  RESET ROLE;
  SELECT count(*) INTO v_pool_cnt FROM app.event_card_pool WHERE event_id = v_ev_draft AND participant_id = v_p_draft_ai;
  IF v_pool_cnt IS DISTINCT FROM 0
     OR EXISTS (SELECT 1 FROM app.event_draft_item WHERE pack_id = v_pack1 AND (picked_by_participant_id IS NOT NULL OR was_burned)) THEN
    RAISE EXCEPTION 'Failed pick_and_burn left partial DB mutations!';
  END IF;

  SET LOCAL ROLE service_role;
  v_res := app.submit_native_ai_draft_pick(v_ev_draft, v_p_draft_ai, ARRAY[v_di1], v_di2);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Valid pick_and_burn failed: %', v_res; END IF;
  IF NOT EXISTS (SELECT 1 FROM app.event_draft_pack WHERE id = v_pack1 AND holder_participant_id = v_p_draft_h AND pick_step = 2)
     OR NOT EXISTS (SELECT 1 FROM app.event_draft_item WHERE id = v_di2 AND was_burned AND picked_by_participant_id IS NULL)
     OR NOT EXISTS (SELECT 1 FROM app.event_card_pool WHERE event_id = v_ev_draft AND participant_id = v_p_draft_ai AND card_definition_id = v_card_bolt)
     OR EXISTS (SELECT 1 FROM app.event_card_pool WHERE event_id = v_ev_draft AND participant_id = v_p_draft_ai AND card_definition_id = v_card_bear) THEN
    RAISE EXCEPTION 'pick_and_burn pack rotation or pool state mismatch!';
  END IF;

  UPDATE app.event_draft_pack SET holder_participant_id = v_p_draft_ai, awaiting_pick = true WHERE id = v_pack1;
  SET LOCAL ROLE service_role;
  v_res := app.submit_native_ai_draft_pick(v_ev_draft, v_p_draft_ai, ARRAY[v_di3], NULL);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (SELECT state FROM app.event WHERE id = v_ev_draft) IS DISTINCT FROM 'deckbuilding' THEN
    RAISE EXCEPTION 'Final draft pick failed to auto-transition event to deckbuilding: %', v_res;
  END IF;

  -- two_pick mode with 2 real pod seats: test single-pick reject, duplicate-id reject, burn-in-two-pick reject, rotation & finish!
  INSERT INTO app.event (
    origin, schedule_occurrence_key, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, target_seats, min_seats,
    allow_ai_bots, state, draft_pick_mode, draft_picks_per_pack, lobby_expires_at
  ) VALUES (
    'system_scheduled', 'j2-draft-two', 'open', 'open', 'J2 Two-Pick Draft', 'booster_draft', 'swiss',
    v_prof_duel, v_fmt_draft, 2, 2, false, 'drafting', 'two_pick', 2, clock_timestamp() + interval '1 hour'
  ) RETURNING id INTO v_ev_two;
  INSERT INTO app.event_participant (event_id, seat_index, pod_index, controller_kind, account_id, is_system_ai_fill, ai_tier, is_ready)
  VALUES (v_ev_two, 0, 0, 'ai', NULL, true, 'advanced', true) RETURNING id INTO v_p_two_ai1;
  INSERT INTO app.event_participant (event_id, seat_index, pod_index, controller_kind, account_id, is_system_ai_fill, ai_tier, is_ready)
  VALUES (v_ev_two, 1, 0, 'ai', NULL, true, 'advanced', true) RETURNING id INTO v_p_two_ai2;

  INSERT INTO app.event_draft_pack (event_id, pod_index, pack_number, origin_seat_index, holder_participant_id, pick_step, awaiting_pick)
  VALUES (v_ev_two, 0, 1, 0, v_p_two_ai1, 1, true) RETURNING id INTO v_pack_two;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack_two, 0, v_card_bolt, v_print_bolt) RETURNING id INTO v_two1;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack_two, 1, v_card_bear, v_print_bear) RETURNING id INTO v_two2;
  INSERT INTO app.event_draft_item (pack_id, slot_index, card_definition_id, printing_id)
  VALUES (v_pack_two, 2, v_card_duress, v_print_duress) RETURNING id INTO v_two3;

  SET LOCAL ROLE service_role;
  IF app.submit_native_ai_draft_pick(v_ev_two, v_p_two_ai1, ARRAY[v_two1], NULL)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'two_pick mode allowed single pick when 3 cards remained!';
  END IF;
  IF app.submit_native_ai_draft_pick(v_ev_two, v_p_two_ai1, ARRAY[v_two1, v_two1], NULL)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'two_pick mode allowed duplicate card IDs!';
  END IF;
  IF app.submit_native_ai_draft_pick(v_ev_two, v_p_two_ai1, ARRAY[v_two1, v_two2], v_two3)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'two_pick mode allowed illegal burn card!';
  END IF;
  v_res := app.submit_native_ai_draft_pick(v_ev_two, v_p_two_ai1, ARRAY[v_two1, v_two2], NULL);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'two_pick 2-card pick failed: %', v_res; END IF;
  -- Pack rotates to Seat 1 with 1 card remaining -> Seat 1 takes final card -> event transitions to deckbuilding!
  v_res := app.submit_native_ai_draft_pick(v_ev_two, v_p_two_ai2, ARRAY[v_two3], NULL);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (SELECT state FROM app.event WHERE id = v_ev_two) IS DISTINCT FROM 'deckbuilding' THEN
    RAISE EXCEPTION 'two_pick final 1-card pick failed to rotate and finish into deckbuilding: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 4 AI pick_and_burn and two_pick draft parity (all negative guards, rotation, and deckbuilding transition) verified';

  -- -------------------------------------------------------------------------
  -- 5. Full AI Sealed/Limited Deckbuilding (All Negative Guards + Exact Entry Aggregation)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event_card_pool (event_id, participant_id, card_definition_id, printing_id, quantity, source_kind) VALUES
    (v_ev_draft, v_p_draft_ai, v_card_mtn, v_print_mtn, 1, 'draft'),
    (v_ev_draft, v_p_draft_ai, v_card_bear, v_print_bear, 20, 'draft');

  SET LOCAL ROLE service_role;
  v_work := app.read_native_ai_deckbuild_work(32);
  IF v_work->>'status' IS DISTINCT FROM 'success'
     OR NOT EXISTS (
       SELECT 1 FROM jsonb_array_elements(v_work->'data'->'items') it
       WHERE (it->>'eventId')::uuid = v_ev_draft AND (it->>'participantId')::uuid = v_p_draft_ai
     ) THEN
    RAISE EXCEPTION 'read_native_ai_deckbuild_work missing AI participant in deckbuilding: %', v_work;
  END IF;

  -- Over-pool quantity MUST fail closed!
  IF app.submit_native_ai_limited_deck(
    v_ev_draft, v_p_draft_ai,
    jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 5)),
    '[]'::jsonb, jsonb_build_object('Mountain', 35)
  )->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'submit_native_ai_limited_deck accepted over-pool Bolt quantity!';
  END IF;

  -- < 40 mainboard cards MUST fail closed cleanly (NOT raise raw 22023)!
  IF app.submit_native_ai_limited_deck(
    v_ev_draft, v_p_draft_ai,
    jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 1)),
    '[]'::jsonb, jsonb_build_object('Mountain', 10)
  )->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'submit_native_ai_limited_deck accepted < 40 mainboard cards!';
  END IF;

  -- Valid 40-card build: drafted Mountain (1) + added Mountains (18) = 19, duplicate Bear rows (10+10=20), Bolt (1), SB Counterspell (1)
  v_res := app.submit_native_ai_limited_deck(
    v_ev_draft, v_p_draft_ai,
    jsonb_build_array(
      jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 1),
      jsonb_build_object('cardDefinitionId', v_card_bear, 'printingId', v_print_bear, 'quantity', 10),
      jsonb_build_object('cardDefinitionId', v_card_bear, 'printingId', v_print_bear, 'quantity', 10),
      jsonb_build_object('cardDefinitionId', v_card_mtn, 'printingId', v_print_mtn, 'quantity', 1)
    ),
    jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_counter, 'printingId', v_print_counter, 'quantity', 1)),
    jsonb_build_object('Mountain', 18)
  );
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (v_res#>>'{data,mainboardCount}')::int IS DISTINCT FROM 40
     OR (v_res#>>'{data,sideboardCount}')::int IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'submit_native_ai_limited_deck failed 40-card build: %', v_res;
  END IF;
  v_built_rev := (v_res#>>'{data,deckRevisionId}')::uuid;

  -- Duplicate submission MUST fail closed!
  IF app.submit_native_ai_limited_deck(
    v_ev_draft, v_p_draft_ai,
    jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 1)),
    '[]'::jsonb, jsonb_build_object('Mountain', 39)
  )->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Duplicate submit_native_ai_limited_deck was not rejected!';
  END IF;

  -- Work queue MUST no longer return v_p_draft_ai once deck is built!
  v_work := app.read_native_ai_deckbuild_work(32);
  RESET ROLE;
  IF EXISTS (
    SELECT 1 FROM jsonb_array_elements(v_work->'data'->'items') it
    WHERE (it->>'participantId')::uuid = v_p_draft_ai
  ) THEN
    RAISE EXCEPTION 'read_native_ai_deckbuild_work still returned AI participant after submission!';
  END IF;

  -- Assert exact aggregated deck_entry rows (Mountain = 19, Bear = 20)!
  IF (SELECT quantity FROM app.deck_entry WHERE revision_id = v_built_rev AND section = 'main' AND definition_id = v_card_mtn) IS DISTINCT FROM 19
     OR (SELECT quantity FROM app.deck_entry WHERE revision_id = v_built_rev AND section = 'main' AND definition_id = v_card_bear) IS DISTINCT FROM 20
     OR NOT EXISTS (SELECT 1 FROM app.deck_revision WHERE id = v_built_rev AND sealed_at IS NOT NULL)
     OR (SELECT deck_revision_id FROM app.event_participant WHERE id = v_p_draft_ai) IS DISTINCT FROM v_built_rev THEN
    RAISE EXCEPTION 'Aggregated AI limited deck_entry rows mismatch (expected Mountain=19, Bear=20)!';
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 5 AI Limited deckbuilding (over-pool, <40, duplicate submit, Mountain=19/Bear=20 aggregation, work-queue clear) verified';

  -- -------------------------------------------------------------------------
  -- 6. Constructed Bo3 & Limited Bo3 AI Sideboarding (All Guards + Post-Conditions)
  -- -------------------------------------------------------------------------
  INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
  VALUES ('j2-legality-' || left(md5(v_ev_draft::text), 8), clock_timestamp(), clock_timestamp())
  RETURNING id INTO v_legality_id;

  -- 6a. Constructed Bo3 with printing_id = NULL
  INSERT INTO app.deck (source_kind, account_id, system_pool_ref, source_manifest_ref, mode, format_id, name, back_id, sleeve_id, dice_id)
  VALUES ('system_pool', NULL, 'j2-const-null-print', 'j2-manifest-v1', 'open', v_fmt_std, 'J2 Constructed Bo3 AI', v_back, v_sleeve, v_dice)
  RETURNING id INTO v_d_const;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at)
  VALUES (v_d_const, 1, clock_timestamp(), NULL) RETURNING id INTO v_r_const;
  INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity) VALUES
    (v_r_const, 'main', v_card_mtn, NULL, 56),
    (v_r_const, 'main', v_card_bolt, NULL, 4),
    (v_r_const, 'sideboard', v_card_duress, NULL, 4);
  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = v_r_const;
  UPDATE app.deck SET current_revision_id = v_r_const WHERE id = v_d_const;

  INSERT INTO app.match (format_id, profile_id, legality_revision_id, mode, competitive, structure, state, revision)
  VALUES (v_fmt_std, v_prof_duel, v_legality_id, 'open', false, 'bo3', 'admitting', 0) RETURNING id INTO v_m_const;
  INSERT INTO app.match_seat (match_id, seat_index, controller_kind, sponsor_id, ai_tier)
  VALUES (v_m_const, 0, 'ai', v_accts[1], 'advanced') RETURNING id INTO v_s_const_ai;
  UPDATE app.match_seat SET source_revision_id = v_r_const, deck_snapshot_ref = 'j2:snap:const', deck_accepted_at = clock_timestamp() WHERE id = v_s_const_ai;
  INSERT INTO app.match_clock (match_seat_id, remaining_ms, clock_revision, policy_ref, paused, last_accounted_at)
  VALUES (v_s_const_ai, 1800000, 0, 'bo3-overall-bank-v1', true, clock_timestamp());
  UPDATE app.match SET state = 'between_games', revision = 2 WHERE id = v_m_const;
  INSERT INTO app.game (match_id, game_index, state, accepted_revision) VALUES (v_m_const, 0, 'completed', 1) RETURNING id INTO v_g_const;
  INSERT INTO app.between_game_decision (match_id, seat_id, decision_kind, basis_revision, clock_revision, after_game_id, state, opened_at, deadline_at)
  VALUES (v_m_const, v_s_const_ai, 'sideboard', 2, 0, v_g_const, 'pending', clock_timestamp(), NULL) RETURNING id INTO v_dec_const;

  -- 6b. Limited Bo3 using our newly built 40-card sealed AI deck
  INSERT INTO app.match (format_id, profile_id, legality_revision_id, mode, competitive, structure, state, revision)
  VALUES (v_fmt_draft, v_prof_duel, v_legality_id, 'open', false, 'bo3', 'admitting', 0) RETURNING id INTO v_m_lim;
  INSERT INTO app.match_seat (match_id, seat_index, controller_kind, sponsor_id, ai_tier)
  VALUES (v_m_lim, 0, 'ai', v_accts[1], 'advanced') RETURNING id INTO v_s_lim_ai;
  UPDATE app.match_seat SET source_revision_id = v_built_rev, deck_snapshot_ref = 'j2:snap:lim', deck_accepted_at = clock_timestamp() WHERE id = v_s_lim_ai;
  INSERT INTO app.match_clock (match_seat_id, remaining_ms, clock_revision, policy_ref, paused, last_accounted_at)
  VALUES (v_s_lim_ai, 1800000, 0, 'bo3-overall-bank-v1', true, clock_timestamp());
  UPDATE app.match SET state = 'between_games', revision = 2 WHERE id = v_m_lim;
  INSERT INTO app.game (match_id, game_index, state, accepted_revision) VALUES (v_m_lim, 0, 'completed', 1) RETURNING id INTO v_g_lim;
  INSERT INTO app.between_game_decision (match_id, seat_id, decision_kind, basis_revision, clock_revision, after_game_id, state, opened_at, deadline_at)
  VALUES (v_m_lim, v_s_lim_ai, 'sideboard', 2, 0, v_g_lim, 'pending', clock_timestamp(), NULL) RETURNING id INTO v_dec_lim;

  SET LOCAL ROLE service_role;
  v_work := app.read_native_ai_between_game_work(32);
  IF v_work->>'status' IS DISTINCT FROM 'success'
     OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(v_work->'data'->'items') it WHERE (it->>'decisionId')::uuid = v_dec_const AND (it->>'isLimited')::boolean = false)
     OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(v_work->'data'->'items') it WHERE (it->>'decisionId')::uuid = v_dec_lim AND (it->>'isLimited')::boolean = true) THEN
    RAISE EXCEPTION 'read_native_ai_between_game_work missing Constructed or Limited Bo3 decision: %', v_work;
  END IF;

  -- Constructed negative guards: (1) basics injection, (2) <60 mainboard, (3) forged card outside multiset, (4) stale revision
  IF app.submit_native_ai_between_game_reply(v_dec_const, 2, false,
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_mtn, 'quantity', 56), jsonb_build_object('cardDefinitionId', v_card_bolt, 'quantity', 4)),
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_duress, 'quantity', 4)),
       jsonb_build_object('Mountain', 2), gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Constructed Bo3 sideboard allowed basic land injection!';
  END IF;
  IF app.submit_native_ai_between_game_reply(v_dec_const, 2, false,
       '[]'::jsonb,
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_mtn, 'quantity', 56), jsonb_build_object('cardDefinitionId', v_card_bolt, 'quantity', 4), jsonb_build_object('cardDefinitionId', v_card_duress, 'quantity', 4)),
       '{}'::jsonb, gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Constructed Bo3 sideboard allowed 0-card mainboard!';
  END IF;
  IF app.submit_native_ai_between_game_reply(v_dec_const, 2, false,
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_mtn, 'quantity', 56), jsonb_build_object('cardDefinitionId', v_card_counter, 'quantity', 4)),
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bolt, 'quantity', 4)),
       '{}'::jsonb, gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Constructed Bo3 sideboard allowed forged card outside multiset!';
  END IF;
  IF app.submit_native_ai_between_game_reply(v_dec_const, 99, true, '[]'::jsonb, '[]'::jsonb, '{}'::jsonb, gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Constructed Bo3 sideboard accepted stale expectedRevision!';
  END IF;

  -- Valid Constructed Bo3 swap preserving printing_id = NULL
  v_res := app.submit_native_ai_between_game_reply(
    v_dec_const, 2, false,
    jsonb_build_array(
      jsonb_build_object('cardDefinitionId', v_card_mtn, 'quantity', 56),
      jsonb_build_object('cardDefinitionId', v_card_bolt, 'quantity', 2),
      jsonb_build_object('cardDefinitionId', v_card_duress, 'quantity', 2)
    ),
    jsonb_build_array(
      jsonb_build_object('cardDefinitionId', v_card_bolt, 'quantity', 2),
      jsonb_build_object('cardDefinitionId', v_card_duress, 'quantity', 2)
    ),
    '{}'::jsonb, gen_random_uuid()
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Valid Constructed Bo3 sideboard swap failed: %', v_res; END IF;
  v_new_const_rev := (v_res#>>'{data,selectedDeckRevisionId}')::uuid;

  -- Limited Bo3 negative guards: (1) forged non-basic card (Duress not in draft pool!), (2) <40 mainboard
  IF app.submit_native_ai_between_game_reply(v_dec_lim, 2, false,
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_duress, 'printingId', v_print_duress, 'quantity', 4), jsonb_build_object('cardDefinitionId', v_card_bear, 'printingId', v_print_bear, 'quantity', 17)),
       '[]'::jsonb, jsonb_build_object('Mountain', 19), gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Limited Bo3 sideboard allowed forged non-basic card outside registered pool!';
  END IF;
  IF app.submit_native_ai_between_game_reply(v_dec_lim, 2, false,
       jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 1)),
       '[]'::jsonb, jsonb_build_object('Mountain', 10), gen_random_uuid())->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Limited Bo3 sideboard allowed < 40 mainboard cards!';
  END IF;

  -- Valid Limited Bo3 swap: bring in Counterspell, drop 1 Bear, swap 1 Mountain for 2 Islands!
  v_res := app.submit_native_ai_between_game_reply(
    v_dec_lim, 2, false,
    jsonb_build_array(
      jsonb_build_object('cardDefinitionId', v_card_bolt, 'printingId', v_print_bolt, 'quantity', 1),
      jsonb_build_object('cardDefinitionId', v_card_bear, 'printingId', v_print_bear, 'quantity', 19),
      jsonb_build_object('cardDefinitionId', v_card_counter, 'printingId', v_print_counter, 'quantity', 1)
    ),
    jsonb_build_array(jsonb_build_object('cardDefinitionId', v_card_bear, 'printingId', v_print_bear, 'quantity', 1)),
    jsonb_build_object('Mountain', 17, 'Island', 2), gen_random_uuid()
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Valid Limited Bo3 sideboard swap failed: %', v_res; END IF;
  v_new_lim_rev := (v_res#>>'{data,selectedDeckRevisionId}')::uuid;

  -- Verify strict post-conditions on BOTH matches: answered decision, ready match, reserved Game 2, durable_handoff!
  IF EXISTS (SELECT 1 FROM app.deck_entry WHERE revision_id = v_new_const_rev AND printing_id IS NOT NULL)
     OR (SELECT sum(quantity) FROM app.deck_entry WHERE revision_id = v_new_lim_rev AND section = 'main') IS DISTINCT FROM 40
     OR NOT EXISTS (SELECT 1 FROM app.between_game_decision WHERE id = v_dec_const AND state = 'answered' AND selected_deck_revision_id = v_new_const_rev)
     OR NOT EXISTS (SELECT 1 FROM app.between_game_decision WHERE id = v_dec_lim AND state = 'answered' AND selected_deck_revision_id = v_new_lim_rev)
     OR NOT EXISTS (SELECT 1 FROM app.match WHERE id = v_m_const AND state = 'ready' AND reserved_game_id IS NOT NULL)
     OR NOT EXISTS (SELECT 1 FROM app.match WHERE id = v_m_lim AND state = 'ready' AND reserved_game_id IS NOT NULL)
     OR NOT EXISTS (SELECT 1 FROM app.durable_handoff WHERE match_id = v_m_const AND kind = 'reserved_game' AND state = 'pending')
     OR NOT EXISTS (SELECT 1 FROM app.durable_handoff WHERE match_id = v_m_lim AND kind = 'reserved_game' AND state = 'pending') THEN
    RAISE EXCEPTION 'Bo3 sideboard post-conditions (answered/ready/reserved_game/handoff) failed!';
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 6 Constructed & Limited Bo3 AI sideboarding (all negative guards + printing_id=NULL + reserved Game 2 handoffs) verified';

  -- -------------------------------------------------------------------------
  -- 7. Real Swiss Round Advance (Event B -> Human 1st Trophy) & AI-Wins-1st (Event C)
  -- -------------------------------------------------------------------------
  -- 7a. Event B: verify 4 real Round 1 pairings -> advance R1 -> R2 -> finish with Player 1 undefeated 1st -> 1 trophy!
  IF (SELECT count(*) FROM app.swiss_pairing WHERE tournament_id = v_tourn_b AND round_number = 1) IS DISTINCT FROM 4 THEN
    RAISE EXCEPTION 'Event B expected exactly 4 Round 1 Swiss pairings!';
  END IF;
  UPDATE app.swiss_pairing SET state = 'reported' WHERE tournament_id = v_tourn_b AND round_number = 1;
  v_res := app.advance_or_finalize_swiss_tournament(v_tourn_b);
  IF v_res->>'status' IS DISTINCT FROM 'advanced' OR (v_res->>'round')::int IS DISTINCT FROM 2 OR (v_res->>'pairingsCreated')::int IS DISTINCT FROM 4 THEN
    RAISE EXCEPTION 'Event B failed real Round 1 -> Round 2 Swiss advancement: %', v_res;
  END IF;
  UPDATE app.swiss_pairing SET state = 'reported' WHERE tournament_id = v_tourn_b;
  UPDATE app.swiss_tournament SET current_round = total_rounds WHERE id = v_tourn_b;
  UPDATE app.swiss_registration
  SET match_points = CASE WHEN account_id = v_accts[1] THEN 9 ELSE 3 END,
      matches_played = 3,
      game_wins = CASE WHEN account_id = v_accts[1] THEN 6 ELSE 2 END,
      game_losses = CASE WHEN account_id = v_accts[1] THEN 0 ELSE 4 END
  WHERE tournament_id = v_tourn_b;

  v_res := app.advance_or_finalize_swiss_tournament(v_tourn_b);
  SELECT count(*) INTO v_human_trophies FROM app.event_trophy WHERE source_event_id = v_tourn_b AND account_id = v_accts[1];
  IF v_res->>'status' IS DISTINCT FROM 'completed'
     OR (v_res->>'payingHumans')::int IS DISTINCT FROM 6
     OR v_human_trophies IS DISTINCT FROM 1
     OR (SELECT state FROM app.event WHERE id = v_ev_b) IS DISTINCT FROM 'completed'
     OR EXISTS (SELECT 1 FROM app.event_participant WHERE event_id = v_ev_b AND active_commitment) THEN
    RAISE EXCEPTION 'Event B human-1st finalization failed trophy or event-completion invariants: %', v_res;
  END IF;

  -- 7b. Event C: 1 paying human (Player 11) + 7 System Advanced AI bots, AI Bot #1 finishes 1st undefeated (3-0)!
  IF (SELECT count(*) FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND NOT dropped) IS DISTINCT FROM 8
     OR (SELECT count(*) FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND controller_kind = 'human' AND account_id = v_accts[11] AND NOT dropped) IS DISTINCT FROM 1
     OR (SELECT count(*) FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND controller_kind = 'ai' AND is_system_ai_fill AND ai_tier = 'advanced' AND NOT dropped) IS DISTINCT FROM 7
     OR (SELECT count(*) FROM app.swiss_pairing WHERE tournament_id = v_tourn_c AND round_number = 1) IS DISTINCT FROM 4 THEN
    RAISE EXCEPTION 'Sweep Stage 2 did not create expected 1 human + 7 AI registrations and 4 Round 1 pairings on Event C!';
  END IF;

  UPDATE app.swiss_pairing SET state = 'reported' WHERE tournament_id = v_tourn_c;
  UPDATE app.swiss_tournament SET current_round = total_rounds WHERE id = v_tourn_c;
  UPDATE app.swiss_registration SET match_points = 6, matches_played = 3, game_wins = 4, game_losses = 2
  WHERE tournament_id = v_tourn_c AND account_id = v_accts[11];
  WITH ranked_ai AS (
    SELECT id, row_number() OVER (ORDER BY id) AS rn FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND controller_kind = 'ai'
  )
  UPDATE app.swiss_registration r
  SET match_points = CASE WHEN ra.rn = 1 THEN 9 ELSE 3 END, matches_played = 3,
      game_wins = CASE WHEN ra.rn = 1 THEN 6 ELSE 2 END, game_losses = CASE WHEN ra.rn = 1 THEN 0 ELSE 4 END
  FROM ranked_ai ra WHERE r.id = ra.id;

  SELECT coalesce(sum(ia.owned_quantity), 0) INTO v_human_bal_before
  FROM app.inventory_asset ia JOIN app.asset_owner ao ON ao.id = ia.owner_id JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
  WHERE ao.account_id = v_accts[11] AND ad.kind = 'coin';
  IF v_human_bal_before IS DISTINCT FROM 3500 THEN
    RAISE EXCEPTION 'Expected Player 11 balance before payout to be 3500 (4500 - 1000 entry), got %', v_human_bal_before;
  END IF;

  v_res := app.advance_or_finalize_swiss_tournament(v_tourn_c);
  IF v_res->>'status' IS DISTINCT FROM 'completed'
     OR (v_res->>'payingHumans')::int IS DISTINCT FROM 1
     OR (v_res->>'basePool')::numeric IS DISTINCT FROM 900
     OR (v_res->>'houseBonusPool')::numeric IS DISTINCT FROM 500
     OR (v_res->>'prizePool')::numeric IS DISTINCT FROM 1400 THEN
    RAISE EXCEPTION 'Swiss finalization with AI finishing 1st returned unexpected payload: %', v_res;
  END IF;

  -- Replay finalization MUST skip cleanly with zero double-payout!
  IF app.advance_or_finalize_swiss_tournament(v_tourn_c)->>'status' IS DISTINCT FROM 'skipped' THEN
    RAISE EXCEPTION 'Replay advance_or_finalize_swiss_tournament did not return skipped!';
  END IF;

  SELECT coalesce(sum(ia.owned_quantity), 0) INTO v_human_bal_after
  FROM app.inventory_asset ia JOIN app.asset_owner ao ON ao.id = ia.owner_id JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
  WHERE ao.account_id = v_accts[11] AND ad.kind = 'coin';
  SELECT coalesce(sum(payout_coins), 0) INTO v_ai_payouts FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND controller_kind = 'ai';
  SELECT count(*) INTO v_ai_trophies FROM app.event_trophy WHERE source_event_id = v_tourn_c;

  IF v_human_bal_after IS DISTINCT FROM 4900
     OR v_ai_payouts IS DISTINCT FROM 0
     OR v_ai_trophies IS DISTINCT FROM 0
     OR (SELECT final_rank FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND account_id = v_accts[11]) IS DISTINCT FROM 2
     OR NOT EXISTS (SELECT 1 FROM app.swiss_registration WHERE tournament_id = v_tourn_c AND controller_kind = 'ai' AND final_rank = 1 AND payout_coins = 0)
     OR (SELECT state FROM app.event WHERE id = v_ev_c) IS DISTINCT FROM 'completed'
     OR EXISTS (SELECT 1 FROM app.event_participant WHERE event_id = v_ev_c AND active_commitment) THEN
    RAISE EXCEPTION 'Event C AI-1st invariants failed: bal=%, aiPayout=%, trophies=%', v_human_bal_after, v_ai_payouts, v_ai_trophies;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 7 real Swiss R1->R2 advance, human-1st trophy, AI-1st exact 3,500->4,900 payout, event/commitment completion, and replay idempotency verified';

  -- -------------------------------------------------------------------------
  -- 8. Daily Pulse Attendance Report (Exact Equality Across All Summary Fields)
  -- -------------------------------------------------------------------------
  SET LOCAL ROLE service_role;
  v_report := app.read_event_attendance_report(7);
  RESET ROLE;

  IF coalesce((v_report#>>'{summary,totalOccurrences}')::int, -1) IS DISTINCT FROM 4
     OR coalesce((v_report#>>'{summary,firedCount}')::int, -1) IS DISTINCT FROM 2
     OR coalesce((v_report#>>'{summary,firedOrganicCount}')::int, -1) IS DISTINCT FROM 0
     OR coalesce((v_report#>>'{summary,firedWithAiFillCount}')::int, -1) IS DISTINCT FROM 2
     OR coalesce((v_report#>>'{summary,canceledCount}')::int, -1) IS DISTINCT FROM 2
     OR coalesce((v_report#>>'{summary,failedZeroHumansCount}')::int, -1) IS DISTINCT FROM 2
     OR coalesce((v_report#>>'{summary,totalSystemAiBotsFilled}')::int, -1) IS DISTINCT FROM 9
     OR coalesce((v_report#>>'{summary,totalUnreadyKicked}')::int, -1) IS DISTINCT FROM 6
     OR coalesce((v_report#>>'{summary,totalHumanEntrants}')::int, -1) IS DISTINCT FROM 7
     OR coalesce((v_report#>>'{summary,uniqueHumanAccounts}')::int, -1) IS DISTINCT FROM 7
     OR coalesce(jsonb_array_length(v_report->'aiFilledEvents'), -1) IS DISTINCT FROM 2
     OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(v_report->'unfiredSlots') u WHERE u->>'slotKey' = 'j2-empty-0h' AND (u->>'canceled')::int = 1 AND (u->>'aiBotsFilled')::int = 0)
     OR NOT EXISTS (SELECT 1 FROM jsonb_array_elements(v_report->'unfiredSlots') u WHERE u->>'slotKey' = 'j2-all-unready' AND (u->>'canceled')::int = 1 AND (u->>'aiBotsFilled')::int = 0) THEN
    RAISE EXCEPTION 'Daily Pulse attendance report exact summary mismatch: %', v_report;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 8 Daily Pulse attendance report exact equality verified (total=4, firedWithAi=2, failedZeroHumans=2, aiBots=9, unreadyKicked=6, humans=7)';
END $journey2$;
