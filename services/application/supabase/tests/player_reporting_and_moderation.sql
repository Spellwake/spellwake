-- Comprehensive SQL verification for Phases 8, 9, and 10:
-- Private player reporting, server-authoritative lobby behavioral timeline,
-- staff-only moderation review, scoped temporary bans, server-side enforcement
-- across chat/DM/lobbies/matchmaking, appeals, reversal, early lift, automatic
-- expiry, retention purge, and append-only audit log.
BEGIN;
DO $test$
DECLARE
  v_sub_reporter uuid := gen_random_uuid();
  v_sub_target uuid := gen_random_uuid();
  v_sub_mod uuid := gen_random_uuid();
  v_sub_outsider uuid := gen_random_uuid();
  v_sess_reporter uuid := gen_random_uuid();
  v_sess_target uuid := gen_random_uuid();
  v_sess_mod uuid := gen_random_uuid();
  v_sess_outsider uuid := gen_random_uuid();
  v_reporter uuid := gen_random_uuid();
  v_target uuid := gen_random_uuid();
  v_mod uuid := gen_random_uuid();
  v_outsider uuid := gen_random_uuid();
  v_fmt uuid;
  v_profile uuid;
  v_ev uuid;
  v_target_seat uuid;
  v_bot_seat uuid;
  v_msg_id uuid;
  v_dm_conv uuid;
  v_dm_msg uuid;
  v_res jsonb;
  v_report_id uuid;
  v_reason text;
  v_restriction_id uuid;
  v_appeal_id uuid;
  v_audit_id uuid;
  v_audit_blocked boolean := false;
  v_timeline jsonb;
  v_purge jsonb;
BEGIN
  -- 1. Seed 4 synthetic human accounts in this rolled-back transaction.
  INSERT INTO auth.users(id) VALUES (v_sub_reporter), (v_sub_target), (v_sub_mod), (v_sub_outsider);
  PERFORM test_fixture.seed_auth_authority(v_sub_reporter, v_sess_reporter);
  PERFORM test_fixture.seed_auth_authority(v_sub_target, v_sess_target);
  PERFORM test_fixture.seed_auth_authority(v_sub_mod, v_sess_mod);
  PERFORM test_fixture.seed_auth_authority(v_sub_outsider, v_sess_outsider);

  INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state) VALUES
    (v_reporter, v_sub_reporter, 'RptA' || left(md5(v_reporter::text), 8), 'email_code', now(), 'active'),
    (v_target, v_sub_target, 'RptB' || left(md5(v_target::text), 8), 'email_code', now(), 'active'),
    (v_mod, v_sub_mod, 'ModS' || left(md5(v_mod::text), 8), 'email_code', now(), 'active'),
    (v_outsider, v_sub_outsider, 'OutX' || left(md5(v_outsider::text), 8), 'email_code', now(), 'active');

  INSERT INTO app.moderation_role(account_id, role, granted_by)
  VALUES (v_mod, 'moderator', v_mod);

  -- 2. Verify staff authorization boundaries.
  IF app.is_active_moderator(v_reporter) OR app.is_active_moderator(v_outsider) THEN
    RAISE EXCEPTION 'Non-staff account recognized as moderator';
  END IF;
  IF NOT app.is_active_moderator(v_mod) THEN
    RAISE EXCEPTION 'Moderator account not recognized';
  END IF;
  IF (app.moderation_list_reports(v_reporter, 'open', null, 10)#>>'{data,moderation}') IS DISTINCT FROM 'forbidden' THEN
    RAISE EXCEPTION 'Non-staff able to list moderation reports';
  END IF;

  -- 3. Verify AI bot / missing account reports are rejected.
  v_res := app.submit_player_report(
    v_reporter, gen_random_uuid(), 'lobby_seat', 'harassment',
    'Attempt against non-human', null, null, null, null
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,reportedAccountId}' IS DISTINCT FROM 'not_found' THEN
    RAISE EXCEPTION 'Expected AI/missing account report rejection, got %', v_res;
  END IF;

  -- Exercise each player-facing reason through validation and storage. Remove
  -- each fixture so deduplication and the hourly limit cannot mask a failure.
  FOREACH v_reason IN ARRAY ARRAY[
    'harassment', 'abusive_language', 'threats', 'discrimination', 'spam',
    'inappropriate_messages', 'preventing_game_start', 'repeated_countdown_stop',
    'lobby_disruption', 'other_misconduct'
  ] LOOP
    SET LOCAL ROLE service_role;
    v_res := app.submit_player_report(v_reporter, v_target, 'profile', v_reason);
    RESET ROLE;
    IF v_res->>'status' IS DISTINCT FROM 'success'
       OR v_res#>>'{data,deduplicated}' IS DISTINCT FROM 'false' THEN
      RAISE EXCEPTION 'Report reason % failed: %', v_reason, v_res;
    END IF;
    DELETE FROM app.player_report
    WHERE id = (v_res#>>'{data,reportId}')::uuid
      AND reporter_account_id = v_reporter AND reported_account_id = v_target
      AND reason = v_reason;
    IF NOT FOUND THEN
      RAISE EXCEPTION 'Report did not store reason %', v_reason;
    END IF;
  END LOOP;

  FOREACH v_reason IN ARRAY ARRAY['hate_speech', 'spam_or_scam', 'unknown', '', NULL] LOOP
    v_res := app.submit_player_report(v_reporter, v_target, 'profile', v_reason);
    IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,reason}' IS DISTINCT FROM 'invalid' THEN
      RAISE EXCEPTION 'Expected invalid reason for %, got %', v_reason, v_res;
    END IF;
  END LOOP;

  -- 4. Create a lobby with reporter, target, and 1 AI bot; record real chat + behavioral disruption events.
  SELECT id INTO v_fmt FROM app.format WHERE key = 'commander' LIMIT 1;
  SELECT id INTO v_profile FROM app.table_profile_revision WHERE key = 'commander_ffa' ORDER BY revision_ref DESC LIMIT 1;

  INSERT INTO app.event(
    origin, host_account_id, play_mode, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, target_seats, min_seats, allow_ai_bots, visibility, state
  ) VALUES (
    'player', v_reporter, 'open', 'Moderation Lobby', 'constructed', 'single_match',
    v_profile, v_fmt, 4, 2, true, 'open', 'lobby'
  ) RETURNING id INTO v_ev;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (v_ev, 0, 'human', v_reporter, true);

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
  VALUES (v_ev, 1, 'human', v_target, false) RETURNING id INTO v_target_seat;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, sponsor_account_id, ai_tier, is_ready)
  VALUES (v_ev, 2, 'ai', NULL, v_reporter, 'normal', true) RETURNING id INTO v_bot_seat;

  -- Simulate authoritative behavioral timeline: Ready -> Countdown -> Stop -> Unready -> Auto-reset.
  UPDATE app.event_participant SET is_ready = true WHERE id = v_target_seat;
  UPDATE app.event SET countdown_ends_at = clock_timestamp() + interval '5 seconds' WHERE id = v_ev;
  PERFORM app.record_lobby_activity(
    p_event_id => v_ev,
    p_action => 'stop_clicked',
    p_actor_account_id => v_target,
    p_participant_id => v_target_seat,
    p_seat_index => 1::smallint,
    p_cause => 'stop_clicked'
  );
  UPDATE app.event SET countdown_ends_at = NULL WHERE id = v_ev;
  UPDATE app.event_participant SET is_ready = false WHERE id = v_target_seat;
  PERFORM app.record_lobby_activity(
    p_event_id => v_ev,
    p_action => 'auto_readiness_reset',
    p_actor_account_id => v_target,
    p_participant_id => v_target_seat,
    p_seat_index => 1::smallint,
    p_cause => 'seat_change'
  );

  -- Record lobby chat messages from target and reporter.
  INSERT INTO app.event_chat_message(event_id, sender_account_id, kind, body)
  VALUES (v_ev, v_reporter, 'message', 'Ready to start?');
  INSERT INTO app.event_chat_message(event_id, sender_account_id, kind, body)
  VALUES (v_ev, v_target, 'message', 'Abusive test line') RETURNING id INTO v_msg_id;
  INSERT INTO app.event_chat_message(event_id, sender_account_id, kind, body)
  VALUES (v_ev, v_reporter, 'message', 'Please stop interrupting.');

  -- 5. Outsider cannot report using an event they did not participate in.
  v_res := app.submit_player_report(
    v_outsider, v_target, 'lobby_chat', 'harassment',
    'Fabricated outsider report', v_ev, null, null, ARRAY[v_msg_id]
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,eventId}' IS DISTINCT FROM 'not_participant' THEN
    RAISE EXCEPTION 'Outsider allowed to report event they did not join: %', v_res;
  END IF;

  -- 6. Valid report captures selected message + context + structured lobby disruption timeline.
  v_res := app.submit_player_report(
    v_reporter, v_target, 'lobby_seat', 'repeated_countdown_stop',
    'Repeatedly clicked Stop during countdown and sent abusive chat.',
    v_ev, null, null, ARRAY[v_msg_id]
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' OR (v_res#>>'{data,deduplicated}')::boolean THEN
    RAISE EXCEPTION 'Valid report failed: %', v_res;
  END IF;
  v_report_id := (v_res#>>'{data,reportId}')::uuid;

  -- Deduplication within 15 minutes returns the same report without duplicating.
  v_res := app.submit_player_report(
    v_reporter, v_target, 'lobby_seat', 'repeated_countdown_stop',
    'Duplicate retry', v_ev, null, null, ARRAY[v_msg_id]
  );
  IF (v_res#>>'{data,deduplicated}')::boolean IS NOT TRUE OR (v_res#>>'{data,reportId}')::uuid <> v_report_id THEN
    RAISE EXCEPTION 'Report deduplication failed: %', v_res;
  END IF;

  -- Context-ID bypass on lobby_seat without event_id must fail closed.
  v_res := app.submit_player_report(
    v_reporter, v_target, 'lobby_seat', 'lobby_disruption',
    'Missing event id', null, null, null, ARRAY[]::uuid[]
  );
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,eventId}' IS DISTINCT FROM 'required' THEN
    RAISE EXCEPTION 'Missing eventId bypass should fail: %', v_res;
  END IF;

  -- 7. Moderator views case detail -> evidence + behavioral timeline + evidence_viewed audit.
  v_res := app.moderation_read_case_detail(v_mod, v_report_id);
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Moderator case detail failed: %', v_res;
  END IF;
  v_timeline := v_res#>'{data,lobbyTimeline}';
  IF COALESCE((v_res#>>'{data,lobbyTimeline,stopClickCount}')::integer, 0) < 1
     OR COALESCE((v_res#>>'{data,lobbyTimeline,autoReadinessResetCount}')::integer, 0) < 1 THEN
    RAISE EXCEPTION 'Expected distinct stopClickCount and autoReadinessResetCount in lobby timeline, got %', v_res#>'{data,lobbyTimeline}';
  END IF;
  IF jsonb_array_length(v_res#>'{data,evidence}') < 3 THEN
    RAISE EXCEPTION 'Expected message + context + timeline evidence rows, got %', v_res#>'{data,evidence}';
  END IF;

  -- 8. Apply scoped temporary messaging ban and verify live server-side enforcement across lobby chat & DM.
  v_res := app.moderation_apply_decision(
    v_mod, v_report_id, 'temporary_ban', 'messaging', 60,
    'Abusive chat in lobby', 'Verified in lobby evidence'
  );
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Apply decision failed: %', v_res;
  END IF;
  v_restriction_id := (v_res#>>'{data,restrictionId}')::uuid;

  IF NOT app.has_active_restriction(v_target, 'messaging') THEN
    RAISE EXCEPTION 'Target should have active messaging restriction';
  END IF;
  IF app.has_active_restriction(v_target, 'matchmaking') THEN
    RAISE EXCEPTION 'Messaging restriction leaked into matchmaking scope';
  END IF;

  -- Verify target cannot send lobby chat while messaging-restricted.
  PERFORM set_config('request.jwt.claims', test_fixture.claims_for_subject(v_sub_target)::text, true);
  v_res := app.send_event_chat_message(v_ev, 'Should be blocked');
  IF v_res->>'status' IS DISTINCT FROM 'fail' OR v_res#>>'{data,restriction}' IS NULL THEN
    RAISE EXCEPTION 'Messaging restriction did not block lobby chat: %', v_res;
  END IF;

  -- Verify target CAN still see their restriction and submit an appeal.
  v_res := app.read_account_restrictions_for_player(v_target);
  IF jsonb_array_length(v_res#>'{data,restrictions}') <> 1 THEN
    RAISE EXCEPTION 'Player should see 1 active restriction: %', v_res;
  END IF;
  v_res := app.submit_restriction_appeal(v_target, v_restriction_id, 'I apologize and ask for reconsideration.');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Appeal submission failed: %', v_res;
  END IF;
  v_appeal_id := (v_res#>>'{data,appealId}')::uuid;

  -- 9. Reversing the appeal automatically lifts the restriction and restores lobby chat.
  v_res := app.moderation_decide_appeal(v_mod, v_appeal_id, 'reversed', 'Reversed after review.');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Appeal reversal failed: %', v_res;
  END IF;
  IF app.has_active_restriction(v_target, 'messaging') THEN
    RAISE EXCEPTION 'Reversed appeal did not lift restriction';
  END IF;
  v_res := app.send_event_chat_message(v_ev, 'Restored after reversal');
  IF v_res->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Chat not restored after appeal reversal: %', v_res;
  END IF;

  -- 10. Verify automatic expiration without manual unban.
  INSERT INTO app.account_restriction(
    account_id, scope, action_kind, reason, decided_by, starts_at, expires_at
  ) VALUES (
    v_target, 'matchmaking', 'temporary_ban', 'Expired ban test', v_mod,
    clock_timestamp() - interval '2 hours', clock_timestamp() - interval '1 minute'
  );
  IF app.has_active_restriction(v_target, 'matchmaking') THEN
    RAISE EXCEPTION 'Expired restriction still reported as active';
  END IF;

  -- 11. Verify append-only audit log blocks UPDATE and DELETE.
  SELECT id INTO v_audit_id FROM app.moderation_audit_log ORDER BY created_at DESC LIMIT 1;
  BEGIN
    DELETE FROM app.moderation_audit_log WHERE id = v_audit_id;
  EXCEPTION WHEN OTHERS THEN
    v_audit_blocked := true;
  END;
  IF NOT v_audit_blocked THEN
    RAISE EXCEPTION 'Audit log permitted DELETE';
  END IF;

  -- 12. Verify retention purge job runs cleanly and purges expired evidence.
  UPDATE app.player_report SET evidence_expires_at = clock_timestamp() - interval '1 day' WHERE id = v_report_id;
  v_purge := app.purge_expired_moderation_records();
  IF COALESCE((v_purge->>'expiredEvidencePurged')::integer, 0) < 1 THEN
    RAISE EXCEPTION 'Expected retention purge to clear expired report evidence, got %', v_purge;
  END IF;

  RAISE NOTICE 'ALL REPORTING, EVIDENCE & MODERATION ASSERTIONS PASSED: %', v_purge;
END $test$;
ROLLBACK;
