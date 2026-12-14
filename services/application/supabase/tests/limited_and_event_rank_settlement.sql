-- Phase 3 integration test: Limited (Draft/Sealed) & system-scheduled event rank settlement.
-- Exercises full seal_limited_match_seat_pool -> limited_match_seat_pool_proof ->
-- accept_match_decks -> guard_limited_accepted_match -> consume_ranked_match_result pipeline,
-- host tamper lock on scheduled rooms, AI-backfilled non-competitive rounds, 4p cEDH scheduled
-- pods, and negative cases. Runs inside a rolled-back transaction.
BEGIN;
DO $test$
DECLARE
  u1 uuid := gen_random_uuid();
  u2 uuid := gen_random_uuid();
  u3 uuid := gen_random_uuid();
  u4 uuid := gen_random_uuid();
  a1 uuid := gen_random_uuid();
  a2 uuid := gen_random_uuid();
  a3 uuid := gen_random_uuid();
  a4 uuid := gen_random_uuid();
  draft_fmt uuid;
  sealed_fmt uuid;
  cmd_fmt uuid;
  std_fmt uuid;
  duel_profile uuid;
  cmd_profile uuid;
  ev_draft uuid;
  ev_sealed uuid;
  ev_cmd uuid;
  ev_unranked uuid;
  ep_d1 uuid;
  ep_d2 uuid;
  ep_s1 uuid;
  ep_s_ai uuid;
  ep_c1 uuid;
  ep_c2 uuid;
  ep_c3 uuid;
  ep_c4 uuid;
  res jsonb;
  draft_room uuid;
  sealed_room uuid;
  cmd_room uuid;
  blocked boolean := false;
  rel_id uuid;
  leg_id uuid;
  card_def uuid;
  card_print uuid;
  deck1 uuid;
  deck2 uuid;
  rev1 uuid;
  rev2 uuid;
  slot1 uuid;
  slot2 uuid;
  back_id uuid;
  dice_id uuid;
  proof jsonb;
  v_season_id uuid;
  v_year bigint;
  v_quarter bigint;
  v_start timestamptz;
  v_end timestamptz;
  m_draft uuid;
  g_draft uuid;
  gc_draft uuid;
  ge_draft uuid;
  gr_draft uuid;
  s_d1 uuid;
  s_d2 uuid;
  accept_res jsonb;
  seq_before numeric;
  mr_draft uuid;
  rank_res jsonb;
  r1_after numeric;
  r2_after numeric;
BEGIN
  -- 1. Privilege check: service_role only.
  IF has_function_privilege('anon', 'app.provision_scheduled_event_match_room(uuid,uuid[],text,uuid)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.provision_scheduled_event_match_room(uuid,uuid[],text,uuid)', 'EXECUTE')
     OR has_function_privilege('supabase_auth_admin', 'app.provision_scheduled_event_match_room(uuid,uuid[],text,uuid)', 'EXECUTE')
     OR NOT has_function_privilege('service_role', 'app.provision_scheduled_event_match_room(uuid,uuid[],text,uuid)', 'EXECUTE') THEN
    RAISE EXCEPTION 'provision_scheduled_event_match_room privileges misconfigured';
  END IF;

  INSERT INTO auth.users(id) VALUES (u1), (u2), (u3), (u4);
  INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state) VALUES
    (a1, u1, 'DraftA' || left(md5(a1::text), 10), 'email_code', now(), 'active'),
    (a2, u2, 'DraftB' || left(md5(a2::text), 10), 'email_code', now(), 'active'),
    (a3, u3, 'DraftC' || left(md5(a3::text), 10), 'email_code', now(), 'active'),
    (a4, u4, 'DraftD' || left(md5(a4::text), 10), 'email_code', now(), 'active');
  INSERT INTO app.asset_owner(account_id, state) VALUES
    (a1, 'active'), (a2, 'active'), (a3, 'active'), (a4, 'active');

  SELECT id INTO STRICT draft_fmt FROM app.format WHERE key = 'draft';
  SELECT id INTO STRICT sealed_fmt FROM app.format WHERE key = 'sealed';
  SELECT id INTO STRICT cmd_fmt FROM app.format WHERE key = 'commander';
  SELECT id INTO STRICT std_fmt FROM app.format WHERE key = 'standard';
  SELECT id INTO STRICT duel_profile
  FROM app.table_profile_revision
  WHERE key = 'duel_1v1' AND admission_qualification_ref IS NOT NULL
  ORDER BY id ASC
  LIMIT 1;
  SELECT id INTO STRICT cmd_profile
  FROM app.table_profile_revision
  WHERE key = 'commander_ffa' AND admission_qualification_ref IS NOT NULL AND matchmaking_config IS NULL
  ORDER BY id ASC
  LIMIT 1;

  -- 2. Private player friend room CANNOT set competitive = true; Open Play CANNOT set competitive = true.
  BEGIN
    INSERT INTO app.room(host_id, format_id, profile_id, mode, visibility, competitive, structure, state, revision)
    VALUES (a1, draft_fmt, duel_profile, 'collection', 'private', true, 'bo1', 'lobby', 0);
  EXCEPTION WHEN check_violation THEN
    blocked := true;
  END;
  IF NOT blocked THEN
    RAISE EXCEPTION 'Private friend room was allowed to set competitive = true';
  END IF;

  -- Unranked scheduled event CANNOT back a competitive = true room.
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', 'Unranked Draft', 'booster_draft', 'swiss',
    duel_profile, draft_fmt, 'system_phantom', 'none',
    8, 2, 3, false, false, 'running'
  ) RETURNING id INTO ev_unranked;

  blocked := false;
  BEGIN
    INSERT INTO app.room(scheduled_event_id, host_id, format_id, profile_id, mode, visibility, competitive, structure, state, revision)
    VALUES (ev_unranked, a1, draft_fmt, duel_profile, 'collection', 'private', true, 'bo1', 'lobby', 0);
  EXCEPTION WHEN check_violation THEN
    blocked := true;
  END;
  IF NOT blocked THEN
    RAISE EXCEPTION 'Unranked scheduled event was allowed to back a competitive room';
  END IF;

  -- 3. System-scheduled Collection Ranked Draft event (human vs human => competitive = true).
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', 'Test Ranked Draft', 'booster_draft', 'swiss',
    duel_profile, draft_fmt, 'system_phantom', 'none',
    8, 2, 3, false, true, 'running'
  ) RETURNING id INTO ev_draft;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_draft, 0, 'human', a1, true) RETURNING id INTO ep_d1;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_draft, 1, 'human', a2, true) RETURNING id INTO ep_d2;

  -- Negative cases on provision_scheduled_event_match_room: NULL structure, duplicate participant.
  res := app.provision_scheduled_event_match_room(ev_draft, ARRAY[ep_d1, ep_d2], NULL);
  IF res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'NULL structure should return fail, got %', res;
  END IF;
  res := app.provision_scheduled_event_match_room(ev_draft, ARRAY[ep_d1, ep_d1], 'bo3');
  IF res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'Duplicate participant should return fail, got %', res;
  END IF;

  res := app.provision_scheduled_event_match_room(ev_draft, ARRAY[ep_d1, ep_d2], 'bo3');
  IF res->>'status' IS DISTINCT FROM 'success'
     OR COALESCE((res->'data'->>'competitive')::boolean, false) IS NOT TRUE
     OR COALESCE((res->'data'->>'allHuman')::boolean, false) IS NOT TRUE THEN
    RAISE EXCEPTION 'Expected human-vs-human scheduled Draft room to be competitive: %', res;
  END IF;
  draft_room := (res->'data'->>'roomId')::uuid;

  -- Verify scheduled_event_id AND format_id/structure immutability on scheduled event rooms.
  blocked := false;
  BEGIN
    UPDATE app.room SET scheduled_event_id = NULL WHERE id = draft_room;
  EXCEPTION WHEN check_violation THEN
    blocked := true;
  END;
  IF NOT blocked THEN
    RAISE EXCEPTION 'scheduled_event_id was mutated on app.room';
  END IF;

  blocked := false;
  BEGIN
    UPDATE app.room SET format_id = std_fmt WHERE id = draft_room;
  EXCEPTION WHEN check_violation THEN
    blocked := true;
  END;
  IF NOT blocked THEN
    RAISE EXCEPTION 'Host was allowed to mutate format_id on a scheduled event room';
  END IF;

  -- 4. Full Limited admission pipeline: seal_limited_match_seat_pool -> limited_match_seat_pool_proof ->
  --    accept_match_decks -> guard_limited_accepted_match -> consume_ranked_match_result!
  SELECT qr.id INTO STRICT rel_id FROM app.qualified_release qr ORDER BY qr.id DESC LIMIT 1;
  SELECT lr.id INTO STRICT leg_id FROM app.legality_revision lr ORDER BY lr.effective_at DESC, lr.id DESC LIMIT 1;
  SELECT id INTO v_season_id FROM app.season WHERE state = 'active' AND start_at <= now() AND end_at > now() LIMIT 1;
  IF v_season_id IS NULL THEN
    v_year := extract(year FROM (now() AT TIME ZONE 'UTC'))::bigint;
    v_quarter := extract(quarter FROM (now() AT TIME ZONE 'UTC'))::bigint;
    v_start := make_timestamptz(v_year::integer, (v_quarter::integer * 3 - 2), 1, 0, 0, 0, 'UTC');
    v_end := ((v_start AT TIME ZONE 'UTC') + interval '3 months') AT TIME ZONE 'UTC';
    INSERT INTO app.season(year, quarter, start_at, end_at, policy_ref, state)
    VALUES (v_year, v_quarter, v_start, v_end, 'elo-v1-test', 'active')
    RETURNING id INTO v_season_id;
  END IF;

  SELECT body.definition_id, p.id
  INTO STRICT card_def, card_print
  FROM app.release_card_program rcp
  JOIN app.card_definition_revision body ON body.id = rcp.definition_revision_id
  JOIN app.printing p ON p.definition_id = body.definition_id
  WHERE rcp.release_id = rel_id AND NOT rcp.unlimited_basic_land
  LIMIT 1;

  SELECT id INTO STRICT back_id FROM app.cosmetic WHERE kind = 'back' LIMIT 1;
  SELECT id INTO STRICT dice_id FROM app.cosmetic WHERE kind = 'dice' LIMIT 1;

  INSERT INTO app.deck(account_id, source_kind, format_id, mode, name, back_id, dice_id)
  VALUES (a1, 'account', draft_fmt, 'collection', 'Draft Deck A', back_id, dice_id) RETURNING id INTO deck1;
  INSERT INTO app.deck_revision(deck_id, revision_number, created_at) VALUES (deck1, 1, now()) RETURNING id INTO rev1;
  INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
  VALUES (rev1, card_def, card_print, 'main', 40), (rev1, card_def, card_print, 'considering', 2);
  UPDATE app.deck_revision SET sealed_at = now() WHERE id = rev1;

  INSERT INTO app.deck(account_id, source_kind, format_id, mode, name, back_id, dice_id)
  VALUES (a2, 'account', draft_fmt, 'collection', 'Draft Deck B', back_id, dice_id) RETURNING id INTO deck2;
  INSERT INTO app.deck_revision(deck_id, revision_number, created_at) VALUES (deck2, 1, now()) RETURNING id INTO rev2;
  INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
  VALUES (rev2, card_def, card_print, 'main', 40);
  UPDATE app.deck_revision SET sealed_at = now() WHERE id = rev2;

  SELECT id INTO STRICT slot1 FROM app.room_slot WHERE room_id = draft_room AND account_id = a1;
  SELECT id INTO STRICT slot2 FROM app.room_slot WHERE room_id = draft_room AND account_id = a2;
  UPDATE app.room_slot SET deck_revision_id = rev1 WHERE id = slot1;
  UPDATE app.room_slot SET deck_revision_id = rev2 WHERE id = slot2;

  -- Use the real service_role writer app.seal_limited_match_seat_pool!
  PERFORM app.seal_limited_match_seat_pool(draft_room, slot1, rev1, rel_id, jsonb_build_object(card_print::text, '40'));
  PERFORM app.seal_limited_match_seat_pool(draft_room, slot2, rev1, rel_id, jsonb_build_object(card_print::text, '40'));

  proof := app.limited_match_seat_pool_proof(draft_room, slot1, a1, draft_fmt, rel_id, rev1);
  IF proof IS NULL OR proof->>'slotId' IS DISTINCT FROM slot1::text THEN
    RAISE EXCEPTION 'Collection scheduled Draft pool proof failed for phantom drafted deck: %', proof;
  END IF;

  -- Admit decks through app.accept_match_decks (firing guard_limited_accepted_match trigger!).
  INSERT INTO app.match(room_id, event_id, format_id, profile_id, legality_revision_id, mode, competitive, structure, state, revision, host_id)
  VALUES (draft_room, ev_draft, draft_fmt, duel_profile, leg_id, 'collection', true, 'bo1', 'admitting', 0, a1)
  RETURNING id INTO m_draft;
  INSERT INTO app.match_seat(match_id, account_id, seat_index, controller_kind)
  VALUES (m_draft, a1, 0, 'human') RETURNING id INTO s_d1;
  INSERT INTO app.match_seat(match_id, account_id, seat_index, controller_kind)
  VALUES (m_draft, a2, 1, 'human') RETURNING id INTO s_d2;

  accept_res := app.accept_match_decks(
    m_draft,
    0,
    rel_id,
    'native-constructed-ffa-candidate-v1/draft/sha256:' || repeat('a', 64),
    jsonb_build_array(
      jsonb_build_object('seatId', s_d1, 'revisionId', rev1, 'snapshotRef', 'test-snap-1'),
      jsonb_build_object('seatId', s_d2, 'revisionId', rev2, 'snapshotRef', 'test-snap-2')
    ),
    gen_random_uuid()
  );
  IF accept_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'accept_match_decks + guard_limited_accepted_match failed on Collection Draft: %', accept_res;
  END IF;

  -- Seed completed normalized game + game_context + game_event + game_result and settle Draft Elo.
  INSERT INTO app.game(match_id, game_index, state, accepted_revision)
  VALUES (m_draft, 0, 'completed', 0) RETURNING id INTO g_draft;
  INSERT INTO app.game_context(game_id, release_id, profile_id, snapshot_ref, context_revision)
  VALUES (g_draft, rel_id, duel_profile, 'test-ctx-snap', '0') RETURNING id INTO gc_draft;
  INSERT INTO app.game_event(game_id, context_id, sequence, accepted_revision, private_payload_ref)
  VALUES (g_draft, gc_draft, 0, 0, 'test-end:' || g_draft::text) RETURNING id INTO ge_draft;
  INSERT INTO app.game_result(game_id, source_event_id, outcome, winners_ref, end_reason, winner_seat_ids)
  VALUES (g_draft, ge_draft, 'win', 'test-win', 'concession', ARRAY[s_d1]) RETURNING id INTO gr_draft;
  -- A completed game can be read while its match is still settling. The
  -- opening seat must keep its filtered view until the match is terminal.
  IF app.native_disclosure_source(g_draft, gc_draft) IS DISTINCT FROM
     '{"live":true,"completed":false,"operationalPrefix":false,"replayManifestId":null}'::jsonb THEN
    RAISE EXCEPTION 'Early completed disclosure during settlement';
  END IF;
  IF app.consume_milestone_game_activity(g_draft, 500)#>>'{data,events}' IS DISTINCT FROM '1'
    THEN RAISE EXCEPTION 'Milestone consumer missed the normalized game outcome'; END IF;
  IF app.consume_milestone_game_activity(g_draft, 500)#>>'{data,events}' IS DISTINCT FROM '0'
    THEN RAISE EXCEPTION 'Repeated onboarding would count a game twice'; END IF;
  UPDATE app.match SET state = 'completed', started_at = now(), revision = revision + 1 WHERE id = m_draft;
  IF app.native_disclosure_source(g_draft, gc_draft)->>'completed' IS DISTINCT FROM 'true'
    THEN RAISE EXCEPTION 'Settled game lost completed disclosure'; END IF;

  SELECT next_competitive_sequence INTO seq_before FROM app.format WHERE id = draft_fmt FOR UPDATE;
  UPDATE app.format SET next_competitive_sequence = seq_before + 1 WHERE id = draft_fmt;
  INSERT INTO app.match_result(
    match_id, source_ref, outcome, winners_ref, committed_at,
    ranking_format_id, rank_sequence, winner_seat_ids, final_game_ids, source_game_result_id, terminal_kind
  ) VALUES (
    m_draft, 'test-draft:' || m_draft::text, 'win', 'test', now(),
    draft_fmt, seq_before, ARRAY[s_d1], ARRAY[g_draft], gr_draft, 'game_outcome'
  ) RETURNING id INTO mr_draft;

  rank_res := app.consume_ranked_match_result(mr_draft);
  IF rank_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Draft ranked settlement failed: %', rank_res;
  END IF;
  SELECT r.rating INTO r1_after FROM app.rank r WHERE r.account_id = a1 AND r.format_id = draft_fmt AND r.season_id = v_season_id;
  SELECT r.rating INTO r2_after FROM app.rank r WHERE r.account_id = a2 AND r.format_id = draft_fmt AND r.season_id = v_season_id;
  IF r1_after IS NULL OR r2_after IS NULL OR r1_after <= 1000 OR r2_after >= 1000 THEN
    RAISE EXCEPTION 'Expected Draft Elo to move (winner > 1000, loser < 1000), got % / %', r1_after, r2_after;
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_draft;

  -- 5. System-scheduled Collection Ranked Sealed event with AI backfill => competitive = false on AI round.
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', 'Test Ranked Sealed', 'sealed_deck', 'swiss',
    duel_profile, sealed_fmt, 'system_phantom', 'none',
    8, 2, 3, false, true, 'running'
  ) RETURNING id INTO ev_sealed;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_sealed, 0, 'human', a1, true) RETURNING id INTO ep_s1;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, ai_tier, is_system_ai_fill, is_ready)
  VALUES (ev_sealed, 1, 'ai', NULL, 'advanced', true, true) RETURNING id INTO ep_s_ai;

  -- All-AI participant array must fail cleanly.
  res := app.provision_scheduled_event_match_room(ev_sealed, ARRAY[ep_s_ai], 'bo1');
  IF res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'All-AI or single seat must fail, got %', res;
  END IF;

  res := app.provision_scheduled_event_match_room(ev_sealed, ARRAY[ep_s1, ep_s_ai], 'bo1');
  IF res->>'status' IS DISTINCT FROM 'success'
     OR COALESCE((res->'data'->>'competitive')::boolean, true) IS NOT FALSE
     OR COALESCE((res->'data'->>'allHuman')::boolean, true) IS NOT FALSE THEN
    RAISE EXCEPTION 'Expected AI-backfilled Sealed round to be non-competitive: %', res;
  END IF;
  sealed_room := (res->'data'->>'roomId')::uuid;

  IF EXISTS (SELECT 1 FROM app.room WHERE id = sealed_room AND competitive) THEN
    RAISE EXCEPTION 'AI-backfilled Sealed room incorrectly marked competitive';
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_sealed;

  -- 6. System-scheduled 4-player cEDH pod picks commander-ranked-bo1-v1 and competitive = true.
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', 'Test Ranked cEDH Pods', 'constructed', 'multiplayer_pods',
    cmd_profile, cmd_fmt, 'system_phantom', 'none',
    16, 4, 3, false, true, 'running'
  ) RETURNING id INTO ev_cmd;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_cmd, 0, 'human', a1, true) RETURNING id INTO ep_c1;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_cmd, 1, 'human', a2, true) RETURNING id INTO ep_c2;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_cmd, 2, 'human', a3, true) RETURNING id INTO ep_c3;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (ev_cmd, 3, 'human', a4, true) RETURNING id INTO ep_c4;

  -- bo3 on 4 seats must fail cleanly.
  res := app.provision_scheduled_event_match_room(ev_cmd, ARRAY[ep_c1, ep_c2, ep_c3, ep_c4], 'bo3');
  IF res->>'status' IS DISTINCT FROM 'fail' THEN
    RAISE EXCEPTION 'bo3 on 4-player pod must fail, got %', res;
  END IF;

  res := app.provision_scheduled_event_match_room(ev_cmd, ARRAY[ep_c1, ep_c2, ep_c3, ep_c4], 'bo1');
  IF res->>'status' IS DISTINCT FROM 'success'
     OR COALESCE((res->'data'->>'competitive')::boolean, false) IS NOT TRUE THEN
    RAISE EXCEPTION 'Expected 4-player scheduled cEDH pod to be competitive: %', res;
  END IF;
  cmd_room := (res->'data'->>'roomId')::uuid;
  IF NOT EXISTS (
    SELECT 1 FROM app.room r
    JOIN app.table_profile_revision tpr ON tpr.id = r.profile_id
    WHERE r.id = cmd_room AND tpr.revision_ref = 'commander-ranked-bo1-v1'
  ) THEN
    RAISE EXCEPTION 'Expected 4-player scheduled cEDH pod to bind commander-ranked-bo1-v1';
  END IF;
END $test$;
ROLLBACK;
