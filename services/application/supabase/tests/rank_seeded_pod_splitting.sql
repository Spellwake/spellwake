-- Phase 4 integration test: Rank-seeded pod splitting in app.assign_event_pods,
-- app.reseed_commander_pods_round, and app.sweep_collection_event_lifecycle. Covers:
--   1) 64-player Draft ('auto' -> 'snake_balanced') via trg_assign_pods_on_event_start: 8 pods of 8, identical avg rating.
--   2) 120-player Sealed ('auto' -> 'snake_balanced'): 15 pods of 8, identical avg rating.
--   3) 64-player Commander Pods ('auto' -> 'skill_bracketed') + reseed_commander_pods_round rating tie-break.
--   4) 24-player Draft with 6 AI backfill bots: 3 pods of 8, exactly 2 AI bots per pod.
--   5) Uneven pod sizes (13p Draft [7, 6] with 3 AI bots; 10p Commander [4, 3, 3] with 2 AI bots in bottom pod) + reseed AI below humans.
--   6) 2HG Sealed mixed pre-formed teams + higher-rated solos: zero pod overflow, strictly even pods, zero split teams.
--   7) 2HG human-only odd trim: drops unpartnered solo human instead of breaking a lower-rated pre-formed team.
--   8) Constructed Swiss with explicit 'skill_bracketed' (>=16): strictly non-overlapping skill flights.
--   9) 3HG odd-player trim: v_excess = 1 drops higher-rated solo; v_excess = 3 drops lowest-avg complete 3-player team atomically.
--  10) app.sweep_collection_event_lifecycle propagates pod_seeding_mode from app.collection_event_schedule to app.event.
--  11) format_id IS NULL under 'auto' -> 'snake_balanced' (default 1000 rating fallback).
--  12) format_id IS NULL with explicit 'random' override.
-- Runs inside a rolled-back transaction so local database state is untouched.
BEGIN;
DO $test$
DECLARE
  v_season_id uuid;
  v_policy jsonb;
  v_year bigint;
  v_quarter bigint;
  v_start timestamptz;
  v_end timestamptz;
  draft_fmt uuid;
  sealed_fmt uuid;
  cmd_fmt uuid;
  std_fmt uuid;
  duel_profile uuid;
  cmd_profile uuid;
  thg_profile uuid;
  three_hg_profile uuid;
  accounts uuid[] := ARRAY[]::uuid[];
  u_id uuid;
  a_id uuid;
  ev_id uuid;
  v_sched_id uuid;
  v_occ_id uuid;
  v_prop_mode text;
  res jsonb;
  v_min_avg numeric;
  v_max_avg numeric;
  v_band_violations integer;
  v_min_ai integer;
  v_max_ai integer;
  v_split_teams integer;
  v_solo_dropped boolean;
  v_team_dropped integer;
  v_other_dropped integer;
  v_odd_pods integer;
  v_unassigned integer;
  v_top_pod_ai integer;
  v_pod0_min numeric;
  v_pod1_max numeric;
  i integer;
BEGIN
  SELECT id, ranking_policy
  INTO v_season_id, v_policy
  FROM app.season
  WHERE state = 'active' AND start_at <= now() AND end_at > now()
  ORDER BY start_at DESC
  LIMIT 1;
  IF v_season_id IS NULL THEN
    v_year := extract(year FROM (now() AT TIME ZONE 'UTC'))::bigint;
    v_quarter := extract(quarter FROM (now() AT TIME ZONE 'UTC'))::bigint;
    v_start := make_timestamptz(v_year::integer, (v_quarter::integer * 3 - 2), 1, 0, 0, 0, 'UTC');
    v_end := ((v_start AT TIME ZONE 'UTC') + interval '3 months') AT TIME ZONE 'UTC';
    INSERT INTO app.season(year, quarter, start_at, end_at, policy_ref, state)
    VALUES (v_year, v_quarter, v_start, v_end, 'elo-v1-pod-test', 'active')
    RETURNING id, ranking_policy INTO v_season_id, v_policy;
  END IF;

  SELECT id INTO STRICT draft_fmt FROM app.format WHERE key = 'draft';
  SELECT id INTO STRICT sealed_fmt FROM app.format WHERE key = 'sealed';
  SELECT id INTO STRICT cmd_fmt FROM app.format WHERE key = 'commander';
  SELECT id INTO STRICT std_fmt FROM app.format WHERE key = 'standard';
  SELECT id INTO STRICT duel_profile FROM app.table_profile_revision WHERE key = 'duel_1v1' AND admission_qualification_ref IS NOT NULL ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT cmd_profile FROM app.table_profile_revision WHERE key = 'commander_ffa' AND admission_qualification_ref IS NOT NULL AND matchmaking_config IS NULL ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT thg_profile FROM app.table_profile_revision WHERE key = 'two_headed_giant' ORDER BY id ASC LIMIT 1;
  SELECT id INTO STRICT three_hg_profile FROM app.table_profile_revision WHERE key = 'three_headed_giant' ORDER BY id ASC LIMIT 1;

  -- Create 120 test accounts with strictly distinct ratings (1000..2190 step 10).
  FOR i IN 1..120 LOOP
    u_id := gen_random_uuid();
    a_id := gen_random_uuid();
    INSERT INTO auth.users(id) VALUES (u_id);
    INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state)
    VALUES (a_id, u_id, 'PodP' || lpad(i::text, 3, '0') || left(md5(a_id::text), 6), 'email_code', now(), 'active');
    accounts := array_append(accounts, a_id);

    INSERT INTO app.rank(account_id, format_id, season_id, tier, rating_ref, revision, finalized, rating) VALUES
      (a_id, draft_fmt, v_season_id, app.rank_tier(1000 + (i - 1) * 10, v_policy), 'seed:' || i::text, 0, false, 1000 + (i - 1) * 10),
      (a_id, sealed_fmt, v_season_id, app.rank_tier(1000 + (i - 1) * 10, v_policy), 'seed:' || i::text, 0, false, 1000 + (i - 1) * 10),
      (a_id, cmd_fmt, v_season_id, app.rank_tier(1000 + (i - 1) * 10, v_policy), 'seed:' || i::text, 0, false, 1000 + (i - 1) * 10),
      (a_id, std_fmt, v_season_id, app.rank_tier(1000 + (i - 1) * 10, v_policy), 'seed:' || i::text, 0, false, 1000 + (i - 1) * 10);
  END LOOP;

  -- 1. 64-player Draft ('auto' -> 'snake_balanced') triggered via trg_assign_pods_on_event_start!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '64p Ranked Draft', 'booster_draft', 'swiss',
    duel_profile, draft_fmt, 'system_phantom', 'none',
    64, 8, 5, false, true, 'lobby'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..64 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  -- Transition lobby -> drafting fires trg_assign_pods_on_event_start automatically.
  UPDATE app.event SET state = 'drafting' WHERE id = ev_id;

  SELECT min(pod_avg), max(pod_avg)
  INTO v_min_avg, v_max_avg
  FROM (
    SELECT ep.pod_index, avg(r.rating) AS pod_avg
    FROM app.event_participant ep
    JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = draft_fmt AND r.season_id = v_season_id
    WHERE ep.event_id = ev_id AND NOT ep.dropped
    GROUP BY ep.pod_index
  ) t;

  IF v_min_avg IS NULL OR v_min_avg <> v_max_avg THEN
    RAISE EXCEPTION 'Expected identical snake-seeded average rating across all 8 Draft pods via trigger, got min=% max=%', v_min_avg, v_max_avg;
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 2. 120-player Sealed ('auto' -> 'snake_balanced'): 15 pods of 8, identical average rating!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '120p Ranked Sealed', 'sealed_deck', 'swiss',
    duel_profile, sealed_fmt, 'system_phantom', 'none',
    120, 8, 5, false, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..120 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  IF res->>'status' IS DISTINCT FROM 'assigned'
     OR res->>'seedingMode' IS DISTINCT FROM 'snake_balanced'
     OR (res->>'podCount')::integer <> 15 THEN
    RAISE EXCEPTION '120p Sealed unexpected assign result: %', res;
  END IF;

  SELECT min(pod_avg), max(pod_avg)
  INTO v_min_avg, v_max_avg
  FROM (
    SELECT ep.pod_index, avg(r.rating) AS pod_avg
    FROM app.event_participant ep
    JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = sealed_fmt AND r.season_id = v_season_id
    WHERE ep.event_id = ev_id AND NOT ep.dropped
    GROUP BY ep.pod_index
  ) t;

  IF v_min_avg <> v_max_avg THEN
    RAISE EXCEPTION 'Expected identical snake-seeded average rating across all 15 Sealed pods, got min=% max=%', v_min_avg, v_max_avg;
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 3. 64-player Commander Pods ('auto' -> 'skill_bracketed'): 16 pods of 4, strictly contiguous bands!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '64p cEDH Pods', 'constructed', 'multiplayer_pods',
    cmd_profile, cmd_fmt, 'system_phantom', 'none',
    64, 4, 3, false, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..64 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  IF res->>'status' IS DISTINCT FROM 'assigned'
     OR res->>'seedingMode' IS DISTINCT FROM 'skill_bracketed'
     OR (res->>'podCount')::integer <> 16 THEN
    RAISE EXCEPTION '64p Commander Pods unexpected assign result: %', res;
  END IF;

  WITH bands AS (
    SELECT ep.pod_index, min(r.rating) AS min_r, max(r.rating) AS max_r
    FROM app.event_participant ep
    JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = cmd_fmt AND r.season_id = v_season_id
    WHERE ep.event_id = ev_id AND NOT ep.dropped
    GROUP BY ep.pod_index
  )
  SELECT count(*)::integer INTO v_band_violations
  FROM bands a
  JOIN bands b ON b.pod_index = a.pod_index + 1
  WHERE a.min_r <= b.max_r;

  IF v_band_violations <> 0 THEN
    RAISE EXCEPTION 'Expected strictly decreasing contiguous rating bands across 16 Commander pods, got % violations', v_band_violations;
  END IF;

  -- Test reseed_commander_pods_round rating tie-break on equal standings (all at 0 pts):
  UPDATE app.event SET current_round = 1 WHERE id = ev_id;
  res := app.reseed_commander_pods_round(ev_id);
  IF res->>'status' IS DISTINCT FROM 'reseeded' OR (res->>'currentRound')::integer <> 2 THEN
    RAISE EXCEPTION 'reseed_commander_pods_round failed: %', res;
  END IF;
  SELECT min(r.rating) INTO v_pod0_min
  FROM app.event_participant ep
  JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = cmd_fmt AND r.season_id = v_season_id
  WHERE ep.event_id = ev_id AND ep.pod_index = 0;
  SELECT max(r.rating) INTO v_pod1_max
  FROM app.event_participant ep
  JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = cmd_fmt AND r.season_id = v_season_id
  WHERE ep.event_id = ev_id AND ep.pod_index = 1;
  IF v_pod0_min <= v_pod1_max THEN
    RAISE EXCEPTION 'reseed_commander_pods_round failed to tie-break by rating: pod0_min=% pod1_max=%', v_pod0_min, v_pod1_max;
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 4. 24-player Draft with 18 humans + 6 AI bots => 3 pods of 8, EXACTLY 2 AI bots per pod!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '24p Draft AI Spread', 'booster_draft', 'swiss',
    duel_profile, draft_fmt, 'system_phantom', 'none',
    24, 8, 3, false, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..18 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;
  FOR i IN 19..24 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, ai_tier, is_system_ai_fill, is_ready)
    VALUES (ev_id, i - 1, 'ai', NULL, 'advanced', true, true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  SELECT min(ai_cnt), max(ai_cnt) INTO v_min_ai, v_max_ai
  FROM (
    SELECT pod_index, count(*) FILTER (WHERE controller_kind <> 'human')::integer AS ai_cnt
    FROM app.event_participant WHERE event_id = ev_id AND NOT dropped GROUP BY pod_index
  ) t;
  IF v_min_ai <> 2 OR v_max_ai <> 2 THEN
    RAISE EXCEPTION 'Expected exactly 2 AI bots in each of the 3 pods, got min=% max=%', v_min_ai, v_max_ai;
  END IF;

  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 5. Uneven pods with AI backfill:
  --    (a) 13p Draft [7, 6] with 3 AI bots -> 0 unassigned, 1-2 AI per pod;
  --    (b) 10p Commander [4, 3, 3] with 2 AI bots -> skill_bracketed keeps Pod 0 pure human!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '13p Uneven Draft', 'booster_draft', 'swiss',
    duel_profile, draft_fmt, 'system_phantom', 'none',
    16, 8, 3, false, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..10 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;
  FOR i IN 11..13 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, ai_tier, is_system_ai_fill, is_ready)
    VALUES (ev_id, i - 1, 'ai', NULL, 'advanced', true, true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  SELECT count(*)::integer INTO v_unassigned FROM app.event_participant WHERE event_id = ev_id AND NOT dropped AND pod_index IS NULL;
  SELECT min(ai_cnt), max(ai_cnt) INTO v_min_ai, v_max_ai
  FROM (SELECT pod_index, count(*) FILTER (WHERE controller_kind <> 'human')::integer AS ai_cnt FROM app.event_participant WHERE event_id = ev_id AND NOT dropped GROUP BY pod_index) t;
  IF v_unassigned <> 0 OR v_min_ai <> 1 OR v_max_ai <> 2 THEN
    RAISE EXCEPTION '13p uneven Draft AI spread failed: unassigned=% min_ai=% max_ai=%', v_unassigned, v_min_ai, v_max_ai;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '10p Uneven Commander', 'constructed', 'multiplayer_pods',
    cmd_profile, cmd_fmt, 'system_phantom', 'none',
    12, 4, 3, false, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..8 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;
  FOR i IN 9..10 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, ai_tier, is_system_ai_fill, is_ready)
    VALUES (ev_id, i - 1, 'ai', NULL, 'advanced', true, true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  SELECT count(*) FILTER (WHERE controller_kind <> 'human')::integer INTO v_top_pod_ai
  FROM app.event_participant WHERE event_id = ev_id AND NOT dropped AND pod_index = 0;
  IF v_top_pod_ai <> 0 THEN
    RAISE EXCEPTION 'Expected skill_bracketed top Commander Pod 0 to have 0 AI bots, got %', v_top_pod_ai;
  END IF;

  -- Reseed the same 10p Commander event (8 humans + 2 AI, all tied on 0 match points):
  -- AI bots must remain below all humans (0 AI in pod 0 and pod 1, both AI in pod 2).
  UPDATE app.event SET current_round = 1 WHERE id = ev_id;
  res := app.reseed_commander_pods_round(ev_id);
  IF res->>'status' IS DISTINCT FROM 'reseeded' OR (res->>'currentRound')::integer <> 2 THEN
    RAISE EXCEPTION 'reseed_commander_pods_round on mixed AI event failed: %', res;
  END IF;
  SELECT count(*) FILTER (WHERE controller_kind <> 'human')::integer INTO v_top_pod_ai
  FROM app.event_participant WHERE event_id = ev_id AND NOT dropped AND pod_index IN (0, 1);
  IF v_top_pod_ai <> 0 THEN
    RAISE EXCEPTION 'Expected reseed_commander_pods_round to rank AI below humans, got % AI in pods 0..1', v_top_pod_ai;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 6. 2HG Sealed mixed pre-formed teams (7 teams = 14 lower-rated players) + 2 HIGHER-rated solos:
  --    must NOT overflow pods or produce odd-sized 2HG pods!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_two_headed_giant, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '2HG Mixed Teams and Solos', 'prerelease_sealed', 'swiss',
    thg_profile, sealed_fmt, 'system_phantom', 'none',
    24, 4, 3, false, true, true, 'running'
  ) RETURNING id INTO ev_id;

  -- Lower-rated 7 teams (accounts 1..14) + higher-rated 2 solos (accounts 100, 101).
  FOR i IN 1..14 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], 'team-' || ((i + 1) / 2)::text, true);
  END LOOP;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
  VALUES (ev_id, 14, 'human', accounts[100], NULL, true), (ev_id, 15, 'human', accounts[101], NULL, true);

  res := app.assign_event_pods(ev_id);
  SELECT count(*)::integer INTO v_odd_pods
  FROM (SELECT pod_index, count(*) AS cnt FROM app.event_participant WHERE event_id = ev_id AND NOT dropped GROUP BY pod_index) t
  WHERE mod(cnt, 2) <> 0;
  SELECT count(*)::integer INTO v_split_teams
  FROM (SELECT team_ref FROM app.event_participant WHERE event_id = ev_id AND NOT dropped AND team_ref IS NOT NULL GROUP BY team_ref HAVING count(DISTINCT pod_index) > 1) s;
  IF v_odd_pods <> 0 OR v_split_teams <> 0 THEN
    RAISE EXCEPTION '2HG mixed teams+solos failed: odd_pods=% split_teams=%', v_odd_pods, v_split_teams;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 7. 2HG human-only odd trim: 8 pre-formed lower-rated human teams (accounts 1..16) + 1 HIGHER-rated solo (account 120)
  --    => MUST trim the solo player, NOT break a lower-rated pre-formed team!
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_two_headed_giant, is_ranked, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '2HG Human Odd Trim', 'prerelease_sealed', 'swiss',
    thg_profile, sealed_fmt, 'system_phantom', 'none',
    24, 4, 3, false, true, true, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..16 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], 'team-' || ((i + 1) / 2)::text, true);
  END LOOP;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
  VALUES (ev_id, 16, 'human', accounts[120], NULL, true);

  res := app.assign_event_pods(ev_id);
  SELECT dropped INTO v_solo_dropped FROM app.event_participant WHERE event_id = ev_id AND account_id = accounts[120];
  IF v_solo_dropped IS NOT TRUE THEN
    RAISE EXCEPTION 'Expected unpartnered solo human to be trimmed instead of breaking a pre-formed team';
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 8. Constructed Swiss with explicit 'skill_bracketed' (>=16) splits into skill flights cleanly.
  INSERT INTO app.event(
    origin, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, pod_seeding_mode, state
  ) VALUES (
    'system_scheduled', 'collection', 'open', '16p Bracketed Standard', 'constructed', 'swiss',
    duel_profile, std_fmt, 'system_phantom', 'none',
    16, 4, 4, false, true, 'skill_bracketed', 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..16 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  IF (res->>'podCount')::integer <> 2 OR res->>'seedingMode' IS DISTINCT FROM 'skill_bracketed' THEN
    RAISE EXCEPTION 'Bracketed 16p Standard Swiss failed: %', res;
  END IF;
  SELECT min(r.rating) INTO v_pod0_min FROM app.event_participant ep JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = std_fmt AND r.season_id = v_season_id WHERE ep.event_id = ev_id AND ep.pod_index = 0;
  SELECT max(r.rating) INTO v_pod1_max FROM app.event_participant ep JOIN app.rank r ON r.account_id = ep.account_id AND r.format_id = std_fmt AND r.season_id = v_season_id WHERE ep.event_id = ev_id AND ep.pod_index = 1;
  IF v_pod0_min <= v_pod1_max THEN
    RAISE EXCEPTION 'Bracketed Standard pods overlapped: pod0_min=% pod1_max=%', v_pod0_min, v_pod1_max;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 9a. 3HG odd-player trim (v_excess = 1): two 3-player human teams (rated 1000..1050) +
  --     1 solo human (rated 1500) => MUST drop the solo human, keeping both 3-player teams intact.
  INSERT INTO app.event(
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', accounts[1], 'open', 'open', '7p 3HG Solo Trim', 'constructed', 'swiss',
    three_hg_profile, std_fmt, 'open_free', 'none',
    6, 6, 3, false, false, 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..3 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], 'team-a', true);
  END LOOP;
  FOR i IN 4..6 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], 'team-b', true);
  END LOOP;
  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready)
  VALUES (ev_id, 6, 'human', accounts[51], NULL, true);

  res := app.assign_event_pods(ev_id);
  IF (res->>'dropped')::integer <> 1 THEN
    RAISE EXCEPTION '3HG 7p trim expected 1 drop, got %', res;
  END IF;
  SELECT dropped INTO v_solo_dropped FROM app.event_participant WHERE event_id = ev_id AND account_id = accounts[51];
  SELECT count(*)::integer INTO v_team_dropped FROM app.event_participant WHERE event_id = ev_id AND team_ref IS NOT NULL AND dropped;
  IF NOT COALESCE(v_solo_dropped, false) OR v_team_dropped <> 0 THEN
    RAISE EXCEPTION '3HG 7p trim broke a 3-player team! solo_dropped=% team_dropped=%', v_solo_dropped, v_team_dropped;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 9b. 3HG multi-seat trim atomicity (v_excess = 3): three complete 3-player human teams
  --     (team-a avg 1103.3 with one 1300 player, team-b avg 1210, team-c avg 1410)
  --     => MUST drop all 3 members of team-a atomically and shatter zero teams.
  INSERT INTO app.event(
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, state
  ) VALUES (
    'player', accounts[1], 'open', 'open', '9p 3HG Atomic Team Trim', 'constructed', 'swiss',
    three_hg_profile, std_fmt, 'open_free', 'none',
    6, 6, 3, false, false, 'running'
  ) RETURNING id INTO ev_id;

  INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, team_ref, is_ready) VALUES
    (ev_id, 0, 'human', accounts[1], 'team-a', true),
    (ev_id, 1, 'human', accounts[2], 'team-a', true),
    (ev_id, 2, 'human', accounts[31], 'team-a', true),
    (ev_id, 3, 'human', accounts[21], 'team-b', true),
    (ev_id, 4, 'human', accounts[22], 'team-b', true),
    (ev_id, 5, 'human', accounts[23], 'team-b', true),
    (ev_id, 6, 'human', accounts[41], 'team-c', true),
    (ev_id, 7, 'human', accounts[42], 'team-c', true),
    (ev_id, 8, 'human', accounts[43], 'team-c', true);

  res := app.assign_event_pods(ev_id);
  IF (res->>'dropped')::integer <> 3 THEN
    RAISE EXCEPTION '3HG 9p trim expected 3 drops, got %', res;
  END IF;
  SELECT count(*)::integer INTO v_team_dropped FROM app.event_participant WHERE event_id = ev_id AND team_ref = 'team-a' AND dropped;
  SELECT count(*)::integer INTO v_other_dropped FROM app.event_participant WHERE event_id = ev_id AND team_ref IN ('team-b', 'team-c') AND dropped;
  IF v_team_dropped <> 3 OR v_other_dropped <> 0 THEN
    RAISE EXCEPTION '3HG 9p trim failed atomic team drop! team_a_dropped=% other_dropped=%', v_team_dropped, v_other_dropped;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 10. app.sweep_collection_event_lifecycle propagates pod_seeding_mode from schedule -> event.
  INSERT INTO app.collection_event_schedule(
    slot_key, weekday, utc_hour, event_kind, title, format_key,
    entry_coins, burn_coins, min_players, max_players, trophy_title,
    enabled, pod_seeding_mode
  ) VALUES (
    'pod-mode-prop-test', 6, 18, 'weekly_swiss', 'Pod Mode Prop Test', 'standard',
    0, 0, 4, 32, 'Pod Mode Trophy', true, 'skill_bracketed'
  ) RETURNING id INTO v_sched_id;

  INSERT INTO app.collection_scheduled_occurrence(
    idempotency_key, schedule_id, event_kind, title, format_key,
    starts_at, state, entry_coins, burn_coins, min_players, max_players, trophy_title
  ) VALUES (
    'pod-mode-prop-occ-' || gen_random_uuid()::text, v_sched_id, 'weekly_swiss',
    'Pod Mode Prop Test', 'standard', now() + interval '10 minutes', 'scheduled',
    0, 0, 4, 32, 'Pod Mode Trophy'
  ) RETURNING id INTO v_occ_id;

  PERFORM app.sweep_collection_event_lifecycle(30);

  SELECT e.pod_seeding_mode INTO v_prop_mode
  FROM app.collection_scheduled_occurrence o
  JOIN app.event e ON e.id = o.unified_event_id
  WHERE o.id = v_occ_id;

  IF v_prop_mode IS DISTINCT FROM 'skill_bracketed' THEN
    RAISE EXCEPTION 'sweep_collection_event_lifecycle failed to propagate pod_seeding_mode: got %', v_prop_mode;
  END IF;

  -- 11. format_id IS NULL under 'auto' -> 'snake_balanced' falls back to 1000 rating cleanly.
  INSERT INTO app.event(
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, pod_seeding_mode, state
  ) VALUES (
    'player', accounts[1], 'open', 'open', '16p Auto Null-Format Draft', 'booster_draft', 'swiss',
    duel_profile, NULL, 'open_free', 'none',
    16, 8, 3, false, false, 'auto', 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..16 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  IF res->>'status' IS DISTINCT FROM 'assigned'
     OR res->>'seedingMode' IS DISTINCT FROM 'snake_balanced'
     OR (res->>'podCount')::integer <> 2 THEN
    RAISE EXCEPTION 'Auto null-format Draft failed: %', res;
  END IF;
  UPDATE app.event_participant SET active_commitment = false WHERE event_id = ev_id;

  -- 12. Open Play Draft with format_id IS NULL + explicit 'random' override degrades cleanly.
  INSERT INTO app.event(
    origin, host_account_id, play_mode, visibility, title, card_source, tournament_structure,
    table_profile_revision_id, format_id, limited_ownership, pack_funding_mode,
    target_seats, min_seats, total_rounds, allow_ai_bots, is_ranked, pod_seeding_mode, state
  ) VALUES (
    'player', accounts[1], 'open', 'open', '16p Random Draft', 'booster_draft', 'swiss',
    duel_profile, NULL, 'open_free', 'none',
    16, 8, 3, false, false, 'random', 'running'
  ) RETURNING id INTO ev_id;

  FOR i IN 1..16 LOOP
    INSERT INTO app.event_participant(event_id, seat_index, controller_kind, account_id, is_ready)
    VALUES (ev_id, i - 1, 'human', accounts[i], true);
  END LOOP;

  res := app.assign_event_pods(ev_id);
  IF res->>'status' IS DISTINCT FROM 'assigned'
     OR res->>'seedingMode' IS DISTINCT FROM 'random'
     OR (res->>'podCount')::integer <> 2 THEN
    RAISE EXCEPTION 'Random Draft (format_id IS NULL) failed: %', res;
  END IF;
END $test$;
ROLLBACK;
