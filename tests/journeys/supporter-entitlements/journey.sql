-- Journey 4: Supporter Entitlements & Custom Cards Full-System E2E
-- Executes against a freshly migrated Postgres 17 database using real production RPCs
-- across real roles (anon, authenticated, service_role, owner).

\set ON_ERROR_STOP on

DO $journey4$
DECLARE
  -- Accounts
  v_sup_sub uuid := gen_random_uuid();
  v_rival_sub uuid := gen_random_uuid();
  v_back uuid;
  v_sleeve uuid;
  v_dice uuid;
  v_sup_sess uuid := gen_random_uuid();
  v_rival_sess uuid := gen_random_uuid();
  v_sup_claims text;
  v_rival_claims text;
  v_sup uuid;
  v_rival uuid;

  -- Tiers
  v_tier_ids uuid[] := ARRAY[
    gen_random_uuid(), gen_random_uuid(), gen_random_uuid(), gen_random_uuid(), gen_random_uuid()
  ];
  v_tier_refs text[] := ARRAY[
    'j4-tier-initiate', 'j4-tier-adept', 'j4-tier-mage', 'j4-tier-archmage', 'j4-tier-benefactor'
  ];
  v_tier_names text[] := ARRAY[
    'Initiate', 'Adept', 'Mage', 'Archmage', 'Benefactor'
  ];

  -- Patreon OAuth + Refresh
  v_campaign text := 'campaign-j4-' || replace(gen_random_uuid()::text, '-', '');
  v_client text := 'client-j4-' || replace(gen_random_uuid()::text, '-', '');
  v_user_ref text := 'patreon-user-' || replace(gen_random_uuid()::text, '-', '');
  v_member_ref text := 'patreon-member-' || replace(gen_random_uuid()::text, '-', '');
  v_terms jsonb;
  v_oauth_proof jsonb;
  v_oauth_req uuid := gen_random_uuid();
  v_state_hash text := repeat(replace(gen_random_uuid()::text, '-', ''), 2);
  v_code_hash text := repeat(replace(gen_random_uuid()::text, '-', ''), 2);
  v_claim_hash text := repeat(replace(gen_random_uuid()::text, '-', ''), 2);
  v_assoc_id uuid;
  v_ticket jsonb;
  v_stale_ticket jsonb;
  v_refresh_proof jsonb;

  -- Tier-walk arrays
  v_step_idx integer;
  v_expected_adv integer[] := ARRAY[3, 8, 20, 60, NULL];
  v_expected_unlimited boolean[] := ARRAY[false, false, false, false, true];
  v_expected_basic_cap integer[] := ARRAY[35, 50, 75, 120, 250];
  v_expected_cc_access boolean[] := ARRAY[false, true, true, true, true];
  v_utc_day date := (clock_timestamp() AT TIME ZONE 'UTC')::date;

  -- Lobby for live Basic Bot cooldown check across tier upgrade
  v_format_id uuid;
  v_pool_set uuid;
  v_pool_card uuid;
  v_pool_print uuid;
  v_pool_deck uuid;
  v_pool_rev uuid;
  v_legality_id uuid;
  v_profile_id uuid;
  v_event_id uuid;
  v_open_room_id uuid;
  v_open_room_id2 uuid;
  v_col_room_id uuid;

  -- Financial & Cosmetics
  v_payment_ref text := 'j4-pay-' || gen_random_uuid()::text;
  v_fin_proof jsonb;
  v_fin_rev_proof jsonb;
  v_payment_id uuid;

  -- Custom Cards
  v_cc_payload jsonb;
  v_cc_payload_v2 jsonb;
  v_cc_req1 uuid := gen_random_uuid();
  v_cc_id uuid;
  v_cc_rev1 uuid;
  v_cc_rev2 uuid;
  v_cc_arch_req uuid := gen_random_uuid();
  v_cc_ref_id uuid;
  v_cc_ref_rev uuid;
  v_cc_deck_id uuid;
  v_bot_seat_id uuid;
  v_adv_bot_id uuid;

  -- Scratch
  v_res jsonb;
  v_res2 jsonb;
  v_res_sanitized text;
  v_cnt bigint;
  v_rls_count integer;
  v_dup_count integer;
  v_fn record;
  v_tc_count bigint;
  v_i integer;
BEGIN
  -- =========================================================================
  -- STEP 1: Security Matrix, RLS/Overload Invariants, Accounts & 5 Tiers
  -- =========================================================================
  FOR v_fn IN
    SELECT * FROM (VALUES
      ('app.start_patreon_link(uuid,uuid,uuid,text,jsonb)', false, false, true),
      ('app.claim_patreon_link(uuid,uuid,uuid,text,text,text)', false, false, true),
      ('app.complete_patreon_link(uuid,uuid,uuid,text,text,text,jsonb)', false, false, true),
      ('app.read_patreon_refresh(uuid)', false, false, true),
      ('app.commit_patreon_refresh(uuid,jsonb,jsonb)', false, false, true),
      ('app.commit_patreon_financial(text,jsonb)', false, false, false),
      ('app.basic_ai_daily_cap_for_account(uuid)', false, false, false),
      ('app.create_custom_card_command(uuid,uuid,uuid,jsonb)', false, false, true),
      ('app.save_custom_card_revision_command(uuid,uuid,uuid,uuid,uuid,jsonb)', false, false, true),
      ('app.archive_custom_card_command(uuid,uuid,uuid,uuid,boolean)', false, false, true),
      ('app.delete_custom_card_command(uuid,uuid,uuid,uuid)', false, false, true),
      ('app.read_my_patreon_status()', false, true, false),
      ('app.read_my_ai_quota()', false, true, false),
      ('app.read_my_custom_cards(uuid,integer,boolean,text)', false, true, false),
      ('app.update_room_options(uuid,uuid,text,boolean,integer,boolean,boolean)', false, true, false)
    ) AS t(sig, exp_anon, exp_auth, exp_svc)
  LOOP
    IF has_function_privilege('anon', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_anon THEN
      RAISE EXCEPTION 'GRANT mismatch for anon on %', v_fn.sig;
    END IF;
    IF has_function_privilege('authenticated', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_auth THEN
      RAISE EXCEPTION 'GRANT mismatch for authenticated on %', v_fn.sig;
    END IF;
    IF has_function_privilege('service_role', v_fn.sig, 'EXECUTE') IS DISTINCT FROM v_fn.exp_svc THEN
      RAISE EXCEPTION 'GRANT mismatch for service_role on %', v_fn.sig;
    END IF;
  END LOOP;

  -- FORCE RLS on all 5 custom-card tables + Patreon membership/payment
  SELECT count(*) INTO v_rls_count
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
  WHERE n.nspname = 'app'
    AND c.relname IN (
      'custom_card', 'custom_card_revision', 'custom_card_revision_art',
      'deck_custom_entry', 'match_revealed_custom_card',
      'patreon_membership', 'patreon_payment'
    )
    AND c.relrowsecurity = true
    AND c.relforcerowsecurity = true;
  IF v_rls_count IS DISTINCT FROM 7 THEN
    RAISE EXCEPTION 'Expected FORCE RLS on all 7 supporter/custom-card tables, got %', v_rls_count;
  END IF;

  -- Zero PostgREST PGRST203 overload ambiguity
  SELECT count(*) INTO v_dup_count
  FROM (
    SELECT p.proname
    FROM pg_proc p
    JOIN pg_namespace n ON n.oid = p.pronamespace
    WHERE n.nspname = 'app'
      AND p.proname IN ('save_deck_command', 'save_deck_contents', 'deck_face_card_json', 'update_room_options', 'read_my_ai_quota', 'read_my_patreon_status')
    GROUP BY p.proname
    HAVING count(*) > 1
  ) dups;
  IF v_dup_count IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'Duplicate SQL overloads detected (PGRST203 hazard): %', v_dup_count;
  END IF;

  -- anon has ZERO table SELECT on supporter / custom card tables; authenticated has zero direct DML
  IF has_table_privilege('anon', 'app.custom_card', 'SELECT')
     OR has_table_privilege('anon', 'app.custom_card_revision', 'SELECT')
     OR has_table_privilege('anon', 'app.custom_card_revision_art', 'SELECT')
     OR has_table_privilege('anon', 'app.patreon_membership', 'SELECT')
     OR has_table_privilege('anon', 'app.patreon_payment', 'SELECT')
     OR has_table_privilege('authenticated', 'app.custom_card_revision_art', 'SELECT')
     OR has_table_privilege('authenticated', 'app.match_revealed_custom_card', 'SELECT')
     OR has_table_privilege('authenticated', 'app.custom_card', 'INSERT')
     OR has_table_privilege('authenticated', 'app.patreon_membership', 'UPDATE') THEN
    RAISE EXCEPTION 'Table privilege isolation violated for anon/authenticated on custom-card or Patreon tables';
  END IF;

  -- Open Play isolation CHECK constraints present
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'deck_face_card_mutual_exclusivity')
     OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'room_allow_custom_cards_open_only')
     OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'room_share_host_decks_open_only')
     OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'match_allow_custom_cards_open_only')
     OR NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'match_share_host_decks_open_only') THEN
    RAISE EXCEPTION 'Missing Open Play custom-card CHECK constraints';
  END IF;

  -- Register Supporter & Rival via real production RPC
  SELECT id INTO STRICT v_back FROM app.cosmetic WHERE kind = 'back' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_sleeve FROM app.cosmetic WHERE kind = 'sleeve' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_dice FROM app.cosmetic WHERE kind = 'dice' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;

  INSERT INTO auth.users (id, email) VALUES
    (v_sup_sub, 'j4-supporter-' || left(md5(v_sup_sub::text), 8) || '@spellwake.test'),
    (v_rival_sub, 'j4-rival-' || left(md5(v_rival_sub::text), 8) || '@spellwake.test');
  PERFORM test_fixture.seed_auth_authority(v_sup_sub, v_sup_sess);
  PERFORM test_fixture.seed_auth_authority(v_rival_sub, v_rival_sess);
  v_sup_claims := test_fixture.claims_for_subject(v_sup_sub)::text;
  v_rival_claims := test_fixture.claims_for_subject(v_rival_sub)::text;

  SET LOCAL ROLE service_role;
  v_res := app.register_account_command(v_sup_sub, v_sup_sess, 'J4Sup' || left(md5(v_sup_sub::text), 6), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Supporter registration failed: %', v_res;
  END IF;
  v_sup := (v_res#>>'{data,accountId}')::uuid;

  v_res := app.register_account_command(v_rival_sub, v_rival_sess, 'J4Rival' || left(md5(v_rival_sub::text), 6), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Rival registration failed: %', v_res;
  END IF;
  v_rival := (v_res#>>'{data,accountId}')::uuid;
  RESET ROLE;

  -- Seed all 5 official Patreon supporter tiers and verify tg_sync_patreon_tier_cosmetics
  -- auto-populates exact cumulative tier_cosmetic counts (4, 8, 12, 16, 20).
  FOR v_i IN 1..5 LOOP
    INSERT INTO app.supporter_tier (id, patreon_tier_ref, name, rank)
    VALUES (v_tier_ids[v_i], v_tier_refs[v_i], v_tier_names[v_i], v_i);
    SELECT count(*) INTO v_tc_count FROM app.tier_cosmetic WHERE tier_id = v_tier_ids[v_i];
    IF v_tc_count IS DISTINCT FROM (v_i * 4) THEN
      RAISE EXCEPTION 'Expected % cumulative tier_cosmetic rows for tier rank %, got %',
        (v_i * 4), v_i, v_tc_count;
    END IF;
  END LOOP;

  RAISE NOTICE 'JOURNEY_PASS: Step 1 15-RPC GRANT matrix, FORCE RLS, overload/CHECK invariants, 2 accounts, and 5 auto-synced Patreon tiers (4..20 cosmetics) verified';

  -- =========================================================================
  -- STEP 2: Free Baseline & Patreon OAuth Link Lifecycle + Privacy Isolation
  -- =========================================================================
  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_patreon_status();
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (v_res->'data'->>'linked')::boolean IS DISTINCT FROM false
     OR (v_res->'data'->>'active')::boolean IS DISTINCT FROM false
     OR (v_res->'data'->>'supporter')::boolean IS DISTINCT FROM false
     OR v_res->'data'->'tier' IS DISTINCT FROM 'null'::jsonb THEN
    RAISE EXCEPTION 'Free baseline patreon status unexpected: %', v_res;
  END IF;

  v_res := app.read_my_ai_quota();
  v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR v_res->'data'->>'tierName' IS DISTINCT FROM 'Free'
     OR (v_res->'data'->>'dailyLimit')::integer IS DISTINCT FROM 3
     OR (v_res->'data'->>'displayUnlimited')::boolean IS DISTINCT FROM false
     OR (v_res->'data'->>'basicCooldown')::boolean IS DISTINCT FROM false
     OR v_res_sanitized ~ '\y(35|50|75|120|250)\y' THEN
    RAISE EXCEPTION 'Free baseline AI quota unexpected or leaked cap: %', v_res;
  END IF;
  RESET ROLE;

  IF app.account_has_custom_cards_access(v_sup) IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Free account must NOT have custom cards play access';
  END IF;

  -- Real Patreon OAuth link flow: start (+replay +conflict) -> claim (+conflict) -> complete (+replay)
  v_terms := jsonb_build_object(
    'version', 1,
    'campaignId', v_campaign,
    'clientId', v_client,
    'redirectUri', 'https://spellwake.example.invalid/auth/patreon'
  );
  v_oauth_proof := jsonb_build_object(
    'version', 1,
    'source', 'patreon-v2-identity-member-v1',
    'campaignId', v_campaign,
    'userId', v_user_ref,
    'memberId', v_member_ref,
    'identityHash', repeat(replace(gen_random_uuid()::text, '-', ''), 2),
    'memberHash', repeat(replace(gen_random_uuid()::text, '-', ''), 2),
    'entitledTierIds', '[]'::jsonb
  );

  SET LOCAL ROLE service_role;
  v_res := app.start_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_terms);
  v_res2 := app.start_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_terms);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'start_patreon_link failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  -- Different state hash on same request must conflict
  v_res := app.start_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, repeat('a', 64), v_terms);
  IF v_res->'data'->>'request' IS DISTINCT FROM 'conflict' THEN
    RAISE EXCEPTION 'Expected state conflict on start_patreon_link, got %', v_res;
  END IF;

  v_res := app.claim_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_code_hash, v_claim_hash);
  IF (v_res->'data'->>'mayExchange')::boolean IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'claim_patreon_link must allow exchange: %', v_res;
  END IF;
  -- Competing claim nonce must be rejected
  v_res := app.claim_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_code_hash, repeat('b', 64));
  IF (v_res->'data'->>'mayExchange')::boolean IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Competing claim_patreon_link nonce must not exchange: %', v_res;
  END IF;

  v_res := app.complete_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_code_hash, v_claim_hash, v_oauth_proof);
  v_res2 := app.complete_patreon_link(v_sup_sub, v_sup_sess, v_oauth_req, v_state_hash, v_code_hash, v_claim_hash, v_oauth_proof);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'complete_patreon_link failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  v_assoc_id := (v_res->'data'->>'resourceId')::uuid;
  RESET ROLE;

  -- Authenticated Supporter now sees linked=true, active=false; Rival sees linked=false
  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_patreon_status();
  IF (v_res->'data'->>'linked')::boolean IS DISTINCT FROM true
     OR (v_res->'data'->>'active')::boolean IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Linked unentitled supporter status mismatch: %', v_res;
  END IF;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_rival_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_patreon_status();
  IF (v_res->'data'->>'linked')::boolean IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Rival must NOT see Supporter Patreon association: %', v_res;
  END IF;
  RESET ROLE;

  RAISE NOTICE 'JOURNEY_PASS: Step 2 Free baseline, Patreon OAuth start/claim/complete (+replay +conflict guards), and cross-account isolation verified';

  -- =========================================================================
  -- STEP 3: Full 5-Tier Walk + Silent Basic & Advanced AI Cap Boundary Checks
  -- =========================================================================
  SELECT id INTO STRICT v_format_id FROM app.format WHERE key = 'standard' LIMIT 1;

  -- Lobby admission requires a published, legal bot deck.
  INSERT INTO app.card_set(external_set_ref,name) VALUES(gen_random_uuid()::text,'Bot pool') RETURNING id INTO v_pool_set;
  INSERT INTO app.card_definition(oracle_ref,name,type_line) VALUES(gen_random_uuid()::text,'Mountain','Basic Land — Mountain')
    RETURNING id INTO v_pool_card;
  INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish)
    VALUES(v_pool_card,v_pool_set,gen_random_uuid()::text,'common','nonfoil') RETURNING id INTO v_pool_print;
  INSERT INTO app.deck(source_kind,system_pool_ref,source_manifest_ref,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES('system_pool','j4-standard','j4-manifest','open',v_format_id,'Standard bot',v_back,v_sleeve,v_dice)
    RETURNING id INTO v_pool_deck;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
    VALUES(v_pool_deck,1,now()) RETURNING id INTO v_pool_rev;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    VALUES(v_pool_rev,v_pool_card,v_pool_print,'main',60);
  UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=v_pool_rev;
  UPDATE app.deck SET current_revision_id=v_pool_rev WHERE id=v_pool_deck;
  INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
    VALUES(gen_random_uuid()::text,now(),now()) RETURNING id INTO v_legality_id;
  INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
    VALUES(v_pool_card,v_format_id,v_legality_id,'legal');
  UPDATE app.card_definition SET stage2_playable=true WHERE id=v_pool_card;
  INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,
                                       stage2_verified,active,legality_revision_id)
    VALUES(v_pool_deck,'standard','curated_seed','src:'||v_pool_deck,'competitive',true,true,v_legality_id);
  INSERT INTO app.table_profile_revision (
    key, revision_ref, rules_ref, minimum_seats, seat_capacity, admission_qualification_ref,
    min_seats_per_match, max_seats_per_match
  ) VALUES (
    'free_for_all', 'j4-4p-v1', 'rules:ffa-v1', 2, 4, 'j4:profile:4p:qualified', 2, 4
  ) RETURNING id INTO v_profile_id;

  -- Create a user lobby owned by Supporter to test live add_event_ai_bot_seat cooldown unlock across tier upgrade
  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.create_event_lobby(jsonb_build_object(
    'playMode', 'open',
    'visibility', 'invite_only',
    'title', 'J4 Bot Cap Lobby',
    'cardSource', 'constructed',
    'tournamentStructure', 'single_match',
    'tableProfileRevisionId', v_profile_id,
    'formatId', v_format_id,
    'targetSeats', 4,
    'allowAiBots', true
  ));
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_event_lobby failed: %', v_res;
  END IF;
  v_event_id := (v_res->'data'->>'eventId')::uuid;
  RESET ROLE;

  -- Report an online event bot worker so add_event_ai_bot_seat reaches quota checks.
  SET LOCAL ROLE service_role;
  PERFORM app.report_event_worker();
  RESET ROLE;

  FOR v_step_idx IN 1..5 LOOP
    SET LOCAL ROLE service_role;
    v_ticket := app.read_patreon_refresh(v_assoc_id);
    IF v_ticket IS NULL THEN
      RAISE EXCEPTION 'read_patreon_refresh returned null at tier step %', v_step_idx;
    END IF;
    v_stale_ticket := v_ticket;
    v_refresh_proof := jsonb_build_object(
      'version', 1,
      'source', 'patreon-v2-current-member-v1',
      'campaignId', v_campaign,
      'userId', v_user_ref,
      'memberId', v_member_ref,
      'memberHash', repeat(replace(gen_random_uuid()::text, '-', ''), 2),
      'entitledTierIds', jsonb_build_array(v_tier_refs[v_step_idx])
    );
    v_res := app.commit_patreon_refresh(gen_random_uuid(), v_ticket, v_refresh_proof);
    IF v_res->>'outcome' IS DISTINCT FROM 'applied' THEN
      RAISE EXCEPTION 'commit_patreon_refresh failed at tier step %: %', v_step_idx, v_res;
    END IF;
    -- Stale ticket CAS must return superseded
    v_res2 := app.commit_patreon_refresh(gen_random_uuid(), v_stale_ticket, v_refresh_proof);
    IF v_res2->>'outcome' IS DISTINCT FROM 'superseded' THEN
      RAISE EXCEPTION 'Stale refresh ticket must be superseded at tier step %, got %', v_step_idx, v_res2;
    END IF;
    RESET ROLE;

    -- Verify private basic cap helper & custom cards access gate
    IF app.basic_ai_daily_cap_for_account(v_sup) IS DISTINCT FROM v_expected_basic_cap[v_step_idx] THEN
      RAISE EXCEPTION 'Basic cap mismatch at rank %: expected %, got %',
        v_step_idx, v_expected_basic_cap[v_step_idx], app.basic_ai_daily_cap_for_account(v_sup);
    END IF;
    IF app.account_has_custom_cards_access(v_sup) IS DISTINCT FROM v_expected_cc_access[v_step_idx] THEN
      RAISE EXCEPTION 'Custom cards access mismatch at rank %: expected %, got %',
        v_step_idx, v_expected_cc_access[v_step_idx], app.account_has_custom_cards_access(v_sup);
    END IF;

    -- Test exact silent Basic cap boundary: cap - 1 -> basicCooldown = false
    INSERT INTO app.ai_usage_daily (account_id, usage_day, used_matches, used_advanced_seats, used_basic_matches)
    VALUES (v_sup, v_utc_day, 0, 0, v_expected_basic_cap[v_step_idx] - 1)
    ON CONFLICT (account_id, usage_day) DO UPDATE
      SET used_basic_matches = EXCLUDED.used_basic_matches, updated_at = clock_timestamp();

    PERFORM set_config('request.jwt.claims', v_sup_claims, true);
    SET LOCAL ROLE authenticated;
    v_res := app.read_my_patreon_status();
    IF (v_res->'data'->>'active')::boolean IS DISTINCT FROM true
       OR (v_res->'data'->>'supporter')::boolean IS DISTINCT FROM true
       OR (v_res->'data'->'tier'->>'rank')::integer IS DISTINCT FROM v_step_idx
       OR v_res->'data'->'tier'->>'name' IS DISTINCT FROM v_tier_names[v_step_idx] THEN
      RAISE EXCEPTION 'read_my_patreon_status mismatch at rank %: %', v_step_idx, v_res;
    END IF;

    v_res := app.read_my_ai_quota();
    v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
    IF v_res->>'status' IS DISTINCT FROM 'success'
       OR v_res->'data'->>'tierName' IS DISTINCT FROM v_tier_names[v_step_idx]
       OR (v_step_idx < 5 AND (v_res->'data'->>'dailyLimit')::integer IS DISTINCT FROM v_expected_adv[v_step_idx])
       OR (v_step_idx = 5 AND (NOT (v_res->'data' ? 'dailyLimit') OR v_res->'data'->'dailyLimit' IS DISTINCT FROM 'null'::jsonb))
       OR (v_res->'data'->>'displayUnlimited')::boolean IS DISTINCT FROM v_expected_unlimited[v_step_idx]
       OR (v_res->'data'->>'basicCooldown')::boolean IS DISTINCT FROM false
       OR v_res_sanitized ~ '\y(35|50|75|120|250)\y' THEN
      RAISE EXCEPTION 'read_my_ai_quota (cap-1) mismatch or leaked cap at rank %: %', v_step_idx, v_res;
    END IF;

    -- At Rank 1 (Initiate): verify supporter=true STILL cannot enable allow_custom_cards on Open Play room!
    IF v_step_idx = 1 THEN
      RESET ROLE;
      SET LOCAL ROLE service_role;
      v_res := app.create_room_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_format_id, v_profile_id, 'open', false, 'private');
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'create_room_command (Initiate open) failed: %', v_res;
      END IF;
      v_open_room_id := (v_res->'data'->>'resourceId')::uuid;
      RESET ROLE;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
      v_res := app.update_room_options(v_open_room_id, NULL, NULL, NULL, NULL, true, false);
      IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res::text NOT ILIKE '%supporter%' THEN
        RAISE EXCEPTION 'Rank 1 Initiate must NOT unlock Open Play allow_custom_cards: %', v_res;
      END IF;
    END IF;

    -- Live check at rank 2 (Adept): with used_basic_matches = 35 (which was blocked at Initiate!),
    -- upgrading to Adept immediately unlocks adding a Basic Bot seat (then remove it so seat 1 stays open!).
    IF v_step_idx = 2 THEN
      RESET ROLE;
      UPDATE app.ai_usage_daily SET used_basic_matches = 35 WHERE account_id = v_sup AND usage_day = v_utc_day;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
      v_res := app.add_event_ai_bot_seat(v_event_id, 'normal', NULL, NULL, 1);
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'Upgrading to Adept (cap 50) must unlock Basic Bot at 35 used, got %', v_res;
      END IF;
      v_bot_seat_id := (v_res->'data'->>'participantId')::uuid;
      RESET ROLE;
      DELETE FROM app.event_participant WHERE id = v_bot_seat_id;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
    END IF;
    RESET ROLE;

    -- Benefactor (rank 5): verify silent Advanced hard cap (249 -> remainingToday null; 250 -> remainingToday 0, zero '250' leak!)
    IF v_step_idx = 5 THEN
      UPDATE app.ai_usage_daily SET used_advanced_seats = 249 WHERE account_id = v_sup AND usage_day = v_utc_day;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
      v_res := app.read_my_ai_quota();
      v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
      IF v_res->'data'->'remainingToday' IS DISTINCT FROM 'null'::jsonb OR v_res_sanitized ~ '\y250\y' THEN
        RAISE EXCEPTION 'Benefactor at 249 advanced seats must have remainingToday=null without leaking 250: %', v_res;
      END IF;
      RESET ROLE;
      UPDATE app.ai_usage_daily SET used_advanced_seats = 250 WHERE account_id = v_sup AND usage_day = v_utc_day;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
      v_res := app.read_my_ai_quota();
      v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
      IF (v_res->'data'->>'remainingToday')::integer IS DISTINCT FROM 0 OR v_res_sanitized ~ '\y250\y' THEN
        RAISE EXCEPTION 'Benefactor at 250 advanced seats must hit hard cap (remainingToday=0) without leaking 250: %', v_res;
      END IF;
      RESET ROLE;
      UPDATE app.ai_usage_daily SET used_advanced_seats = 0 WHERE account_id = v_sup AND usage_day = v_utc_day;
    END IF;

    -- Now set used_basic_matches = cap -> basicCooldown MUST flip to true & block add_event_ai_bot_seat on an OPEN seat WITHOUT leaking cap number!
    UPDATE app.ai_usage_daily
    SET used_basic_matches = v_expected_basic_cap[v_step_idx], updated_at = clock_timestamp()
    WHERE account_id = v_sup AND usage_day = v_utc_day;

    PERFORM set_config('request.jwt.claims', v_sup_claims, true);
    SET LOCAL ROLE authenticated;
    v_res := app.read_my_ai_quota();
    v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
    IF (v_res->'data'->>'basicCooldown')::boolean IS DISTINCT FROM true
       OR v_res_sanitized ~ '\y(35|50|75|120|250)\y' THEN
      RAISE EXCEPTION 'read_my_ai_quota (at cap) must set basicCooldown=true without leaking cap at rank %: %', v_step_idx, v_res;
    END IF;

    v_res := app.add_event_ai_bot_seat(v_event_id, 'normal', NULL, NULL, 1);
    v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
    IF v_res->>'status' IS DISTINCT FROM 'fail'
       OR (v_res::text NOT ILIKE '%tomorrow%' AND v_res::text NOT ILIKE '%cooldown%' AND NOT (v_res->'data' ? 'aiQuota') AND NOT (v_res->'data' ? 'ai_quota') AND NOT (v_res->'data' ? 'basicBot'))
       OR v_res_sanitized ~ '\y(35|50|75|120|250)\y' THEN
      RAISE EXCEPTION 'add_event_ai_bot_seat at cap must fail with cooldown reason (NOT seat collision!) and zero cap leak at rank %: %', v_step_idx, v_res;
    END IF;

    -- Also verify set_event_ai_bot_tier('normal') is blocked while Basic Bots are cooling down (test at rank 3 Mage)!
    IF v_step_idx = 3 THEN
      v_res := app.add_event_ai_bot_seat(v_event_id, 'advanced', NULL, NULL, 2);
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'Adding Advanced bot while Basic is cooling down must still succeed: %', v_res;
      END IF;
      v_adv_bot_id := (v_res->'data'->>'participantId')::uuid;
      v_res := app.set_event_ai_bot_tier(v_event_id, v_adv_bot_id, 'normal');
      v_res_sanitized := regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi');
      IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res_sanitized ~ '\y(35|50|75|120|250)\y' THEN
        RAISE EXCEPTION 'set_event_ai_bot_tier(normal) during basic cooldown must fail without cap leak: %', v_res;
      END IF;
      RESET ROLE;
      DELETE FROM app.event_participant WHERE id = v_adv_bot_id;
      PERFORM set_config('request.jwt.claims', v_sup_claims, true);
      SET LOCAL ROLE authenticated;
    END IF;
    RESET ROLE;
  END LOOP;

  -- Reset daily usage for clean subsequent checks
  UPDATE app.ai_usage_daily SET used_basic_matches = 0 WHERE account_id = v_sup AND usage_day = v_utc_day;

  RAISE NOTICE 'JOURNEY_PASS: Step 3 full 5-tier Patreon refresh walk (Initiate..Benefactor), CAS supersede, silent Basic cap scaling (35/50/75/120/250), Advanced quota scaling (3/8/20/60/Unlimited), and zero cap leakage verified';

  -- =========================================================================
  -- STEP 4: Patreon Financial Payment -> Cumulative Cosmetic Grants -> Reversal
  -- =========================================================================
  -- Commit a paid financial observation for Mage (Rank 3 = 12 cumulative cosmetics: Tier 1+2+3).
  v_fin_proof := jsonb_build_object(
    'family', 'patreon-financial-v1',
    'occurrenceRef', 'paid:' || v_payment_ref,
    'memberRef', v_member_ref,
    'paymentRef', v_payment_ref,
    'tierRef', v_tier_refs[3],
    'initiatedAt', '2026-10-01T00:00:00.000000Z',
    'paidAt', '2026-10-01T00:00:00.000000Z',
    'occurredAt', '2026-10-01T00:00:00.000000Z',
    'state', 'paid',
    'amountMinor', '1500',
    'currency', 'usd',
    'bodyHash', encode(sha256(convert_to('paid:' || v_payment_ref, 'UTF8')), 'hex'),
    'evidenceRef', 'j4:financial:paid:' || v_payment_ref
  );

  -- commit_patreon_financial is owner-only (verified above via GRANT matrix)
  v_res := app.commit_patreon_financial(gen_random_uuid()::text, v_fin_proof);
  v_res2 := app.commit_patreon_financial(gen_random_uuid()::text, v_fin_proof);

  IF v_res->>'disposition' IS DISTINCT FROM 'applied'
     OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'commit_patreon_financial paid failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  v_payment_id := (v_res->>'paymentId')::uuid;

  SELECT count(*) INTO v_cnt
  FROM app.cosmetic_grant
  WHERE account_id = v_sup AND patreon_payment_id = v_payment_id AND state = 'active';
  IF v_cnt IS DISTINCT FROM 12 THEN
    RAISE EXCEPTION 'Expected 12 active cumulative Mage cosmetics, got %', v_cnt;
  END IF;

  -- Verify Tier 1 (..0001) and Tier 3 (..0012) granted, Tier 4 (..0013) NOT granted
  IF NOT EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = v_sup AND cosmetic_id = 'e0000006-0001-4000-8000-000000000001'::uuid AND state = 'active')
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = v_sup AND cosmetic_id = 'e0000006-0001-4000-8000-000000000012'::uuid AND state = 'active')
     OR EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = v_sup AND cosmetic_id = 'e0000006-0001-4000-8000-000000000013'::uuid AND state = 'active') THEN
    RAISE EXCEPTION 'Cumulative Mage tier cosmetic boundaries violated';
  END IF;

  -- Reverse payment -> all 12 grants revoked cleanly!
  v_fin_rev_proof := jsonb_build_object(
    'family', 'patreon-financial-v1',
    'occurrenceRef', 'rev:' || v_payment_ref,
    'memberRef', v_member_ref,
    'paymentRef', v_payment_ref,
    'tierRef', v_tier_refs[3],
    'initiatedAt', '2026-10-01T00:00:00.000000Z',
    'paidAt', '2026-10-01T00:00:00.000000Z',
    'occurredAt', '2026-10-02T00:00:00.000000Z',
    'state', 'reversed',
    'amountMinor', '1500',
    'currency', 'usd',
    'bodyHash', encode(sha256(convert_to('rev:' || v_payment_ref, 'UTF8')), 'hex'),
    'evidenceRef', 'j4:financial:rev:' || v_payment_ref
  );

  v_res := app.commit_patreon_financial(gen_random_uuid()::text, v_fin_rev_proof);

  IF v_res->>'state' IS DISTINCT FROM 'reversed' THEN
    RAISE EXCEPTION 'commit_patreon_financial reversal failed: %', v_res;
  END IF;
  SELECT count(*) INTO v_cnt
  FROM app.cosmetic_grant
  WHERE account_id = v_sup AND patreon_payment_id = v_payment_id AND state = 'active';
  IF v_cnt IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'Expected 0 active cosmetics after payment reversal, got %', v_cnt;
  END IF;
  SELECT count(*) INTO v_cnt
  FROM app.cosmetic_grant
  WHERE account_id = v_sup AND patreon_payment_id = v_payment_id AND state = 'revoked';
  IF v_cnt IS DISTINCT FROM 12 THEN
    RAISE EXCEPTION 'Expected 12 revoked cosmetics after payment reversal, got %', v_cnt;
  END IF;

  -- Reversal terminality: a NEW late paid occurrence for the same payment MUST NOT reactivate cosmetics!
  v_res := app.commit_patreon_financial(
    gen_random_uuid()::text,
    v_fin_proof || jsonb_build_object(
      'occurrenceRef', 'late-paid:' || v_payment_ref,
      'occurredAt', '2026-10-01T00:00:00.000000Z',
      'bodyHash', encode(sha256(convert_to('late-paid:' || v_payment_ref, 'UTF8')), 'hex'),
      'evidenceRef', 'j4:financial:late-paid:' || v_payment_ref
    )
  );
  IF v_res->>'state' IS DISTINCT FROM 'reversed'
     OR EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = v_sup AND patreon_payment_id = v_payment_id AND state = 'active') THEN
    RAISE EXCEPTION 'Reversal terminality violated by late paid occurrence: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 4 Patreon financial payment (+replay), 12 cumulative Mage tier cosmetics, reversal revocation, and reversal terminality verified';

  -- =========================================================================
  -- STEP 5: Custom Card Vault Lifecycle, RLS Isolation & Open Play Patron Gate
  -- =========================================================================
  -- Create Open Play room while Supporter is Benefactor (Rank 5) -> enabling allowCustomCards & shareHostDecks SUCCEEDS!
  SET LOCAL ROLE service_role;
  v_res := app.create_room_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_format_id, v_profile_id, 'open', false, 'private');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_room_command (open) failed: %', v_res;
  END IF;
  v_open_room_id := (v_res->'data'->>'resourceId')::uuid;

  v_res := app.create_room_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_format_id, v_profile_id, 'collection', false, 'private');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_room_command (collection) failed: %', v_res;
  END IF;
  v_col_room_id := (v_res->'data'->>'resourceId')::uuid;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.update_room_options(v_open_room_id, NULL, NULL, NULL, NULL, true, true);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Active Patron must be allowed to enable custom cards + shareHostDecks on Open Play room: %', v_res;
  END IF;

  -- Collection room MUST reject allow_custom_cards even for Benefactor!
  v_res := app.update_room_options(v_col_room_id, NULL, NULL, NULL, NULL, true, NULL);
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Collection room must reject allow_custom_cards even for Benefactor: %', v_res;
  END IF;
  RESET ROLE;

  -- Downgrade Supporter back to Free (entitledTierIds = []) via real commit_patreon_refresh
  SET LOCAL ROLE service_role;
  v_ticket := app.read_patreon_refresh(v_assoc_id);
  v_refresh_proof := jsonb_build_object(
    'version', 1,
    'source', 'patreon-v2-current-member-v1',
    'campaignId', v_campaign,
    'userId', v_user_ref,
    'memberId', v_member_ref,
    'memberHash', repeat(replace(gen_random_uuid()::text, '-', ''), 2),
    'entitledTierIds', '[]'::jsonb
  );
  v_res := app.commit_patreon_refresh(gen_random_uuid(), v_ticket, v_refresh_proof);
  IF v_res->>'outcome' IS DISTINCT FROM 'applied' THEN
    RAISE EXCEPTION 'Downgrade commit_patreon_refresh failed: %', v_res;
  END IF;

  -- Create a second Open Play room now that Supporter is Free
  v_res := app.create_room_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_format_id, v_profile_id, 'open', false, 'private');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_room_command (open #2) failed: %', v_res;
  END IF;
  v_open_room_id2 := (v_res->'data'->>'resourceId')::uuid;
  RESET ROLE;

  -- Verify downgrade immediately reverts caps (Advanced=3, Silent Basic=35) and blocks Patron play-gate!
  IF app.basic_ai_daily_cap_for_account(v_sup) IS DISTINCT FROM 35
     OR app.account_has_custom_cards_access(v_sup) IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Downgrade to Free did not revert basic cap (35) or custom cards access (false)';
  END IF;

  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_ai_quota();
  IF v_res->'data'->>'tierName' IS DISTINCT FROM 'Free'
     OR (v_res->'data'->>'dailyLimit')::integer IS DISTINCT FROM 3
     OR (v_res->'data'->>'displayUnlimited')::boolean IS DISTINCT FROM false THEN
    RAISE EXCEPTION 'Downgrade read_my_ai_quota did not revert to Free (3): %', v_res;
  END IF;

  v_res := app.update_room_options(v_open_room_id2, NULL, NULL, NULL, NULL, true, false);
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Downgraded Free account must NOT be able to enable allow_custom_cards on Open Play room: %', v_res;
  END IF;
  RESET ROLE;

  -- Custom Card Studio vault authoring remains open even as Free:
  -- create (+replay) -> save revision (+stale rev reject) -> read_my_custom_cards (owner sees, Rival sees 0) -> archive -> delete
  v_cc_payload := jsonb_build_object(
    'name', 'Aether Wisp',
    'layout', 'normal',
    'rarity', 'uncommon',
    'rulesSha256', repeat('1', 64),
    'compilerRevision', 'custom-cards-v1',
    'facesRules', jsonb_build_array(jsonb_build_object('name', 'Aether Wisp', 'typeLine', 'Creature — Spirit', 'oracleText', 'Flying')),
    'visualFrameAccents', jsonb_build_array('U'),
    'flavorTexts', jsonb_build_array('Drifts between planes.'),
    'stage1Parsed', true,
    'stage2Playable', true
  );
  v_cc_payload_v2 := v_cc_payload || jsonb_build_object(
    'name', 'Aether Wisp Awakened',
    'rulesSha256', repeat('2', 64)
  );

  SET LOCAL ROLE service_role;
  v_res := app.create_custom_card_command(v_sup_sub, v_sup_sess, v_cc_req1, v_cc_payload);
  v_res2 := app.create_custom_card_command(v_sup_sub, v_sup_sess, v_cc_req1, v_cc_payload);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res2 IS DISTINCT FROM v_res THEN
    RAISE EXCEPTION 'create_custom_card_command failed or replay diverged: r1=%, r2=%', v_res, v_res2;
  END IF;
  v_cc_id := (v_res->'data'->>'resourceId')::uuid;
  v_cc_rev1 := (v_res->'data'->>'revisionId')::uuid;

  -- Save revision 2
  v_res := app.save_custom_card_revision_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_id, v_cc_rev1, v_cc_payload_v2);
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (v_res->'data'->>'revisionNumber')::integer IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'save_custom_card_revision_command failed: %', v_res;
  END IF;
  v_cc_rev2 := (v_res->'data'->>'revisionId')::uuid;

  -- Stale expected_revision must fail
  v_res := app.save_custom_card_revision_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_id, v_cc_rev1, v_cc_payload_v2);
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Stale expected_revision must fail save_custom_card_revision_command: %', v_res;
  END IF;
  RESET ROLE;

  -- Owner sees revision 2 via read_my_custom_cards; Rival sees 0 cards and RLS hides Supporter's card
  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_custom_cards(NULL, 20, false, 'Awakened');
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR jsonb_array_length(v_res->'data'->'items') IS DISTINCT FROM 1
     OR v_res->'data'->'items'->0->'currentRevision'->>'name' IS DISTINCT FROM 'Aether Wisp Awakened' THEN
    RAISE EXCEPTION 'Owner read_my_custom_cards mismatch: %', v_res;
  END IF;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_rival_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_custom_cards(NULL, 20, true, NULL);
  IF jsonb_array_length(v_res->'data'->'items') IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'Rival must see 0 custom cards, got %', v_res;
  END IF;
  SELECT count(*) INTO v_cnt FROM app.custom_card WHERE id = v_cc_id;
  IF v_cnt IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'RLS leak: Rival could SELECT Supporter custom_card row';
  END IF;
  RESET ROLE;

  -- Rival IDOR mutation guards: Rival CANNOT mutate Supporter's custom card or room options!
  SET LOCAL ROLE service_role;
  IF app.save_custom_card_revision_command(v_rival_sub, v_rival_sess, gen_random_uuid(), v_cc_id, v_cc_rev2, v_cc_payload_v2)->>'status' IS DISTINCT FROM 'fail'
     OR app.archive_custom_card_command(v_rival_sub, v_rival_sess, gen_random_uuid(), v_cc_id, true)->>'status' IS DISTINCT FROM 'fail'
     OR app.delete_custom_card_command(v_rival_sub, v_rival_sess, gen_random_uuid(), v_cc_id)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY IDOR: Rival was allowed to mutate Supporter custom card!';
  END IF;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_rival_claims, true);
  SET LOCAL ROLE authenticated;
  IF app.update_room_options(v_open_room_id, NULL, NULL, NULL, NULL, false, false)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY IDOR: Rival was allowed to update Supporter room options!';
  END IF;
  RESET ROLE;

  -- Archive (+receipt string envelope check, +replay, +conflict guard) -> unarchive -> delete unreferenced!
  SET LOCAL ROLE service_role;
  v_res := app.archive_custom_card_command(v_sup_sub, v_sup_sess, v_cc_arch_req, v_cc_id, true);
  v_res2 := app.archive_custom_card_command(v_sup_sub, v_sup_sess, v_cc_arch_req, v_cc_id, true);
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR v_res2 IS DISTINCT FROM v_res
     OR jsonb_typeof(v_res->'data'->'archived') IS DISTINCT FROM 'string'
     OR v_res->'data'->>'archived' IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'archive_custom_card_command failed, replay diverged, or violated receipt string envelope: r1=%, r2=%', v_res, v_res2;
  END IF;
  -- Conflicting terms on same requestId MUST return request: conflict
  v_res := app.archive_custom_card_command(v_sup_sub, v_sup_sess, v_cc_arch_req, v_cc_id, false);
  IF v_res->'data'->>'request' IS DISTINCT FROM 'conflict' THEN
    RAISE EXCEPTION 'Expected conflict for opposite p_archived on same requestId, got %', v_res;
  END IF;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_custom_cards(NULL, 20, false, NULL);
  v_res2 := app.read_my_custom_cards(NULL, 20, true, NULL);
  IF jsonb_array_length(v_res->'data'->'items') IS DISTINCT FROM 0
     OR jsonb_array_length(v_res2->'data'->'items') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Archive filter mismatch: active=%, all=%', v_res, v_res2;
  END IF;
  RESET ROLE;

  -- Unarchive round-trip restores card to active vault list!
  SET LOCAL ROLE service_role;
  v_res := app.archive_custom_card_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_id, false);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res->'data'->>'archived' IS DISTINCT FROM 'false' THEN
    RAISE EXCEPTION 'Unarchive round-trip failed: %', v_res;
  END IF;
  RESET ROLE;

  PERFORM set_config('request.jwt.claims', v_sup_claims, true);
  SET LOCAL ROLE authenticated;
  IF jsonb_array_length(app.read_my_custom_cards(NULL, 20, false, NULL)->'data'->'items') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Unarchived card did not reappear in active read_my_custom_cards!';
  END IF;
  RESET ROLE;

  -- Delete unreferenced custom card hard-deletes it
  SET LOCAL ROLE service_role;
  v_res := app.delete_custom_card_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_id);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res->'data'->>'disposition' IS DISTINCT FROM 'deleted' THEN
    RAISE EXCEPTION 'delete_custom_card_command (unreferenced) failed: %', v_res;
  END IF;
  RESET ROLE;

  SELECT count(*) INTO v_cnt FROM app.custom_card WHERE id = v_cc_id;
  IF v_cnt IS DISTINCT FROM 0 THEN
    RAISE EXCEPTION 'delete_custom_card_command did not hard-delete unreferenced custom card';
  END IF;

  -- Deck-referenced custom card delete MUST auto-archive (disposition='archived') rather than hard-delete!
  SET LOCAL ROLE service_role;
  v_res := app.create_custom_card_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_payload);
  v_cc_ref_id := (v_res->'data'->>'resourceId')::uuid;
  v_cc_ref_rev := (v_res->'data'->>'revisionId')::uuid;
  v_res := app.create_deck_command(v_sup_sub, v_sup_sess, gen_random_uuid(), 'J4 Custom Deck', 'open', v_format_id);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'create_deck_command failed: %', v_res; END IF;
  v_cc_deck_id := (v_res->'data'->>'resourceId')::uuid;
  RESET ROLE;

  UPDATE app.deck SET face_custom_card_revision_id = v_cc_ref_rev WHERE id = v_cc_deck_id;

  SET LOCAL ROLE service_role;
  v_res := app.delete_custom_card_command(v_sup_sub, v_sup_sess, gen_random_uuid(), v_cc_ref_id);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR v_res->'data'->>'disposition' IS DISTINCT FROM 'archived'
     OR NOT EXISTS (SELECT 1 FROM app.custom_card WHERE id = v_cc_ref_id AND archived_at IS NOT NULL) THEN
    RAISE EXCEPTION 'Deck-referenced custom card delete must auto-archive and retain row: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 5 Open Play Patron gate (Initiate block / Benefactor allow / Collection block / Downgrade block), Rival IDOR blocks, and Custom Card vault create/rev/archive/unarchive/delete/auto-archive verified';
END $journey4$;
