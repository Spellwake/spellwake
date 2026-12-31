-- Full-System Black-Box Journey 1: Playable Core & AI Match Lifecycle
-- Exercises real production RPCs across real Postgres roles (anon, authenticated, service_role):
--   1. Auth session authority, RLS/GRANT security matrix, create_deck_command + save_deck_command
--   2. Authenticated create_event_lobby, add_event_ai_bot_seat, guest/anon isolation
--   3. Room creation + add_room_ai_slot_command + tier/deck/bootstrap + remove/stop revocation
--   4. start_room_match + replay idempotency + dual-tier quota debit
--   5. Single-active-match guards: match_seat trigger + start_room_match + enqueue_matchmaking_command
--   6. read_native_ai_binding_work + read_native_ai_active_games + read_my_active_session
--   7. accept_native_opening (+ replay) + read_native_human_access isolation + publish_native_view_source immutability
--   8. commit_native_host_input (terminal win) + consume_game_outcome + post-open restore guard
--   9. Silent Basic Bot cooldown (quota/add/tier/start_event/start_room_match) + real join_event_lobby by friend
--  10. Match 2 unlock via real start_room_match(v_room2) + pre-opening early-failure quota restore & replay idempotency

\set ON_ERROR_STOP on

DO $journey1$
DECLARE
  v_host_sub uuid := gen_random_uuid();
  v_host_sess uuid := gen_random_uuid();
  v_host uuid := gen_random_uuid();
  v_friend_sub uuid := gen_random_uuid();
  v_friend_sess uuid := gen_random_uuid();
  v_friend uuid := gen_random_uuid();
  v_guest_sub uuid := gen_random_uuid();
  v_guest_sess uuid := gen_random_uuid();
  v_guest uuid := gen_random_uuid();
  v_claims_host text;
  v_claims_friend text;
  v_claims_guest text;

  v_fmt_duel uuid;
  v_fmt_cmdr uuid;
  v_prof_duel uuid;
  v_prof_2p uuid;
  v_prof_4p uuid;
  v_back uuid;
  v_sleeve uuid;
  v_dice uuid;
  v_set_id uuid;
  v_card_def uuid;
  v_card_def_rev uuid;
  v_printing uuid;
  v_deck_host uuid;
  v_rev_host uuid;
  v_deck_friend uuid;
  v_rev_friend uuid;
  v_deck_ai uuid;
  v_rev_ai uuid;
  v_release_id uuid;
  v_legality_id uuid;

  v_ev uuid;
  v_ev_invite text;
  v_bot_adv uuid;
  v_bot_basic uuid;
  v_quota jsonb;
  v_res jsonb;
  v_res2 jsonb;
  v_rls_count integer;

  v_room1 uuid;
  v_room2 uuid;
  v_room1_rev numeric;
  v_room1_due timestamptz;
  v_room2_rev numeric;
  v_cfg1 uuid;
  v_cfg2 uuid;
  v_host_slot1 uuid;
  v_ai_slot_basic uuid;
  v_ai_slot_adv uuid;
  v_ai_slot_temp uuid;
  v_temp_binding uuid;
  v_temp_grant uuid;
  v_stop_page jsonb;
  v_stop_receipt uuid;
  v_host_slot2 uuid;
  v_ai_slot2 uuid;

  v_binding uuid;
  v_start_key uuid;
  v_grant uuid;
  v_grant_r2 uuid;
  v_start_req1 uuid := gen_random_uuid();
  v_match1 uuid;
  v_game1 uuid;
  v_ctx1 uuid := gen_random_uuid();
  v_host_seat1 uuid;
  v_match1_rev numeric;
  v_game1_result uuid;
  v_work_page jsonb;
  v_work_item jsonb;
  v_adopted_count integer := 0;
  v_active_games jsonb;
  v_clocks jsonb;
  v_opening jsonb;
  v_view1 jsonb;
  v_view2 jsonb;

  v_match_trig uuid;
  v_match2 uuid;
  v_today date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  v_used_m integer;
  v_used_adv integer;
  v_used_basic integer;
  v_blocked boolean := false;
BEGIN
  -- -------------------------------------------------------------------------
  -- 1. Real Account Registration (register_account_command), Decks, & RLS/GRANT Matrix
  -- -------------------------------------------------------------------------
  INSERT INTO auth.users (id, email) VALUES
    (v_host_sub, 'j1-host-' || left(md5(v_host_sub::text), 8) || '@example.com'),
    (v_friend_sub, 'j1-friend-' || left(md5(v_friend_sub::text), 8) || '@example.com'),
    (v_guest_sub, 'j1-guest-' || left(md5(v_guest_sub::text), 8) || '@example.com');
  PERFORM test_fixture.seed_auth_authority(v_host_sub, v_host_sess);
  PERFORM test_fixture.seed_auth_authority(v_friend_sub, v_friend_sess);
  PERFORM test_fixture.seed_auth_authority(v_guest_sub, v_guest_sess);
  v_claims_host := test_fixture.claims_for_subject(v_host_sub)::text;
  v_claims_friend := test_fixture.claims_for_subject(v_friend_sub)::text;
  v_claims_guest := test_fixture.claims_for_subject(v_guest_sub)::text;

  SELECT id INTO STRICT v_back FROM app.cosmetic WHERE kind = 'back' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_sleeve FROM app.cosmetic WHERE kind = 'sleeve' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT v_dice FROM app.cosmetic WHERE kind = 'dice' AND state = 'active' AND is_free ORDER BY id ASC LIMIT 1;

  SET LOCAL ROLE service_role;
  v_res := app.register_account_command(v_host_sub, v_host_sess, 'J1Host' || left(md5(v_host_sub::text), 8), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'register_account_command (host) failed: %', v_res; END IF;
  v_host := (v_res#>>'{data,accountId}')::uuid;

  v_res := app.register_account_command(v_friend_sub, v_friend_sess, 'J1Friend' || left(md5(v_friend_sub::text), 8), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'register_account_command (friend) failed: %', v_res; END IF;
  v_friend := (v_res#>>'{data,accountId}')::uuid;

  v_res := app.register_account_command(v_guest_sub, v_guest_sess, 'J1Guest' || left(md5(v_guest_sub::text), 8), v_back, v_sleeve, v_dice);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'register_account_command (guest) failed: %', v_res; END IF;
  v_guest := (v_res#>>'{data,accountId}')::uuid;
  RESET ROLE;

  SELECT id INTO STRICT v_fmt_duel FROM app.format WHERE key = 'standard' LIMIT 1;
  SELECT id INTO STRICT v_fmt_cmdr FROM app.format WHERE key = 'commander' LIMIT 1;

  INSERT INTO app.table_profile_revision (
    key, revision_ref, rules_ref, minimum_seats, seat_capacity, admission_qualification_ref,
    min_seats_per_match, max_seats_per_match
  ) VALUES (
    'free_for_all', 'j1-3p-v1', 'rules:ffa-v1', 2, 3, 'j1:profile:3p:qualified', 2, 3
  ) RETURNING id INTO v_prof_duel;

  INSERT INTO app.table_profile_revision (
    key, revision_ref, rules_ref, minimum_seats, seat_capacity, admission_qualification_ref,
    min_seats_per_match, max_seats_per_match
  ) VALUES (
    'free_for_all', 'j1-4p-v1', 'rules:ffa-v1', 2, 4, 'j1:profile:4p:qualified', 2, 4
  ) RETURNING id INTO v_prof_4p;

  INSERT INTO app.table_profile_revision (
    key, revision_ref, rules_ref, minimum_seats, seat_capacity, admission_qualification_ref,
    min_seats_per_match, max_seats_per_match
  ) VALUES (
    'duel_1v1', 'j1-2p-v1', 'rules:duel-v1', 2, 2, 'j1:profile:2p:qualified', 2, 2
  ) RETURNING id INTO v_prof_2p;

  INSERT INTO app.card_set (external_set_ref, code, name)
  VALUES ('journey1-set-ref', 'J1T', 'Journey 1 Test Set')
  ON CONFLICT (external_set_ref) DO UPDATE SET name = EXCLUDED.name
  RETURNING id INTO v_set_id;

  INSERT INTO app.card_definition (oracle_ref, name, type_line, mana_value, mana_cost)
  VALUES ('journey1-mountain', 'Mountain', 'Basic Land — Mountain', 0, '')
  ON CONFLICT (oracle_ref) DO UPDATE SET name = EXCLUDED.name
  RETURNING id INTO v_card_def;

  INSERT INTO app.printing (definition_id, set_id, external_printing_ref, rarity, finish)
  VALUES (v_card_def, v_set_id, 'journey1-mtn-1', 'common', 'nonfoil')
  ON CONFLICT (external_printing_ref, finish) DO UPDATE SET rarity = EXCLUDED.rarity
  RETURNING id INTO v_printing;

  -- Create & seal Host deck via real production deck RPCs under service_role!
  SET LOCAL ROLE service_role;
  v_res := app.create_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), 'J1 Host Deck', 'open', v_fmt_duel);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_deck_command failed: %', v_res;
  END IF;
  v_deck_host := (v_res#>>'{data,resourceId}')::uuid;

  v_res := app.save_deck_command(
    v_host_sub,
    v_host_sess,
    gen_random_uuid(),
    v_deck_host,
    NULL,
    jsonb_build_array(jsonb_build_object(
      'section', 'main',
      'definitionId', v_card_def,
      'printingId', v_printing,
      'quantity', '60'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'save_deck_command failed: %', v_res;
  END IF;
  v_rev_host := (v_res#>>'{data,resourceId}')::uuid;
  IF v_rev_host IS NULL THEN
    RAISE EXCEPTION 'save_deck_command returned null resourceId: %', v_res;
  END IF;

  -- Create & seal Friend deck via real production deck RPCs too
  v_res := app.create_deck_command(v_friend_sub, v_friend_sess, gen_random_uuid(), 'J1 Friend Deck', 'open', v_fmt_duel);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_deck_command (friend) failed: %', v_res;
  END IF;
  v_deck_friend := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.save_deck_command(
    v_friend_sub,
    v_friend_sess,
    gen_random_uuid(),
    v_deck_friend,
    NULL,
    jsonb_build_array(jsonb_build_object(
      'section', 'main',
      'definitionId', v_card_def,
      'printingId', v_printing,
      'quantity', '60'
    ))
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'save_deck_command (friend) failed: %', v_res;
  END IF;
  v_rev_friend := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  -- System pool AI deck + sealed revision
  INSERT INTO app.deck (source_kind, account_id, system_pool_ref, source_manifest_ref, mode, format_id, name, back_id, sleeve_id, dice_id)
  VALUES ('system_pool', NULL, 'j1-ai-pool-deck', 'j1-manifest-v1', 'open', v_fmt_duel, 'J1 AI Deck', v_back, v_sleeve, v_dice)
  RETURNING id INTO v_deck_ai;

  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at)
  VALUES (v_deck_ai, 1, clock_timestamp(), NULL) RETURNING id INTO v_rev_ai;
  INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
  VALUES (v_rev_ai, 'main', v_card_def, v_printing, 60);
  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = v_rev_ai;
  UPDATE app.deck SET current_revision_id = v_rev_ai WHERE id = v_deck_ai;

  -- Qualified release, card program, & legality revision for start_room_match
  INSERT INTO app.qualified_release (release_ref, kernel_ref, rules_ref, program_manifest_ref, evidence_ref)
  VALUES (
    'j1-release-' || left(md5(v_host::text), 8),
    'j1-kernel-v1', 'j1-rules-v1', 'j1-manifest-v1', 'j1-evidence-v1'
  ) RETURNING id INTO v_release_id;

  INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
  VALUES ('j1-legality-' || left(md5(v_host::text), 8), statement_timestamp(), clock_timestamp())
  RETURNING id INTO v_legality_id;

  INSERT INTO app.card_definition_revision (definition_id, revision_ref, rules_text_ref)
  VALUES (v_card_def, 'j1-mtn-rev-1', 'j1:rules:mountain')
  RETURNING id INTO v_card_def_rev;

  INSERT INTO app.release_card_program (release_id, definition_revision_id, program_ref, unlimited_basic_land)
  VALUES (v_release_id, v_card_def_rev, 'j1:prog:mountain', true);

  INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
  VALUES (v_card_def, v_fmt_duel, v_legality_id, 'legal');

  -- Lobby admission requires a published, legal bot deck.
  UPDATE app.card_definition SET stage2_playable=true WHERE id=v_card_def;
  INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,
                                       stage2_verified,active,legality_revision_id)
    VALUES(v_deck_ai,'standard','curated_seed','src:'||v_deck_ai,'competitive',true,true,v_legality_id);

  -- Real GRANT security matrix: anon & authenticated MUST NOT execute ANY overload of backend-only RPCs
  IF EXISTS (
    SELECT 1
    FROM pg_catalog.pg_proc p
    JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
    WHERE n.nspname = 'app'
      AND p.proname IN (
        'start_room_match',
        'restore_ai_usage_reservation',
        'read_native_ai_binding_work',
        'read_native_ai_active_games',
        'accept_native_opening',
        'commit_native_host_input',
        'consume_game_outcome'
      )
      AND (
        has_function_privilege('anon', p.oid, 'EXECUTE')
        OR has_function_privilege('authenticated', p.oid, 'EXECUTE')
      )
  ) THEN
    RAISE EXCEPTION 'SECURITY: anon or authenticated has EXECUTE on a backend-only RPC!';
  END IF;

  -- Real RLS isolation check under authenticated role for guest vs host tables
  PERFORM set_config('request.jwt.claims', v_claims_guest, true);
  SET LOCAL ROLE authenticated;
  BEGIN
    SELECT count(*) INTO v_rls_count FROM app.deck WHERE id = v_deck_host;
    IF v_rls_count IS DISTINCT FROM 0 THEN
      RAISE EXCEPTION 'RLS BREACH: guest saw host deck row!';
    END IF;
  EXCEPTION WHEN insufficient_privilege THEN
    NULL; -- Direct table access revoked from authenticated is even stricter than RLS!
  END;
  BEGIN
    SELECT count(*) INTO v_rls_count FROM app.ai_usage_daily WHERE account_id = v_host;
    IF v_rls_count IS DISTINCT FROM 0 THEN
      RAISE EXCEPTION 'RLS BREACH: guest saw host ai_usage_daily row!';
    END IF;
  EXCEPTION WHEN insufficient_privilege THEN
    NULL;
  END;
  RESET ROLE;

  RAISE NOTICE 'JOURNEY_PASS: Step 1 accounts, create/save deck RPCs, catalog, and RLS/GRANT security matrix verified';

  -- -------------------------------------------------------------------------
  -- 2. Authenticated Quota Check + create_event_lobby + Bot Seating + Isolation
  -- -------------------------------------------------------------------------
  -- Report an online event bot worker so add_event_ai_bot_seat reaches quota checks.
  PERFORM app.report_event_worker();
  PERFORM set_config('request.jwt.claims', v_claims_host, true);
  SET LOCAL ROLE authenticated;

  v_quota := app.read_my_ai_quota();
  IF v_quota->>'status' IS DISTINCT FROM 'success'
     OR (v_quota#>>'{data,remainingToday}')::int IS DISTINCT FROM 3
     OR (v_quota#>>'{data,basicCooldown}')::boolean IS DISTINCT FROM false
     OR ((v_quota->'data') - 'accountId')::text LIKE '%35%' THEN
    RAISE EXCEPTION 'Unexpected initial quota payload: %', v_quota;
  END IF;

  v_res := app.create_event_lobby(jsonb_build_object(
    'playMode', 'open',
    'visibility', 'invite_only',
    'title', 'J1 Player Table',
    'cardSource', 'constructed',
    'tournamentStructure', 'single_match',
    'tableProfileRevisionId', v_prof_4p,
    'formatId', v_fmt_duel,
    'hostDeckRevisionId', v_rev_host,
    'targetSeats', 4,
    'allowAiBots', true
  ));
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_event_lobby failed: %', v_res;
  END IF;
  v_ev := (v_res#>>'{data,eventId}')::uuid;
  v_ev_invite := v_res#>>'{data,inviteCode}';
  IF v_ev IS NULL OR v_ev_invite IS NULL THEN
    RAISE EXCEPTION 'create_event_lobby missing eventId or inviteCode: %', v_res;
  END IF;

  v_res := app.add_event_ai_bot_seat(v_ev, 'advanced', NULL, NULL, 1);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Failed to add Advanced bot to table: %', v_res;
  END IF;
  v_bot_adv := (v_res#>>'{data,participantId}')::uuid;

  v_res := app.add_event_ai_bot_seat(v_ev, 'normal', NULL, NULL, 2);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Failed to add Basic bot to table: %', v_res;
  END IF;
  v_bot_basic := (v_res#>>'{data,participantId}')::uuid;

  -- Seating bots must NEVER debit daily quota
  IF (app.read_my_ai_quota()#>>'{data,remainingToday}')::int IS DISTINCT FROM 3 THEN
    RAISE EXCEPTION 'Seating bots unexpectedly debited Advanced AI quota!';
  END IF;

  -- Guest under authenticated role MUST be denied host bot controls
  PERFORM set_config('request.jwt.claims', v_claims_guest, true);
  IF app.set_event_ai_bot_tier(v_ev, v_bot_adv, 'normal')->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY: Guest was allowed to edit host bot tier!';
  END IF;

  -- Anonymous caller under anon role MUST be denied host bot controls
  RESET ROLE;
  PERFORM set_config('request.jwt.claims', '{}', true);
  SET LOCAL ROLE anon;
  BEGIN
    v_res := app.set_event_ai_bot_tier(v_ev, v_bot_adv, 'normal');
    IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
      RAISE EXCEPTION 'SECURITY: Anonymous caller was allowed to edit host bot tier: %', v_res;
    END IF;
  EXCEPTION WHEN insufficient_privilege THEN
    NULL; -- Revoked EXECUTE from anon is even stricter!
  END;
  RESET ROLE;

  RAISE NOTICE 'JOURNEY_PASS: Step 2 authenticated create_event_lobby, quota contract, bot seating, and guest/anon isolation verified';

  -- -------------------------------------------------------------------------
  -- 3. Room Creation + Production AI Slot RPCs + Stop/Revocation Lifecycle
  -- -------------------------------------------------------------------------
  SET LOCAL ROLE service_role;
  v_res := app.create_room_command(v_host_sub, v_host_sess, gen_random_uuid(), v_fmt_duel, v_prof_duel, 'open', false, 'public');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'create_room_command failed: %', v_res;
  END IF;
  v_room1 := (v_res#>>'{data,resourceId}')::uuid;

  v_res := app.select_room_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room1, 0, v_rev_host);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'select_room_deck_command failed: %', v_res;
  END IF;
  RESET ROLE;
  SELECT id INTO STRICT v_host_slot1 FROM app.room_slot WHERE room_id = v_room1 AND account_id = v_host AND retired_at IS NULL;

  -- Add & bootstrap a temporary AI slot, then REMOVE it via manage_ai_slot_command and verify stop + revocation!
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.add_room_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room1, v_room1_rev);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'add_room_ai_slot_command (temp) failed: %', v_res; END IF;
  v_ai_slot_temp := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot_temp, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_deck_command (temp) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.manage_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), 'bootstrap', v_ai_slot_temp, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR (v_res->'data' ? 'startKey') THEN
    RAISE EXCEPTION 'manage_ai_slot_command bootstrap (temp) failed or leaked startKey: %', v_res;
  END IF;
  v_temp_binding := (v_res#>>'{data,resourceId}')::uuid;
  v_start_key := (app.read_ai_start_work(v_temp_binding, 1)->>'startKey')::uuid;
  IF v_start_key IS NULL THEN RAISE EXCEPTION 'read_ai_start_work returned null startKey for temp binding'; END IF;
  v_res := app.observe_ai_provider(v_temp_binding, 1, v_start_key, 'running', 'j1:temp:' || v_temp_binding::text, 'j1-proof-temp', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_provider (temp) failed: %', v_res; END IF;
  v_res := app.issue_ai_grant(v_temp_binding, 1, 'controller-secret:' || v_temp_binding::text || ':' || gen_random_uuid()::text, gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'issue_ai_grant (temp) failed: %', v_res; END IF;
  v_temp_grant := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.observe_ai_grant_delivery(v_temp_grant, 0, 'delivered', 'j1-del-temp', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_grant_delivery (temp) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.manage_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), 'remove', v_ai_slot_temp, v_room1_rev, NULL);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'manage_ai_slot_command remove (temp) failed: %', v_res; END IF;

  v_stop_page := app.read_ai_stop_work_page(v_temp_binding, NULL, 10);
  IF coalesce(jsonb_array_length(v_stop_page->'items'), 0) < 1 THEN
    RAISE EXCEPTION 'read_ai_stop_work_page missing stop work after remove: %', v_stop_page;
  END IF;
  v_stop_receipt := (v_stop_page#>>'{items,0,stopId}')::uuid;
  v_res := app.observe_ai_stop(v_temp_binding, 1, v_stop_receipt, 'j1:temp-stopped', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_stop failed: %', v_res; END IF;
  RESET ROLE;

  -- Late ready confirmation on the revoked grant MUST fail!
  SELECT configuration_id INTO STRICT v_cfg1 FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_temp_grant, 1, v_rev_ai, 'j1:late', 'j1:late', v_cfg1, gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY: Revoked AI grant still accepted ready confirmation: %', v_res;
  END IF;
  RESET ROLE;

  -- Now add the 2 real AI slots (Basic + Advanced) via production RPCs and bootstrap both!
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.add_room_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room1, v_room1_rev);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'add_room_ai_slot_command (basic) failed: %', v_res; END IF;
  v_ai_slot_basic := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_tier_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot_basic, v_room1_rev, 'normal');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_tier_command (basic) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot_basic, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_deck_command (basic) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.add_room_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room1, v_room1_rev);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'add_room_ai_slot_command (adv) failed: %', v_res; END IF;
  v_ai_slot_adv := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_tier_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot_adv, v_room1_rev, 'advanced');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_tier_command (adv) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot_adv, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_deck_command (adv) failed: %', v_res; END IF;
  RESET ROLE;

  -- Bootstrap Basic Bot slot via manage_ai_slot_command
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.manage_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), 'bootstrap', v_ai_slot_basic, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'manage_ai_slot_command bootstrap (basic) failed: %', v_res; END IF;
  v_binding := (v_res#>>'{data,resourceId}')::uuid;
  v_start_key := (app.read_ai_start_work(v_binding, 1)->>'startKey')::uuid;
  v_res := app.observe_ai_provider(v_binding, 1, v_start_key, 'running', 'j1:basic:' || v_binding::text, 'j1-proof-basic', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_provider (basic) failed: %', v_res; END IF;
  v_res := app.issue_ai_grant(v_binding, 1, 'controller-secret:' || v_binding::text || ':' || gen_random_uuid()::text, gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'issue_ai_grant (basic) failed: %', v_res; END IF;
  v_grant := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.observe_ai_grant_delivery(v_grant, 0, 'delivered', 'j1-delivery-basic', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_grant_delivery (basic) failed: %', v_res; END IF;
  RESET ROLE;
  SELECT configuration_id INTO STRICT v_cfg1 FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant, 1, v_rev_ai, 'j1:qual:basic', 'j1:auth:basic', v_cfg1, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR app.ai_slot_ready(v_ai_slot_basic) IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'Basic AI slot failed ready confirmation: %', v_res;
  END IF;

  -- Bootstrap Advanced Bot slot via manage_ai_slot_command
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.manage_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), 'bootstrap', v_ai_slot_adv, v_room1_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'manage_ai_slot_command bootstrap (adv) failed: %', v_res; END IF;
  v_binding := (v_res#>>'{data,resourceId}')::uuid;
  v_start_key := (app.read_ai_start_work(v_binding, 1)->>'startKey')::uuid;
  v_res := app.observe_ai_provider(v_binding, 1, v_start_key, 'running', 'j1:adv:' || v_binding::text, 'j1-proof-adv', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_provider (adv) failed: %', v_res; END IF;
  v_res := app.issue_ai_grant(v_binding, 1, 'controller-secret:' || v_binding::text || ':' || gen_random_uuid()::text, gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'issue_ai_grant (adv) failed: %', v_res; END IF;
  v_grant := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.observe_ai_grant_delivery(v_grant, 0, 'delivered', 'j1-delivery-adv', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_grant_delivery (adv) failed: %', v_res; END IF;
  RESET ROLE;
  SELECT configuration_id INTO STRICT v_cfg1 FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant, 1, v_rev_ai, 'j1:qual:adv', 'j1:auth:adv', v_cfg1, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR app.ai_slot_ready(v_ai_slot_adv) IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'Advanced AI slot failed ready confirmation: %', v_res;
  END IF;

  -- Reconfirming with a new receipt must not invalidate a captured room revision.
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant, 1, v_rev_ai, 'j1:qual:adv', 'j1:auth:adv', v_cfg1, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR NOT app.ai_slot_ready(v_ai_slot_adv)
     OR (SELECT revision FROM app.room WHERE id = v_room1) IS DISTINCT FROM v_room1_rev THEN
    RAISE EXCEPTION 'Identical confirmation invalidated the prepared room';
  END IF;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant, 1, v_rev_ai, 'j1:qual:adv:updated', 'j1:auth:adv', v_cfg1, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR NOT app.ai_slot_ready(v_ai_slot_adv)
     OR (SELECT revision FROM app.room WHERE id = v_room1) IS DISTINCT FROM v_room1_rev + 1 THEN
    RAISE EXCEPTION 'Changed qualification did not advance the room revision';
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 3 production room/AI slot RPCs, stop/revocation, and dual-tier bootstrap verified';

  -- -------------------------------------------------------------------------
  -- 4. start_room_match + Replay Idempotency + Dual-Tier Quota Debit
  -- -------------------------------------------------------------------------
  SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
  v_res := app.set_room_ready(v_host, v_room1, v_room1_rev, true, v_rev_host, 'j1:human-deck', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_room_ready failed: %', v_res; END IF;

  IF (SELECT state FROM app.room WHERE id = v_room1) IS DISTINCT FROM 'countdown' THEN
    SELECT revision INTO STRICT v_room1_rev FROM app.room WHERE id = v_room1;
    v_res := app.start_room_countdown(v_host, v_room1, v_room1_rev, 'j1:decks-ok', gen_random_uuid());
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'start_room_countdown failed: %', v_res; END IF;
  END IF;

  UPDATE app.room SET countdown_at = clock_timestamp() - interval '1 second' WHERE id = v_room1;
  SELECT revision, countdown_at INTO STRICT v_room1_rev, v_room1_due FROM app.room WHERE id = v_room1;

  -- The runner wakes after admission has captured the exact revision used below.
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant, 1, v_rev_ai, 'j1:qual:adv:updated', 'j1:auth:adv', v_cfg1, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (SELECT countdown_at FROM app.room WHERE id = v_room1) IS DISTINCT FROM v_room1_due THEN
    RAISE EXCEPTION 'Reconfirmation changed the due countdown';
  END IF;

  SET LOCAL ROLE service_role;
  v_res := app.start_room_match(
    v_room1, v_room1_rev, v_release_id, v_legality_id, 'j1:qualified-start',
    jsonb_build_array(
      jsonb_build_object('slotId', v_host_slot1, 'revisionId', v_rev_host, 'snapshotRef', 'j1:snap:host'),
      jsonb_build_object('slotId', v_ai_slot_basic, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:basic'),
      jsonb_build_object('slotId', v_ai_slot_adv, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:adv')
    ),
    v_start_req1
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'start_room_match failed: %', v_res;
  END IF;
  v_match1 := (v_res#>>'{data,resourceId}')::uuid;
  v_game1 := (v_res#>>'{data,gameId}')::uuid;

  -- Replay exact start_room_match request: MUST return identical IDs and NEVER double-debit!
  v_res2 := app.start_room_match(
    v_room1, v_room1_rev, v_release_id, v_legality_id, 'j1:qualified-start',
    jsonb_build_array(
      jsonb_build_object('slotId', v_host_slot1, 'revisionId', v_rev_host, 'snapshotRef', 'j1:snap:host'),
      jsonb_build_object('slotId', v_ai_slot_basic, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:basic'),
      jsonb_build_object('slotId', v_ai_slot_adv, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:adv')
    ),
    v_start_req1
  );
  RESET ROLE;
  IF v_res2->>'status' IS DISTINCT FROM 'success'
     OR (v_res2#>>'{data,resourceId}')::uuid IS DISTINCT FROM v_match1
     OR (v_res2#>>'{data,gameId}')::uuid IS DISTINCT FROM v_game1 THEN
    RAISE EXCEPTION 'start_room_match replay returned mismatched response: %', v_res2;
  END IF;

  IF NOT EXISTS (SELECT 1 FROM app.match WHERE id = v_match1 AND state = 'ready' AND reserved_game_id = v_game1) THEN
    RAISE EXCEPTION 'Match 1 not in expected ready state';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.durable_handoff WHERE match_id = v_match1 AND game_id = v_game1 AND state = 'pending') THEN
    RAISE EXCEPTION 'Durable handoff missing for Match 1';
  END IF;
  SELECT used_matches, used_advanced_seats, used_basic_matches
  INTO STRICT v_used_m, v_used_adv, v_used_basic
  FROM app.ai_usage_daily WHERE account_id = v_host AND usage_day = v_today;

  IF v_used_m IS DISTINCT FROM 1 OR v_used_adv IS DISTINCT FROM 1 OR v_used_basic IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Expected daily usage (1,1,1) after start + replay, got (%,%,%)', v_used_m, v_used_adv, v_used_basic;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 4 start_room_match, replay idempotency, handoff, and dual-tier quota debit verified';

  -- -------------------------------------------------------------------------
  -- 5. Single Active Match Guards (Trigger + start_room_match + Matchmaking Queue)
  -- -------------------------------------------------------------------------
  INSERT INTO app.match (format_id, profile_id, legality_revision_id, mode, competitive, structure, state, revision)
  VALUES (v_fmt_duel, v_prof_duel, v_legality_id, 'open', false, 'bo1', 'admitting', 0)
  RETURNING id INTO v_match_trig;

  v_blocked := false;
  BEGIN
    INSERT INTO app.match_seat (match_id, seat_index, controller_kind, account_id)
    VALUES (v_match_trig, 0, 'human', v_host);
  EXCEPTION WHEN check_violation THEN
    IF SQLERRM ILIKE '%already in an active match%' THEN
      v_blocked := true;
    ELSE
      RAISE;
    END IF;
  END;
  IF NOT v_blocked THEN
    RAISE EXCEPTION 'match_seat trigger failed to block concurrent active match for host!';
  END IF;

  -- AI seat in another match MUST NOT be blocked by the human single-match guard
  INSERT INTO app.match_seat (match_id, seat_index, controller_kind, account_id, sponsor_id)
  VALUES (v_match_trig, 1, 'ai', NULL, v_host);

  -- Enqueueing matchmaking while in an active match MUST be rejected
  SET LOCAL ROLE service_role;
  v_res := app.enqueue_matchmaking_command(
    v_host_sub, v_host_sess, gen_random_uuid(), 'open', false,
    jsonb_build_array(jsonb_build_object('formatId', v_fmt_duel, 'profileId', v_prof_2p, 'deckRevisionId', v_rev_host))
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR coalesce(v_res#>>'{data,match}', '') NOT ILIKE '%active match%' THEN
    RAISE EXCEPTION 'enqueue_matchmaking_command failed to reject player in active match: %', v_res;
  END IF;

  -- Build Room 2 cleanly via production RPCs and verify start_room_match rejects concurrent start
  SET LOCAL ROLE service_role;
  v_res := app.create_room_command(v_host_sub, v_host_sess, gen_random_uuid(), v_fmt_duel, v_prof_2p, 'open', false, 'public');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'create_room_command (r2) failed: %', v_res; END IF;
  v_room2 := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.select_room_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room2, 0, v_rev_host);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'select_room_deck_command (r2) failed: %', v_res; END IF;
  RESET ROLE;
  SELECT id INTO STRICT v_host_slot2 FROM app.room_slot WHERE room_id = v_room2 AND account_id = v_host AND retired_at IS NULL;

  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.add_room_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), v_room2, v_room2_rev);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'add_room_ai_slot_command (r2) failed: %', v_res; END IF;
  v_ai_slot2 := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_tier_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot2, v_room2_rev, 'normal');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_tier_command (r2) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.set_ai_slot_deck_command(v_host_sub, v_host_sess, gen_random_uuid(), v_ai_slot2, v_room2_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_ai_slot_deck_command (r2) failed: %', v_res; END IF;
  RESET ROLE;

  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.manage_ai_slot_command(v_host_sub, v_host_sess, gen_random_uuid(), 'bootstrap', v_ai_slot2, v_room2_rev, v_rev_ai);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'manage_ai_slot_command bootstrap (r2) failed: %', v_res; END IF;
  v_binding := (v_res#>>'{data,resourceId}')::uuid;
  v_start_key := (app.read_ai_start_work(v_binding, 1)->>'startKey')::uuid;
  v_res := app.observe_ai_provider(v_binding, 1, v_start_key, 'running', 'j1:r2:' || v_binding::text, 'j1-proof-r2', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_provider (r2) failed: %', v_res; END IF;
  v_res := app.issue_ai_grant(v_binding, 1, 'controller-secret:' || v_binding::text || ':' || gen_random_uuid()::text, gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'issue_ai_grant (r2) failed: %', v_res; END IF;
  v_grant_r2 := (v_res#>>'{data,resourceId}')::uuid;
  v_res := app.observe_ai_grant_delivery(v_grant_r2, 0, 'delivered', 'j1-delivery-r2', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'observe_ai_grant_delivery (r2) failed: %', v_res; END IF;
  RESET ROLE;
  SELECT configuration_id INTO STRICT v_cfg2 FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant_r2, 1, v_rev_ai, 'j1:qual:r2', 'j1:auth:r2', v_cfg2, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR app.ai_slot_ready(v_ai_slot2) IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'Room 2 AI slot failed ready confirmation: %', v_res;
  END IF;

  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  v_res := app.set_room_ready(v_host, v_room2, v_room2_rev, true, v_rev_host, 'j1:human-deck-2', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_room_ready (r2) failed: %', v_res; END IF;
  IF (SELECT state FROM app.room WHERE id = v_room2) IS DISTINCT FROM 'countdown' THEN
    SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
    v_res := app.start_room_countdown(v_host, v_room2, v_room2_rev, 'j1:decks-ok-2', gen_random_uuid());
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'start_room_countdown (r2) failed: %', v_res; END IF;
  END IF;
  UPDATE app.room SET countdown_at = clock_timestamp() - interval '1 second' WHERE id = v_room2;
  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;

  SET LOCAL ROLE service_role;
  v_res := app.start_room_match(
    v_room2, v_room2_rev, v_release_id, v_legality_id, 'j1:concurrent-blocked',
    jsonb_build_array(
      jsonb_build_object('slotId', v_host_slot2, 'revisionId', v_rev_host, 'snapshotRef', 'j1:snap:h2'),
      jsonb_build_object('slotId', v_ai_slot2, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:a2')
    ),
    gen_random_uuid()
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR coalesce(v_res#>>'{data,match}', '') NOT ILIKE '%active match%' THEN
    RAISE EXCEPTION 'start_room_match failed to reject concurrent active match: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 5 single-active-match guard verified across match_seat trigger, matchmaking queue, and start_room_match';

  -- -------------------------------------------------------------------------
  -- 6. AI Runner Work Discovery + Active Games + Authenticated Active Session
  -- -------------------------------------------------------------------------
  SET LOCAL ROLE service_role;
  v_work_page := app.read_native_ai_binding_work(NULL, 50);
  IF jsonb_typeof(v_work_page->'items') IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION 'read_native_ai_binding_work failed: %', v_work_page;
  END IF;

  v_adopted_count := 0;
  FOR v_work_item IN SELECT value FROM jsonb_array_elements(v_work_page->'items')
  LOOP
    IF (v_work_item->>'roomId')::uuid = v_room1
       AND v_work_item->>'matchSeatId' IS NOT NULL
       AND (v_work_item#>>'{grant,deliveryState}') = 'pending' THEN
      v_res := app.observe_ai_grant_delivery(
        (v_work_item#>>'{grant,id}')::uuid,
        (v_work_item#>>'{grant,deliveryRevision}')::numeric,
        'delivered', 'j1:adopted-delivery', gen_random_uuid()
      );
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'observe_ai_grant_delivery (adopted) failed: %', v_res;
      END IF;
      v_res := app.commit_ai_ready_confirmation(
        (v_work_item#>>'{grant,id}')::uuid,
        (v_work_item->>'epoch')::numeric,
        (v_work_item->>'deckRevisionId')::uuid,
        'j1:adopted-deck', 'j1:adopted-auth',
        (v_work_item->>'configurationId')::uuid,
        gen_random_uuid()
      );
      IF v_res->>'status' IS DISTINCT FROM 'success' THEN
        RAISE EXCEPTION 'commit_ai_ready_confirmation (adopted) failed: %', v_res;
      END IF;
      v_adopted_count := v_adopted_count + 1;
    END IF;
  END LOOP;
  IF v_adopted_count IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'Expected exactly 2 adopted AI grants from read_native_ai_binding_work, processed %', v_adopted_count;
  END IF;

  v_active_games := app.read_native_ai_active_games(NULL, 50);
  IF jsonb_typeof(v_active_games->'items') IS DISTINCT FROM 'array'
     OR NOT EXISTS (
       SELECT 1 FROM jsonb_array_elements(v_active_games->'items') g
       WHERE (g->>'id')::uuid = v_game1
         AND g->>'gameState' = 'reserved'
         AND jsonb_array_length(g->'aiSeats') = 2
     ) THEN
    RAISE EXCEPTION 'read_native_ai_active_games missing reserved game 1 with 2 AI seats: %', v_active_games;
  END IF;
  RESET ROLE;

  -- Authenticated read_my_active_session MUST report BOTH Match 1 and active event lobby!
  PERFORM set_config('request.jwt.claims', v_claims_host, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_active_session();
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success'
     OR (v_res#>>'{data,activeMatch,matchId}')::uuid IS DISTINCT FROM v_match1
     OR (v_res#>>'{data,activeSyncEvent,eventId}')::uuid IS DISTINCT FROM v_ev THEN
    RAISE EXCEPTION 'read_my_active_session did not return active Match 1 + Event: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 6 read_native_ai_binding_work (2 adopted grants), read_native_ai_active_games, and read_my_active_session verified';

  -- -------------------------------------------------------------------------
  -- 7. Native Game Opening (+ Replay) + Access Isolation + View Immutability
  -- -------------------------------------------------------------------------
  SELECT id INTO STRICT v_host_seat1
  FROM app.match_seat WHERE match_id = v_match1 AND account_id = v_host;

  -- The host is the only human seat. Report its load before opening the game.
  SET LOCAL ROLE authenticated;
  v_res := app.opening_load_status(v_game1, 100);
  RESET ROLE;
  IF v_res->>'viewer' IS DISTINCT FROM v_host_seat1::text
     OR v_res->'progress'->>(v_host_seat1::text) IS DISTINCT FROM '100' THEN
    RAISE EXCEPTION 'Host table load failed: %', v_res;
  END IF;

  SELECT revision INTO STRICT v_match1_rev FROM app.match WHERE id = v_match1;

  v_opening := jsonb_build_object(
    'contextId', v_ctx1,
    'snapshotRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/initial/1/' || repeat('0', 63) || '1.json',
    'contextRevision', 'j1:native-boundary-v1',
    'stateRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/state/1/' || repeat('0', 63) || '2.json',
    'factsRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/facts/1/' || repeat('0', 63) || '3.json',
    'eventRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/event/1/' || repeat('0', 63) || '4.json',
    'qualificationRef', 'j1:native-opening-qualified',
    'eventSchemaRevision', 'native-transition-v1'
  );

  SET LOCAL ROLE service_role;
  v_res := app.accept_native_opening(v_match1, v_match1_rev, v_game1, 'j1-owner', v_opening, '0', repeat('1', 64), repeat('2', 64));
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'accept_native_opening failed: %', v_res;
  END IF;
  -- Replay accept_native_opening: MUST return identical contextId!
  v_res2 := app.accept_native_opening(v_match1, v_match1_rev, v_game1, 'j1-owner', v_opening, '0', repeat('1', 64), repeat('2', 64));
  IF v_res2->>'status' IS DISTINCT FROM 'success' OR (v_res2#>>'{data,contextId}')::uuid IS DISTINCT FROM v_ctx1 THEN
    RAISE EXCEPTION 'accept_native_opening replay failed: %', v_res2;
  END IF;

  -- Active games discovery MUST now report gameState = 'active' and contextId = v_ctx1!
  v_active_games := app.read_native_ai_active_games(NULL, 50);
  IF NOT EXISTS (
    SELECT 1 FROM jsonb_array_elements(v_active_games->'items') g
    WHERE (g->>'id')::uuid = v_game1
      AND g->>'gameState' = 'active'
      AND (g->>'contextId')::uuid = v_ctx1
  ) THEN
    RAISE EXCEPTION 'read_native_ai_active_games did not transition to active with contextId: %', v_active_games;
  END IF;

  -- Player access isolation: host succeeds with exact seatId; guest & friend fail closed!
  v_res := app.read_native_human_access(v_host_sub, v_host_sess, v_game1, v_ctx1);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR (v_res#>>'{data,actor,seatId}')::uuid IS DISTINCT FROM v_host_seat1 THEN
    RAISE EXCEPTION 'read_native_human_access failed for host: %', v_res;
  END IF;
  IF app.read_native_human_access(v_guest_sub, v_guest_sess, v_game1, v_ctx1)->>'status' IS DISTINCT FROM 'fail'
     OR app.read_native_human_access(v_friend_sub, v_friend_sess, v_game1, v_ctx1)->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'SECURITY: Non-participant granted native human access to Match 1!';
  END IF;

  -- View first-winner immutability: second publish for same revision MUST retain first viewRef!
  v_view1 := app.publish_native_view_source(
    v_game1, v_ctx1, '0', '0', v_host_seat1, 'live',
    'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/view/1/' || repeat('0', 62) || '11.json'
  );
  v_view2 := app.publish_native_view_source(
    v_game1, v_ctx1, '0', '0', v_host_seat1, 'live',
    'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/view/1/' || repeat('0', 62) || '22.json'
  );
  RESET ROLE;
  IF v_view1->>'status' IS DISTINCT FROM 'success'
     OR v_view2->>'status' IS DISTINCT FROM 'success'
     OR (v_view2#>>'{data,viewRef}') IS DISTINCT FROM (v_view1#>>'{data,viewRef}') THEN
    RAISE EXCEPTION 'publish_native_view_source broke first-winner immutability: v1=%, v2=%', v_view1, v_view2;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 7 native opening (+replay), human access isolation, and view first-winner immutability verified';

  -- -------------------------------------------------------------------------
  -- 8. Terminal Win -> Outcome Consumption -> Post-Open Restore Guard
  -- -------------------------------------------------------------------------
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'seatId', s.id,
      'clockRevision', c.clock_revision::text,
      'remainingMs', c.remaining_ms::text,
      'paused', true
    ) ORDER BY s.id
  ), '[]'::jsonb)
  INTO v_clocks
  FROM app.match_seat s
  JOIN app.match_clock c ON c.match_seat_id = s.id
  WHERE s.match_id = v_match1;

  SET LOCAL ROLE service_role;
  v_res := app.commit_native_host_input(
    v_game1,
    gen_random_uuid(),
    jsonb_build_object(
      'version', 'native-host-input-v1',
      'basis', jsonb_build_object('gameId', v_game1, 'contextId', v_ctx1, 'epoch', '0', 'revision', '0'),
      'kind', 'native-work',
      'inputRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/input/1/' || repeat('0', 62) || '50.json',
      'runtimeId', repeat('1', 64),
      'programSourceId', repeat('2', 64)
    ),
    jsonb_build_object(
      'owner', 'j1-owner',
      'fenceEpoch', '1',
      'candidate', jsonb_build_object(
        'contextId', v_ctx1,
        'stateRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/state/1/' || repeat('0', 62) || '0a.json',
        'factsRef', 'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/facts/1/' || repeat('0', 62) || '0b.json',
        'events', jsonb_build_array(
          'native-artifact-v1/' || v_game1::text || '/' || v_ctx1::text || '/event/1/' || repeat('0', 62) || '0c.json'
        ),
        'facts', '[]'::jsonb,
        'clocks', v_clocks,
        'participation', jsonb_build_array(
          jsonb_build_object('seatId', v_host_seat1, 'ownTurns', '3', 'reason', 'j1-win')
        ),
        'terminal', jsonb_build_object(
          'outcome', 'win',
          'winnerSeatIds', jsonb_build_array(v_host_seat1),
          'winnersRef', 'j1:host-win',
          'reason', 'j1-lethal'
        ),
        'eventSchemaRevision', 'native-transition-v1'
      )
    )
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'commit_native_host_input (terminal win) failed: %', v_res;
  END IF;

  SELECT id INTO STRICT v_game1_result FROM app.game_result WHERE game_id = v_game1;
  SELECT revision INTO STRICT v_match1_rev FROM app.match WHERE id = v_match1;

  SET LOCAL ROLE service_role;
  v_res := app.consume_game_outcome(v_game1_result, v_match1_rev);
  IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res#>>'{data,phase}' IS DISTINCT FROM 'terminal' THEN
    RAISE EXCEPTION 'consume_game_outcome failed to reach terminal phase: %', v_res;
  END IF;

  -- Post-opening quota restore guard: MUST refuse refund on an opened/completed match!
  v_res := app.restore_ai_usage_reservation(v_match1);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR coalesce(v_res#>>'{data,reservation}', '') NOT ILIKE '%consumed%' THEN
    RAISE EXCEPTION 'BUG: restore_ai_usage_reservation refunded an already-played match! %', v_res;
  END IF;

  SELECT used_matches, used_advanced_seats, used_basic_matches
  INTO STRICT v_used_m, v_used_adv, v_used_basic
  FROM app.ai_usage_daily WHERE account_id = v_host AND usage_day = v_today;
  IF v_used_m IS DISTINCT FROM 1 OR v_used_adv IS DISTINCT FROM 1 OR v_used_basic IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Post-open restore guard corrupted daily usage (%,%,%)', v_used_m, v_used_adv, v_used_basic;
  END IF;

  -- Active session activeMatch MUST clear after Match 1 completes!
  PERFORM set_config('request.jwt.claims', v_claims_host, true);
  SET LOCAL ROLE authenticated;
  v_res := app.read_my_active_session();
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR (v_res#>>'{data,activeMatch,matchId}') IS NOT NULL THEN
    RAISE EXCEPTION 'read_my_active_session did not clear activeMatch after Match 1 completion: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 8 terminal win, outcome consumption, active-session clear, and post-open restore guard verified';

  -- -------------------------------------------------------------------------
  -- 9. Silent Basic Cooldown (All Surfaces) + Real Friend join_event_lobby
  -- -------------------------------------------------------------------------
  UPDATE app.ai_usage_daily SET used_basic_matches = 35 WHERE account_id = v_host AND usage_day = v_today;

  PERFORM set_config('request.jwt.claims', v_claims_host, true);
  SET LOCAL ROLE authenticated;

  v_quota := app.read_my_ai_quota();
  IF (v_quota#>>'{data,basicCooldown}')::boolean IS DISTINCT FROM true
     OR ((v_quota->'data') - 'accountId')::text LIKE '%35%' THEN
    RAISE EXCEPTION 'Silent Basic cooldown failed or leaked 35: %', v_quota;
  END IF;

  v_res := app.add_event_ai_bot_seat(v_ev, 'normal', NULL, NULL, 3);
  IF v_res->>'status' IS DISTINCT FROM 'fail'
     OR regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi') LIKE '%35%'
     OR coalesce(v_res#>>'{data,aiTier}', '') NOT ILIKE '%cooling down%' THEN
    RAISE EXCEPTION 'Basic bot addition should fail silently at cap: %', v_res;
  END IF;

  v_res := app.set_event_ai_bot_tier(v_ev, v_bot_adv, 'normal');
  IF v_res->>'status' IS DISTINCT FROM 'fail'
     OR regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi') LIKE '%35%' THEN
    RAISE EXCEPTION 'Switching Advanced -> Basic should fail silently at cap: %', v_res;
  END IF;

  -- Real friend joins via production RPC join_event_lobby, selects their legal sealed deck, and readies up!
  PERFORM set_config('request.jwt.claims', v_claims_friend, true);
  v_res := app.join_event_lobby(v_ev, NULL, v_rev_friend, 0::smallint, NULL, v_ev_invite);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Friend join_event_lobby failed while host Basic bots were on cooldown: %', v_res;
  END IF;
  v_res := app.select_event_deck(v_ev, v_rev_friend);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Friend select_event_deck failed: %', v_res;
  END IF;
  v_res := app.set_event_ready(v_ev, true);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Friend set_event_ready failed: %', v_res;
  END IF;

  -- Host readies up and attempts start_event with all 4 seats full & ready -> MUST fail silently with basicAiQuota!
  PERFORM set_config('request.jwt.claims', v_claims_host, true);
  v_res := app.set_event_ready(v_ev, true);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Host set_event_ready failed: %', v_res;
  END IF;
  v_res := app.start_event(v_ev);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail'
     OR v_res#>>'{data,basicAiQuota}' IS NULL
     OR regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi') LIKE '%35%' THEN
    RAISE EXCEPTION 'start_event should fail silently with Basic bot on cooldown: %', v_res;
  END IF;

  -- Re-ready Room 2 (both AI & human slots returned to unready after Step 5's rejection) and verify start_room_match rejects Basic cap!
  SELECT configuration_id INTO STRICT v_cfg2 FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant_r2, 1, v_rev_ai, 'j1:qual:r2-cap', 'j1:auth:r2-cap', v_cfg2, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'commit_ai_ready_confirmation (r2 cap) failed: %', v_res; END IF;
  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  v_res := app.set_room_ready(v_host, v_room2, v_room2_rev, true, v_rev_host, 'j1:human-deck-r2-cap', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_room_ready (r2 cap) failed: %', v_res; END IF;
  IF (SELECT state FROM app.room WHERE id = v_room2) IS DISTINCT FROM 'countdown' THEN
    SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
    v_res := app.start_room_countdown(v_host, v_room2, v_room2_rev, 'j1:decks-r2-cap', gen_random_uuid());
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'start_room_countdown (r2 cap) failed: %', v_res; END IF;
  END IF;
  UPDATE app.room SET countdown_at = clock_timestamp() - interval '1 second' WHERE id = v_room2;
  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;

  SET LOCAL ROLE service_role;
  v_res := app.start_room_match(
    v_room2, v_room2_rev, v_release_id, v_legality_id, 'j1:basic-cap-blocked',
    jsonb_build_array(
      jsonb_build_object('slotId', v_host_slot2, 'revisionId', v_rev_host, 'snapshotRef', 'j1:snap:h2'),
      jsonb_build_object('slotId', v_ai_slot2, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:a2')
    ),
    gen_random_uuid()
  );
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'fail'
     OR v_res#>>'{data,basicAiQuota}' IS NULL
     OR regexp_replace(v_res::text, '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}', '', 'gi') LIKE '%35%' THEN
    RAISE EXCEPTION 'start_room_match failed to reject Basic bot at silent cap: %', v_res;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 9 silent Basic cooldown enforced across all surfaces without leaking cap while friend joined via join_event_lobby';

  -- -------------------------------------------------------------------------
  -- 10. Match 2 Unlock via Real start_room_match + Pre-Open Quota Restore & Replay
  -- -------------------------------------------------------------------------
  UPDATE app.ai_usage_daily SET used_basic_matches = 1 WHERE account_id = v_host AND usage_day = v_today;

  SELECT configuration_id INTO STRICT v_cfg2 FROM app.room WHERE id = v_room2;
  SET LOCAL ROLE service_role;
  v_res := app.commit_ai_ready_confirmation(v_grant_r2, 1, v_rev_ai, 'j1:qual:r2-go', 'j1:auth:r2-go', v_cfg2, gen_random_uuid());
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'commit_ai_ready_confirmation (r2 go) failed: %', v_res; END IF;
  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
  v_res := app.set_room_ready(v_host, v_room2, v_room2_rev, true, v_rev_host, 'j1:human-deck-r2-go', gen_random_uuid());
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'set_room_ready (r2 go) failed: %', v_res; END IF;
  IF (SELECT state FROM app.room WHERE id = v_room2) IS DISTINCT FROM 'countdown' THEN
    SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;
    v_res := app.start_room_countdown(v_host, v_room2, v_room2_rev, 'j1:decks-r2-go', gen_random_uuid());
    IF v_res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'start_room_countdown (r2 go) failed: %', v_res; END IF;
  END IF;
  UPDATE app.room SET countdown_at = clock_timestamp() - interval '1 second' WHERE id = v_room2;
  SELECT revision INTO STRICT v_room2_rev FROM app.room WHERE id = v_room2;

  SET LOCAL ROLE service_role;
  v_res := app.start_room_match(
    v_room2, v_room2_rev, v_release_id, v_legality_id, 'j1:room2-unlocked',
    jsonb_build_array(
      jsonb_build_object('slotId', v_host_slot2, 'revisionId', v_rev_host, 'snapshotRef', 'j1:snap:h2'),
      jsonb_build_object('slotId', v_ai_slot2, 'revisionId', v_rev_ai, 'snapshotRef', 'j1:snap:a2')
    ),
    gen_random_uuid()
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'start_room_match(v_room2) failed after Match 1 completed: %', v_res;
  END IF;
  v_match2 := (v_res#>>'{data,resourceId}')::uuid;
  RESET ROLE;

  SELECT used_matches, used_advanced_seats, used_basic_matches
  INTO STRICT v_used_m, v_used_adv, v_used_basic
  FROM app.ai_usage_daily WHERE account_id = v_host AND usage_day = v_today;
  IF v_used_m IS DISTINCT FROM 1 OR v_used_adv IS DISTINCT FROM 1 OR v_used_basic IS DISTINCT FROM 2 THEN
    RAISE EXCEPTION 'Expected usage (1,1,2) after starting Basic-only Match 2, got (%,%,%)', v_used_m, v_used_adv, v_used_basic;
  END IF;

  -- Early-failure restore BEFORE opening Match 2 MUST refund Basic usage back to 1 (leaving Match 1 untouched!)
  SET LOCAL ROLE service_role;
  v_res := app.restore_ai_usage_reservation(v_match2);
  v_res2 := app.restore_ai_usage_reservation(v_match2);
  RESET ROLE;
  IF v_res->>'status' IS DISTINCT FROM 'success' OR (v_res#>>'{data,restored}')::boolean IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'Pre-open restore_ai_usage_reservation(v_match2) failed: %', v_res;
  END IF;
  IF v_res2->>'status' IS DISTINCT FROM 'success' OR (v_res2#>>'{data,restored}')::boolean IS DISTINCT FROM true THEN
    RAISE EXCEPTION 'Replay restore_ai_usage_reservation(v_match2) failed: %', v_res2;
  END IF;

  SELECT used_matches, used_advanced_seats, used_basic_matches
  INTO STRICT v_used_m, v_used_adv, v_used_basic
  FROM app.ai_usage_daily WHERE account_id = v_host AND usage_day = v_today;
  IF v_used_m IS DISTINCT FROM 1 OR v_used_adv IS DISTINCT FROM 1 OR v_used_basic IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Pre-open restore + replay left wrong usage (%,%,%)', v_used_m, v_used_adv, v_used_basic;
  END IF;

  RAISE NOTICE 'JOURNEY_PASS: Step 10 Match 2 unlocked via real start_room_match + pre-opening early-failure quota restore & replay verified';
END $journey1$;
