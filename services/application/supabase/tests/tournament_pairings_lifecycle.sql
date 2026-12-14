-- End-to-end SQL integration test for unified tournament pairings, match room
-- provisioning, drop forfeits, round advancement, and payout finalization across
-- Swiss (even + odd/bye + AI backfill + coin pool), Single Elimination,
-- Round Robin, Commander Pods, and Limited deckbuilding transition.
BEGIN;
DO $test$
DECLARE
  v_std_fmt uuid;
  v_cmd_fmt uuid;
  v_draft_fmt uuid;
  v_duel_profile uuid;
  v_cmd_profile uuid;
  v_coin_def uuid;
  v_back_id uuid;
  v_dice_id uuid;
  v_sub1 uuid := gen_random_uuid();
  v_sub2 uuid := gen_random_uuid();
  v_sub3 uuid := gen_random_uuid();
  v_sub4 uuid := gen_random_uuid();
  v_sub5 uuid := gen_random_uuid();
  v_a1 uuid := gen_random_uuid();
  v_a2 uuid := gen_random_uuid();
  v_a3 uuid := gen_random_uuid();
  v_a4 uuid := gen_random_uuid();
  v_a5 uuid := gen_random_uuid();
  v_own1 uuid;
  v_own2 uuid;
  v_deck1 uuid;
  v_deck2 uuid;
  v_rev1 uuid;
  v_rev2 uuid;
  v_open_deck1 uuid;
  v_open_deck2 uuid;
  v_open_rev1 uuid;
  v_open_rev2 uuid;
  v_ev uuid;
  v_ep1 uuid;
  v_ep2 uuid;
  v_ep3 uuid;
  v_ep4 uuid;
  v_ep5 uuid;
  v_ep6 uuid;
  v_ep7 uuid;
  v_pair record;
  v_res jsonb;
  v_pending jsonb;
  v_cnt integer;
  v_distinct_pairs integer;
  v_bal1 numeric;
  v_bal2 numeric;
  v_ev_state text;
  v_round smallint;
  v_rank1 uuid;
  entry_id uuid;
  edited uuid;
  land uuid;
  spell uuid;
  test_set uuid;
BEGIN
  -- -------------------------------------------------------------------------
  -- 1. Privilege lockdown checks
  -- -------------------------------------------------------------------------
  IF has_function_privilege('anon', 'app.generate_event_round_pairings(uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.generate_event_round_pairings(uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.generate_event_round_pairings(uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.finalize_event_pairing_match(uuid,uuid,uuid,uuid,smallint)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.finalize_event_pairing_match(uuid,uuid,uuid,uuid,smallint)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.record_event_match_result(uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.record_event_match_result(uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.advance_or_finalize_event(uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.advance_or_finalize_event(uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.sweep_tournament_lifecycle()', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.sweep_tournament_lifecycle()', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.read_pending_event_pairings_to_launch(integer)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.read_pending_event_pairings_to_launch(integer)', 'EXECUTE') THEN
    RAISE EXCEPTION 'Tournament lifecycle function privileges misconfigured';
  END IF;

  SELECT id INTO STRICT v_std_fmt FROM app.format WHERE key = 'standard';
  SELECT id INTO STRICT v_cmd_fmt FROM app.format WHERE key = 'commander';
  SELECT id INTO STRICT v_draft_fmt FROM app.format WHERE key = 'draft';
  SELECT id INTO STRICT v_duel_profile FROM app.table_profile_revision
    WHERE key = 'duel_1v1' AND admission_qualification_ref IS NOT NULL LIMIT 1;
  SELECT id INTO STRICT v_cmd_profile FROM app.table_profile_revision
    WHERE key = 'commander_ffa' AND revision_ref <> 'commander-ranked-bo1-v1'
      AND admission_qualification_ref IS NOT NULL LIMIT 1;
  SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  SELECT id INTO STRICT v_back_id FROM app.cosmetic WHERE kind = 'back' LIMIT 1;
  SELECT id INTO STRICT v_dice_id FROM app.cosmetic WHERE kind = 'dice' LIMIT 1;

  -- Seed 5 test accounts + asset owners + decks for players 1 & 2.
  INSERT INTO auth.users (id) VALUES (v_sub1), (v_sub2), (v_sub3), (v_sub4), (v_sub5);
  INSERT INTO app.account (id, auth_subject, username, sign_in_method, created_at, state) VALUES
    (v_a1, v_sub1, 'TournUser1_' || left(md5(v_a1::text), 6), 'email_code', now(), 'active'),
    (v_a2, v_sub2, 'TournUser2_' || left(md5(v_a2::text), 6), 'email_code', now(), 'active'),
    (v_a3, v_sub3, 'TournUser3_' || left(md5(v_a3::text), 6), 'email_code', now(), 'active'),
    (v_a4, v_sub4, 'TournUser4_' || left(md5(v_a4::text), 6), 'email_code', now(), 'active'),
    (v_a5, v_sub5, 'TournUser5_' || left(md5(v_a5::text), 6), 'email_code', now(), 'active');
  INSERT INTO app.asset_owner (account_id, state) VALUES (v_a1, 'active') RETURNING id INTO v_own1;
  INSERT INTO app.asset_owner (account_id, state) VALUES (v_a2, 'active') RETURNING id INTO v_own2;
  INSERT INTO app.asset_owner (account_id, state) VALUES (v_a3, 'active'), (v_a4, 'active'), (v_a5, 'active');

  INSERT INTO app.deck (account_id, source_kind, format_id, mode, name, back_id, dice_id) VALUES (v_a1, 'account', v_std_fmt, 'collection', 'TournDeck1', v_back_id, v_dice_id) RETURNING id INTO v_deck1;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at) VALUES (v_deck1, 1, now(), now()) RETURNING id INTO v_rev1;
  INSERT INTO app.deck (account_id, source_kind, format_id, mode, name, back_id, dice_id) VALUES (v_a2, 'account', v_std_fmt, 'collection', 'TournDeck2', v_back_id, v_dice_id) RETURNING id INTO v_deck2;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at) VALUES (v_deck2, 1, now(), now()) RETURNING id INTO v_rev2;
  INSERT INTO app.deck (account_id, source_kind, format_id, mode, name, back_id, dice_id) VALUES (v_a1, 'account', v_draft_fmt, 'open', 'OpenDraftDeck1', v_back_id, v_dice_id) RETURNING id INTO v_open_deck1;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at) VALUES (v_open_deck1, 1, now(), now()) RETURNING id INTO v_open_rev1;
  INSERT INTO app.deck (account_id, source_kind, format_id, mode, name, back_id, dice_id) VALUES (v_a2, 'account', v_draft_fmt, 'open', 'OpenDraftDeck2', v_back_id, v_dice_id) RETURNING id INTO v_open_deck2;
  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at) VALUES (v_open_deck2, 1, now(), now()) RETURNING id INTO v_open_rev2;

  -- -------------------------------------------------------------------------
  -- 2. Swiss (2 paying humans + 2 system AI backfill, 2 rounds, paid pool + bonus)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked,
    system_entry_coins, system_burn_coins, system_house_bonus_coins, system_house_bonus_max_players,
    trophy_title, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', 'Swiss Integration Test', 'constructed', 'swiss',
    v_duel_profile, v_std_fmt, 'open_free', 'none',
    4, 4, 2, false, true,
    500, 75, 100, 64,
    'Swiss Integration Champion', 'lobby'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, deck_revision_id, is_ready)
  VALUES (v_ev, 0, 'human', v_a1, v_rev1, true) RETURNING id INTO v_ep1;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, deck_revision_id, is_ready)
  VALUES (v_ev, 1, 'human', v_a2, v_rev2, true) RETURNING id INTO v_ep2;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, ai_tier, is_system_ai_fill, deck_revision_id, is_ready)
  VALUES (v_ev, 2, 'ai', 'advanced', true, v_rev1, true) RETURNING id INTO v_ep3;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, ai_tier, is_system_ai_fill, deck_revision_id, is_ready)
  VALUES (v_ev, 3, 'ai', 'advanced', true, v_rev2, true) RETURNING id INTO v_ep4;

  -- Starting event must automatically generate Round 1 pairings via trigger!
  UPDATE app.event SET state = 'running', current_round = 1, started_at = clock_timestamp() WHERE id = v_ev;

  SELECT count(*) INTO v_cnt FROM app.event_pairing WHERE event_id = v_ev AND round_number = 1;
  IF v_cnt <> 2 THEN
    RAISE EXCEPTION 'Expected 2 Swiss Round 1 pairings, got %', v_cnt;
  END IF;

  -- Pending launch discovery must find human-involving pairing(s) and exclude all-AI pairings.
  v_pending := app.read_pending_event_pairings_to_launch(32);
  IF jsonb_array_length(v_pending->'items') < 1 THEN
    RAISE EXCEPTION 'Expected pending human pairing to launch, got %', v_pending;
  END IF;

  -- Provisioning a room for the human-vs-human pairing (ep1 vs ep2) must succeed cleanly.
  SELECT * INTO v_pair FROM app.event_pairing
  WHERE event_id = v_ev AND round_number = 1
    AND participant_a_id = v_ep1 AND participant_b_id = v_ep2;
  IF FOUND THEN
    v_res := app.provision_event_pairing_room(v_ev, v_pair.id, NULL, v_duel_profile, NULL, NULL, 'bo1');
    IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res->'data'->>'phase' <> 'ready' THEN
      RAISE EXCEPTION 'Expected human-vs-human pairing room ready, got %', v_res;
    END IF;
    -- Verify backing_room_id linked and competitive=true (all-human ranked system event).
    IF NOT coalesce((v_res->'data'->>'competitive')::boolean, false) THEN
      RAISE EXCEPTION 'Expected competitive=true for all-human ranked scheduled pairing: %', v_res;
    END IF;
  END IF;

  -- Provisioning an all-AI pairing must return phase='all_ai'.
  SELECT * INTO v_pair FROM app.event_pairing
  WHERE event_id = v_ev AND round_number = 1
    AND participant_a_id IN (v_ep3, v_ep4) AND participant_b_id IN (v_ep3, v_ep4);
  IF FOUND THEN
    v_res := app.provision_event_pairing_room(v_ev, v_pair.id, NULL, v_duel_profile, NULL, NULL, 'bo1');
    IF v_res->>'status' IS DISTINCT FROM 'success' OR v_res->'data'->>'phase' <> 'all_ai' THEN
      RAISE EXCEPTION 'Expected all_ai phase for bot-vs-bot pairing, got %', v_res;
    END IF;
  END IF;

  -- Report human Round 1 match (ep1 beats ep2 2-0), leave all-AI match pending.
  UPDATE app.event_pairing
  SET state = 'completed', winner_participant_id = v_ep1, a_game_wins = 2, b_game_wins = 0, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 1 AND participant_a_id = v_ep1;
  UPDATE app.event_participant SET match_points = 3, matches_played = 1, game_wins = 2 WHERE id = v_ep1;
  UPDATE app.event_participant SET matches_played = 1, game_losses = 2 WHERE id = v_ep2;

  -- Advancing must auto-resolve the all-AI Round 1 match and generate Round 2 with NO rematches!
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'advanced' OR (v_res->>'round')::integer <> 2 THEN
    RAISE EXCEPTION 'Expected Swiss advance to Round 2, got %', v_res;
  END IF;

  SELECT count(*) INTO v_cnt FROM app.event_pairing WHERE event_id = v_ev AND round_number = 2;
  IF v_cnt <> 2 THEN
    RAISE EXCEPTION 'Expected 2 Swiss Round 2 pairings, got %', v_cnt;
  END IF;
  -- Verify ep1 does NOT rematch ep2 in Round 2.
  IF EXISTS (
    SELECT 1 FROM app.event_pairing
    WHERE event_id = v_ev AND round_number = 2
      AND ((participant_a_id = v_ep1 AND participant_b_id = v_ep2)
        OR (participant_a_id = v_ep2 AND participant_b_id = v_ep1))
  ) THEN
    RAISE EXCEPTION 'Swiss Round 2 created an avoidable rematch between ep1 and ep2';
  END IF;

  -- Complete all Round 2 human pairings (ep1 wins 2-0, ep2 wins 2-1).
  FOR v_pair IN SELECT * FROM app.event_pairing WHERE event_id = v_ev AND round_number = 2 LOOP
    IF v_ep1 IN (v_pair.participant_a_id, v_pair.participant_b_id) THEN
      UPDATE app.event_pairing
      SET state = 'completed', winner_participant_id = v_ep1,
          a_game_wins = CASE WHEN participant_a_id = v_ep1 THEN 2 ELSE 0 END,
          b_game_wins = CASE WHEN participant_b_id = v_ep1 THEN 2 ELSE 0 END,
          completed_at = clock_timestamp()
      WHERE id = v_pair.id;
      UPDATE app.event_participant SET match_points = match_points + 3, matches_played = matches_played + 1, game_wins = game_wins + 2 WHERE id = v_ep1;
      UPDATE app.event_participant SET matches_played = matches_played + 1, game_losses = game_losses + 2
      WHERE id = CASE WHEN v_pair.participant_a_id = v_ep1 THEN v_pair.participant_b_id ELSE v_pair.participant_a_id END;
    ELSIF v_ep2 IN (v_pair.participant_a_id, v_pair.participant_b_id) THEN
      UPDATE app.event_pairing
      SET state = 'completed', winner_participant_id = v_ep2,
          a_game_wins = CASE WHEN participant_a_id = v_ep2 THEN 2 ELSE 1 END,
          b_game_wins = CASE WHEN participant_b_id = v_ep2 THEN 2 ELSE 1 END,
          completed_at = clock_timestamp()
      WHERE id = v_pair.id;
      UPDATE app.event_participant SET match_points = match_points + 3, matches_played = matches_played + 1, game_wins = game_wins + 2, game_losses = game_losses + 1 WHERE id = v_ep2;
      UPDATE app.event_participant SET matches_played = matches_played + 1, game_wins = game_wins + 1, game_losses = game_losses + 2
      WHERE id = CASE WHEN v_pair.participant_a_id = v_ep2 THEN v_pair.participant_b_id ELSE v_pair.participant_a_id END;
    END IF;
  END LOOP;

  -- Finalize event -> must complete, assign ep1 rank 1, award trophy, and credit exact pool (2*(500-75) + 2*100 = 1050 coins) to paying humans only!
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'completed' THEN
    RAISE EXCEPTION 'Expected Swiss event completion, got %', v_res;
  END IF;

  SELECT state INTO v_ev_state FROM app.event WHERE id = v_ev;
  SELECT id INTO v_rank1 FROM app.event_participant WHERE event_id = v_ev AND final_rank = 1;
  IF v_ev_state <> 'completed' OR v_rank1 <> v_ep1 THEN
    RAISE EXCEPTION 'Expected completed event with ep1 at rank 1, got state=% rank1=%', v_ev_state, v_rank1;
  END IF;

  SELECT coalesce(sum(owned_quantity), 0) INTO v_bal1
  FROM app.inventory_asset WHERE owner_id = v_own1 AND asset_definition_id = v_coin_def;
  SELECT coalesce(sum(owned_quantity), 0) INTO v_bal2
  FROM app.inventory_asset WHERE owner_id = v_own2 AND asset_definition_id = v_coin_def;
  IF v_bal1 + v_bal2 <> 1050 OR v_bal1 <= 0 THEN
    RAISE EXCEPTION 'Expected exact 1050-coin prize pool conservation across paying humans, got a1=% a2=%', v_bal1, v_bal2;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.event_trophy WHERE source_event_id = v_ev AND account_id = v_a1) THEN
    RAISE EXCEPTION 'Expected champion trophy awarded to a1';
  END IF;

  -- -------------------------------------------------------------------------
  -- 3. Single Elimination (5 players -> 3 byes + 1 match in R1, Semis in R2, Finals in R3)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', v_a1, 'open', 'open', 'Single Elim 5p', 'constructed', 'single_elimination',
    v_duel_profile, v_std_fmt, 'open_free', 'none',
    5, 4, 3, false, false, 'lobby'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 0, 'human', v_a1, true) RETURNING id INTO v_ep1;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 1, 'human', v_a2, true) RETURNING id INTO v_ep2;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 2, 'human', v_a3, true) RETURNING id INTO v_ep3;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 3, 'human', v_a4, true) RETURNING id INTO v_ep4;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 4, 'human', v_a5, true) RETURNING id INTO v_ep5;

  UPDATE app.event SET state = 'running', current_round = 1, started_at = clock_timestamp() WHERE id = v_ev;

  -- 5 players in 8-bracket -> 3 byes (completed) + 1 live match (ep4 vs ep5).
  SELECT count(*) FILTER (WHERE is_bye AND state = 'completed') INTO v_cnt
  FROM app.event_pairing WHERE event_id = v_ev AND round_number = 1;
  IF v_cnt <> 3 THEN
    RAISE EXCEPTION 'Expected 3 Round 1 byes for 5-player Single Elimination, got %', v_cnt;
  END IF;

  UPDATE app.event_pairing
  SET state = 'completed', winner_participant_id = participant_a_id, a_game_wins = 2, b_game_wins = 0, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 1 AND NOT is_bye;
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'advanced' OR (v_res->>'round')::integer <> 2 THEN
    RAISE EXCEPTION 'Expected Single Elim advance to Semifinals (Round 2), got %', v_res;
  END IF;

  SELECT count(*) INTO v_cnt FROM app.event_pairing WHERE event_id = v_ev AND round_number = 2 AND NOT is_bye;
  IF v_cnt <> 2 THEN
    RAISE EXCEPTION 'Expected 2 Semifinal matches in Round 2, got %', v_cnt;
  END IF;

  -- Complete Semifinals -> Finals (Round 3, 1 match) -> Champion.
  UPDATE app.event_pairing
  SET state = 'completed', winner_participant_id = participant_a_id, a_game_wins = 2, b_game_wins = 0, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 2;
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'advanced' OR (v_res->>'round')::integer <> 3 THEN
    RAISE EXCEPTION 'Expected Single Elim advance to Finals (Round 3), got %', v_res;
  END IF;

  SELECT count(*) INTO v_cnt FROM app.event_pairing WHERE event_id = v_ev AND round_number = 3;
  IF v_cnt <> 1 THEN
    RAISE EXCEPTION 'Expected 1 Finals match in Round 3, got %', v_cnt;
  END IF;

  UPDATE app.event_pairing
  SET state = 'completed', winner_participant_id = participant_a_id, a_game_wins = 2, b_game_wins = 1, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 3;
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'completed' THEN
    RAISE EXCEPTION 'Expected Single Elim completion after Finals, got %', v_res;
  END IF;

  -- -------------------------------------------------------------------------
  -- 4. Round Robin (4 players -> 3 rounds, all 6 unique pairs played once)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', v_a1, 'open', 'open', 'Round Robin 4p', 'constructed', 'round_robin',
    v_duel_profile, v_std_fmt, 'open_free', 'none',
    4, 4, 3, false, false, 'lobby'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 0, 'human', v_a1, true),
    (v_ev, 1, 'human', v_a2, true),
    (v_ev, 2, 'human', v_a3, true),
    (v_ev, 3, 'human', v_a4, true);

  UPDATE app.event SET state = 'running', current_round = 1, started_at = clock_timestamp() WHERE id = v_ev;

  FOR v_round IN 1..3 LOOP
    UPDATE app.event_pairing
    SET state = 'completed', winner_participant_id = participant_a_id, a_game_wins = 2, b_game_wins = 0, completed_at = clock_timestamp()
    WHERE event_id = v_ev AND round_number = v_round;
    v_res := app.advance_or_finalize_event(v_ev);
  END LOOP;

  SELECT count(DISTINCT (least(participant_a_id, participant_b_id), greatest(participant_a_id, participant_b_id)))
  INTO v_distinct_pairs
  FROM app.event_pairing
  WHERE event_id = v_ev AND NOT is_bye;
  IF v_distinct_pairs <> 6 THEN
    RAISE EXCEPTION 'Expected 6 unique Round Robin pairings across 3 rounds, got %', v_distinct_pairs;
  END IF;

  -- -------------------------------------------------------------------------
  -- 5. Commander Pods (7 players -> 4p + 3p pods across 2 rounds + reseed)
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', v_a1, 'open', 'open', 'Commander Pods 7p', 'constructed', 'multiplayer_pods',
    v_cmd_profile, v_cmd_fmt, 'open_free', 'none',
    7, 4, 2, true, false, 'lobby'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 0, 'human', v_a1, true) RETURNING id INTO v_ep1;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 1, 'human', v_a2, true) RETURNING id INTO v_ep2;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 2, 'human', v_a3, true) RETURNING id INTO v_ep3;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 3, 'human', v_a4, true) RETURNING id INTO v_ep4;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready) VALUES
    (v_ev, 4, 'human', v_a5, true) RETURNING id INTO v_ep5;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, sponsor_account_id, ai_tier, is_ready) VALUES
    (v_ev, 5, 'ai', v_a1, 'normal', true) RETURNING id INTO v_ep6;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, sponsor_account_id, ai_tier, is_ready) VALUES
    (v_ev, 6, 'ai', v_a1, 'normal', true) RETURNING id INTO v_ep7;

  UPDATE app.event SET state = 'running', current_round = 1, started_at = clock_timestamp() WHERE id = v_ev;

  SELECT count(DISTINCT pod_number) INTO v_cnt FROM app.event_pod_seat WHERE event_id = v_ev AND round_number = 1;
  IF v_cnt <> 2 THEN
    RAISE EXCEPTION 'Expected 2 Commander pods (4p + 3p) in Round 1, got %', v_cnt;
  END IF;

  -- Complete both Round 1 pods -> must reseed & generate Round 2 pod seats.
  UPDATE app.event_pod_seat
  SET state = 'completed', winner_participant_id = v_ep1, points_awarded = CASE WHEN participant_id = v_ep1 THEN 5 ELSE 0 END, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 1 AND pod_number = 1;
  UPDATE app.event_pod_seat
  SET state = 'completed', winner_participant_id = v_ep5, points_awarded = CASE WHEN participant_id = v_ep5 THEN 5 ELSE 0 END, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 1 AND pod_number = 2;

  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'advanced' OR (v_res->>'round')::integer <> 2 THEN
    RAISE EXCEPTION 'Expected Commander Pods advance to Round 2, got %', v_res;
  END IF;

  SELECT count(*) INTO v_cnt FROM app.event_pod_seat WHERE event_id = v_ev AND round_number = 2;
  IF v_cnt <> 7 THEN
    RAISE EXCEPTION 'Expected 7 Commander pod seat rows in Round 2, got %', v_cnt;
  END IF;

  UPDATE app.event_pod_seat
  SET state = 'completed', winner_participant_id = v_ep1, points_awarded = CASE WHEN participant_id = v_ep1 THEN 5 ELSE 0 END, completed_at = clock_timestamp()
  WHERE event_id = v_ev AND round_number = 2;
  v_res := app.advance_or_finalize_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'completed' THEN
    RAISE EXCEPTION 'Expected Commander Pods completion, got %', v_res;
  END IF;

  -- -------------------------------------------------------------------------
  -- 6. Limited deckbuilding -> running -> Round 1 pairings auto-trigger + Drop forfeit
  -- -------------------------------------------------------------------------
  INSERT INTO app.event (
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', v_a1, 'open', 'open', 'Limited Deckbuild Auto-Start', 'booster_draft', 'swiss',
    v_duel_profile, v_draft_fmt, 'open_free', 'none',
    2, 2, 1, false, false, 'deckbuilding'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (v_ev, 0, 'human', v_a1, true) RETURNING id INTO v_ep1;
  INSERT INTO app.event_participant (event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (v_ev, 1, 'human', v_a2, true) RETURNING id INTO v_ep2;

  -- First deck submitted -> stays in deckbuilding.
  UPDATE app.event_participant SET deck_revision_id = v_open_rev1 WHERE id = v_ep1;
  SELECT state INTO v_ev_state FROM app.event WHERE id = v_ev;
  IF v_ev_state <> 'deckbuilding' THEN
    RAISE EXCEPTION 'Event started early before all limited decks submitted: %', v_ev_state;
  END IF;

  -- Final deck submitted -> transitions to running AND creates Round 1 pairing automatically!
  UPDATE app.event_participant SET deck_revision_id = v_open_rev2 WHERE id = v_ep2;
  SELECT state INTO v_ev_state FROM app.event WHERE id = v_ev;
  SELECT count(*) INTO v_cnt FROM app.event_pairing WHERE event_id = v_ev AND round_number = 1;
  IF v_ev_state <> 'running' OR v_cnt <> 1 THEN
    RAISE EXCEPTION 'Expected Limited event running with 1 Round 1 pairing, got state=% pairings=%', v_ev_state, v_cnt;
  END IF;

  -- Verify drop_from_event awards opponent a forfeit win and completes the 1-round event cleanly!
  PERFORM test_fixture.seed_auth_authority(v_sub2, gen_random_uuid());
  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(v_sub2)::text, true);
  v_res := app.drop_from_event(v_ev);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'drop_from_event failed: %', v_res;
  END IF;

  SELECT state INTO v_ev_state FROM app.event WHERE id = v_ev;
  SELECT id INTO v_rank1 FROM app.event_participant WHERE event_id = v_ev AND final_rank = 1;
  IF v_ev_state <> 'completed' OR v_rank1 <> v_ep1 THEN
    RAISE EXCEPTION 'Expected drop forfeit to complete event with ep1 winning, got state=% rank1=%', v_ev_state, v_rank1;
  END IF;

  -- A finished table can rebuild its registered pool until the round advances.
  IF has_function_privilege('anon','app.submit_tournament_deck(uuid,integer,uuid,uuid[],jsonb,jsonb)','EXECUTE')
    OR NOT has_function_privilege('authenticated','app.submit_tournament_deck(uuid,integer,uuid,uuid[],jsonb,jsonb)','EXECUTE')
    THEN RAISE EXCEPTION 'Unexpected tournament deck permissions'; END IF;
  INSERT INTO app.card_set(external_set_ref,name,code,set_type,released_at)
    VALUES(gen_random_uuid()::text,'Tournament test','TST','expansion','2026-01-01') RETURNING id INTO test_set;
  WITH card AS (INSERT INTO app.card_definition(oracle_ref,name) VALUES(gen_random_uuid()::text,'Island') RETURNING id)
    INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish)
      SELECT id,test_set,gen_random_uuid()::text,'common','nonfoil' FROM card RETURNING id INTO land;
  WITH card AS (INSERT INTO app.card_definition(oracle_ref,name) VALUES(gen_random_uuid()::text,'Test spell') RETURNING id)
    INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish)
      SELECT id,test_set,gen_random_uuid()::text,'common','nonfoil' FROM card RETURNING id INTO spell;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(v_open_deck2,2,now()) RETURNING id INTO v_open_rev2;
  INSERT INTO app.deck_entry(revision_id,section,definition_id,printing_id,quantity)
    SELECT v_open_rev2,'main',definition_id,id,39 FROM app.printing WHERE id=land;
  INSERT INTO app.deck_entry(revision_id,section,definition_id,printing_id,quantity)
    SELECT v_open_rev2,'main',definition_id,id,2 FROM app.printing WHERE id=spell RETURNING id INTO entry_id;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=v_open_rev2;
  INSERT INTO app.event(origin,host_account_id,play_mode,visibility,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,limited_ownership,pack_funding_mode,target_seats,min_seats,total_rounds,state)
    VALUES('player',v_a1,'open','open','Continuous construction','booster_draft','swiss',v_duel_profile,
      v_draft_fmt,'open_free','none',4,4,2,'lobby') RETURNING id INTO v_ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id,is_ready)
    VALUES(v_ev,1,'human',v_a2,v_open_rev2,true) RETURNING id INTO v_ep2;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,is_ready)
    VALUES(v_ev,0,'human',v_a1,true),(v_ev,2,'human',v_a3,true),(v_ev,3,'human',v_a4,true);
  INSERT INTO app.event_card_pool(event_id,participant_id,printing_id,card_definition_id,quantity,source_kind)
    SELECT v_ev,v_ep2,id,definition_id,2,'draft' FROM app.printing WHERE id=spell;
  UPDATE app.event SET state='running',current_round=1 WHERE id=v_ev;
  IF app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}')->>'status'<>'fail'
    THEN RAISE EXCEPTION 'Live match allowed editing'; END IF;
  UPDATE app.event_pairing SET state='completed',completed_at=now(),winner_participant_id=v_ep2
    WHERE event_id=v_ev AND v_ep2 IN (participant_a_id,participant_b_id);
  v_res:=app.read_event_participant_handles(v_ev)#>'{data,limitedDeck}';
  IF (v_res->>'editMinimum')::int IS DISTINCT FROM 40 OR jsonb_array_length(v_res->'cards')<>2
    THEN RAISE EXCEPTION 'Missing editable deck %',v_res; END IF;
  IF app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{}','{}')->>'status'<>'fail'
    OR app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id,entry_id,entry_id],'{"Island":39}','{}')->>'status'<>'fail'
    OR app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[gen_random_uuid()],'{"Island":39}','{}')->>'status'<>'fail'
    OR app.submit_tournament_deck(v_ev,2,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}')->>'status'<>'fail'
    THEN RAISE EXCEPTION 'Invalid edit accepted'; END IF;
  UPDATE app.event SET continuous_construction=false WHERE id=v_ev;
  IF app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}')->>'status'<>'fail'
    THEN RAISE EXCEPTION 'Locked registration allowed editing'; END IF;
  UPDATE app.event SET continuous_construction=true WHERE id=v_ev;
  PERFORM test_fixture.seed_auth_authority(v_sub3, gen_random_uuid());
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(v_sub3)::text,true);
  IF app.read_event_participant_handles(v_ev)#>>'{data,limitedDeck,revisionId}' IS NOT NULL
    OR app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}')->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Another player could read or change the registered deck'; END IF;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(v_sub2)::text,true);
  v_res:=app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}');
  edited:=(v_res#>>'{data,deckRevisionId}')::uuid;
  IF edited IS NULL OR edited=v_open_rev2 OR NOT EXISTS(SELECT FROM app.event_participant
    WHERE id=v_ep2 AND deck_revision_id=edited) OR NOT EXISTS(SELECT FROM app.deck_entry
    WHERE revision_id=edited AND section='sideboard' AND printing_id=spell AND quantity=1)
    OR app.submit_tournament_deck(v_ev,1,v_open_rev2,ARRAY[entry_id],'{"Island":39}','{}')->>'status'<>'fail'
    THEN RAISE EXCEPTION 'Save or stale revision guard failed %',v_res; END IF;
  UPDATE app.event_pairing SET state='completed',completed_at=now(),winner_participant_id=participant_a_id
    WHERE event_id=v_ev AND state<>'completed';
  PERFORM app.advance_or_finalize_event(v_ev);
  v_res:=app.read_event_participant_handles(v_ev)#>'{data,limitedDeck}';
  IF (v_res->>'round')::int IS DISTINCT FROM 2 OR (v_res->>'revisionId')::uuid IS DISTINCT FROM edited
    OR v_res->>'editMinimum' IS NOT NULL
    OR app.submit_tournament_deck(v_ev,1,edited,'{}','{"Island":40}','{}')->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'Round advancement did not retain and lock the new list %',v_res; END IF;
  RAISE NOTICE 'ALL tournament_pairings_lifecycle assertions PASSED!';
END $test$;
ROLLBACK;
