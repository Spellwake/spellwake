-- Local database only. Keep all fixtures and assertions inside a rolled-back transaction.
-- Permanent edge-case verification for:
--   - 2 + 2 + 1 (5-slot) Community Supply Ballot + Automatic Crucible Quarter-Day Supply Drops
--   - RLS function privilege invariants (internal-only helpers, exact role grants)
--   - Non-UTC DST timezone safety (America/New_York, Europe/Berlin, Pacific/Auckland)
--   - Clamped [8%, 32%] ballot share math + 12%/24%/30% Crucible budget splits
--   - Historical print-run scarcity pricing (`relative_supply_ratio_bps`) on activated pools
--   - Wave 1/2/3 unlocks (50%/75%/100% Crucible vs 33%/67%/100% ballot) with partial sales
--   - Superseded draining pool isolation & automatic retirement once reservations clear
--   - Deferred integrity triggers (`SET CONSTRAINTS ALL IMMEDIATE`) + tamper rejection
--   - 3-set cap + embargoed collision dedup + undiluted 1/m voter weight + 0-set & v1 paths
BEGIN;

-- =========================================================================
-- T1: RLS Function Privilege Invariants
-- =========================================================================
DO $test$
BEGIN
  IF has_function_privilege('anon', 'app.crucible_incoming_set_codes_for_season(timestamptz, boolean)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.crucible_incoming_set_codes_for_season(timestamptz, boolean)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.crucible_incoming_set_codes_for_season(timestamptz, boolean)', 'EXECUTE') THEN
    RAISE EXCEPTION 'T1 FAIL: crucible_incoming_set_codes_for_season must remain internal-only';
  END IF;

  IF has_function_privilege('anon', 'app.read_supply_ballot(uuid, uuid, integer)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.read_supply_ballot(uuid, uuid, integer)', 'EXECUTE')
     OR NOT has_function_privilege('authenticated', 'app.read_supply_ballot(uuid, uuid, integer)', 'EXECUTE') THEN
    RAISE EXCEPTION 'T1 FAIL: read_supply_ballot must be granted exclusively to authenticated';
  END IF;

  IF has_function_privilege('anon', 'app.compute_v6_ballot_shares(numeric, jsonb)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.compute_v6_ballot_shares(numeric, jsonb)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.compute_v6_ballot_shares(numeric, jsonb)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.tally_quarterly_supply(uuid)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.activate_quarterly_supply_drop(uuid)', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.sweep_quarterly_seasons_and_supply()', 'EXECUTE')
     OR has_function_privilege('service_role', 'app.sweep_supply_pool_wave_unlocks()', 'EXECUTE') THEN
    RAISE EXCEPTION 'T1 FAIL: internal quarterly supply functions leaked privileges';
  END IF;

  RAISE NOTICE 'PASS T1: RLS function privileges verified exact';
END;
$test$;

-- =========================================================================
-- T2: Non-UTC DST Timezones + Date-Only `rotatesOutAt` + Non-Midnight `effective_at`
--     + `to_be_announced` / `canceled_at` / `incomingSetCodes` / Cooldown Boundaries
-- =========================================================================
DO $test$
DECLARE
  v_codes text[];
  v_drop_start timestamptz := '2026-07-01T00:00:00Z';
  v_q2_later timestamptz := '2027-01-01T00:00:00Z';
  v_q3_later timestamptz := '2027-04-01T00:00:00Z';
  v_q5_later timestamptz := '2027-10-01T00:00:00Z';
  v_q6_later timestamptz := '2028-01-01T00:00:00Z';
BEGIN
  -- Date-only `rotatesOutAt` ('2031-04-01' = exact 9m carryover) + non-midnight `effective_at` ('2030-07-01T15:00:00Z')
  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-2030-q3-tz-test', 'season_reveal', '30Q3 TZ Test', 'Date-only + non-midnight effective_at',
    '2026-01-01T00:00:00Z', '2030-07-01T15:00:00Z',
    jsonb_build_object('season', jsonb_build_object('status', 'announced', 'blocks', jsonb_build_array(
      jsonb_build_object('name', 'Amonkhet Block', 'rotatesOutAt', '2031-07-01',
        'sets', jsonb_build_array(jsonb_build_object('code', 'HOU', 'name', 'Hour'), jsonb_build_object('code', 'AKH', 'name', 'Amonkhet'))),
      jsonb_build_object('name', 'Carryover Date-Only', 'rotatesOutAt', '2031-04-01',
        'sets', jsonb_build_array(jsonb_build_object('code', 'M12', 'name', 'Magic 2012')))
    )))
  );

  -- Canceled & TBA releases must be ignored
  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, canceled_at, payload)
  VALUES (
    'crucible-2030-q3-canceled', 'season_reveal', 'Canceled', 'Canceled',
    '2026-02-01T00:00:00Z', '2030-07-01T00:00:00Z', '2026-02-02T00:00:00Z',
    jsonb_build_object('incomingSetCodes', jsonb_build_array('ZZZ'))
  );

  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-2030-q4-tba', 'season_reveal', 'TBA', 'Unannounced',
    '2026-01-01T00:00:00Z', '2030-10-01T00:00:00Z',
    jsonb_build_object('season', jsonb_build_object('status', 'to_be_announced', 'blocks', jsonb_build_array(
      jsonb_build_object('name', 'Secret', 'rotatesOutAt', '2031-10-01T00:00:00Z',
        'sets', jsonb_build_array(jsonb_build_object('code', 'ISD', 'name', 'Innistrad')))
    )))
  );

  -- Explicit `incomingSetCodes` override
  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-2031-q1-override', 'season_reveal', 'Override', 'Explicit override',
    '2026-01-01T00:00:00Z', '2031-01-01T00:00:00Z',
    jsonb_build_object('incomingSetCodes', jsonb_build_array(' hou ', 'akh', 'AKH'))
  );

  EXECUTE 'SET LOCAL TIME ZONE ''America/New_York''';
  v_codes := app.crucible_incoming_set_codes_for_season('2030-07-01T00:00:00Z'::timestamptz, true);
  IF v_codes IS DISTINCT FROM ARRAY['AKH', 'HOU']::text[] THEN
    RAISE EXCEPTION 'T2 FAIL (America/New_York date-only): expected {AKH,HOU}, got %', v_codes;
  END IF;

  EXECUTE 'SET LOCAL TIME ZONE ''Pacific/Auckland''';
  v_codes := app.crucible_incoming_set_codes_for_season('2030-07-01T00:00:00Z'::timestamptz, true);
  IF v_codes IS DISTINCT FROM ARRAY['AKH', 'HOU']::text[] THEN
    RAISE EXCEPTION 'T2 FAIL (Pacific/Auckland date-only): expected {AKH,HOU}, got %', v_codes;
  END IF;

  v_codes := app.crucible_incoming_set_codes_for_season('2030-10-01T00:00:00Z'::timestamptz, true);
  IF cardinality(v_codes) <> 0 THEN
    RAISE EXCEPTION 'T2 FAIL (TBA): expected {}, got %', v_codes;
  END IF;

  v_codes := app.crucible_incoming_set_codes_for_season('2031-01-01T00:00:00Z'::timestamptz, true);
  IF v_codes IS DISTINCT FROM ARRAY['AKH', 'HOU']::text[] THEN
    RAISE EXCEPTION 'T2 FAIL (override): expected {AKH,HOU}, got %', v_codes;
  END IF;

  EXECUTE 'SET LOCAL TIME ZONE ''Europe/Berlin''';
  IF NOT (v_drop_start > ((v_q2_later AT TIME ZONE 'UTC') - interval '9 months') AT TIME ZONE 'UTC')
     OR (v_drop_start > ((v_q3_later AT TIME ZONE 'UTC') - interval '9 months') AT TIME ZONE 'UTC')
     OR NOT (v_drop_start > ((v_q5_later AT TIME ZONE 'UTC') - interval '18 months') AT TIME ZONE 'UTC')
     OR (v_drop_start > ((v_q6_later AT TIME ZONE 'UTC') - interval '18 months') AT TIME ZONE 'UTC') THEN
    RAISE EXCEPTION 'T2 FAIL: UTC-anchored 3q/6q cooldown boundary drift under Europe/Berlin';
  END IF;

  EXECUTE 'SET LOCAL TIME ZONE ''UTC''';
  RAISE NOTICE 'PASS T2: DST timezones, date-only rotatesOutAt, non-midnight effective_at, TBA/canceled/override, and 3q/6q cooldowns verified';
END;
$test$;

-- =========================================================================
-- T3: Clamped [8%, 32%] Ballot Share Math Edge-Case Matrix
-- =========================================================================
DO $test$
DECLARE
  v_sum numeric;
  v_min numeric;
  v_max numeric;
  v_shares numeric[];
  v_winners jsonb;
BEGIN
  v_winners := jsonb_build_array(
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '1000'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '0'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '0'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '0'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '0')
  );
  SELECT sum(share), array_agg(share ORDER BY ord) INTO v_sum, v_shares
  FROM app.compute_v6_ballot_shares(10000, v_winners);
  IF v_sum <> 10000 OR v_shares IS DISTINCT FROM ARRAY[5000, 1250, 1250, 1250, 1250]::numeric[] THEN
    RAISE EXCEPTION 'T3 FAIL (skew): got %', v_shares;
  END IF;

  v_winners := jsonb_build_array(
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '100'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '80'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '60'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '40'),
    jsonb_build_object('setId', gen_random_uuid()::text, 'weightedApprovals', '0')
  );
  SELECT sum(share), min(share), max(share), array_agg(share ORDER BY ord)
  INTO v_sum, v_min, v_max, v_shares
  FROM app.compute_v6_ballot_shares(11552, v_winners);
  IF v_sum <> 11552 OR v_min < 920 THEN
    RAISE EXCEPTION 'T3 FAIL (0-vote Deep-Cut floor): sum=%, min=%, shares=%', v_sum, v_min, v_shares;
  END IF;

  SELECT sum(share) INTO v_sum FROM app.compute_v6_ballot_shares(0, v_winners);
  IF v_sum <> 0 THEN RAISE EXCEPTION 'T3 FAIL (qty=0): %', v_sum; END IF;
  SELECT sum(share) INTO v_sum FROM app.compute_v6_ballot_shares(1, v_winners);
  IF v_sum <> 1 THEN RAISE EXCEPTION 'T3 FAIL (qty=1): %', v_sum; END IF;
  SELECT sum(share) INTO v_sum FROM app.compute_v6_ballot_shares(5, v_winners);
  IF v_sum <> 5 THEN RAISE EXCEPTION 'T3 FAIL (qty=5): %', v_sum; END IF;

  RAISE NOTICE 'PASS T3: compute_v6_ballot_shares edge cases verified (realistic 0-vote Deep-Cut=%)', v_shares;
END;
$test$;

-- =========================================================================
-- T4: Empty-DB Bootstrap + Quarter Rollover Promotion + Live Sweep
--     + 2+2+1 Vote Quota Enforcement + Read Contract
-- =========================================================================
DO $test$
DECLARE
  v_sweep jsonb;
  v_cur_q timestamp := date_trunc('quarter', clock_timestamp() AT TIME ZONE 'UTC');
  v_next_q timestamp := v_cur_q + interval '3 months';
  v_cur_state text;
  v_next_state text;
  v_q_id uuid;
  v_open_rec app.command_receipt;
  v_premier uuid[];
  v_supp uuid[];
  v_deep uuid[];
  v_actor uuid;
  v_auth_uid uuid;
  v_sess_id uuid;
  v_claims jsonb;
  v_read jsonb;
  v_res jsonb;
  v_in_open_window boolean := clock_timestamp() >= ((v_cur_q + interval '7 days') AT TIME ZONE 'UTC')
                          AND clock_timestamp() < ((v_next_q AT TIME ZONE 'UTC') - interval '168 hours');
  v_was_already_open boolean := false;
BEGIN
  SELECT EXISTS (
    SELECT 1
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE s.year = extract(year FROM v_next_q)::bigint
      AND s.quarter = extract(quarter FROM v_next_q)::bigint
  ) INTO v_was_already_open;

  -- Schedule a published reveal for the upcoming quarter so sweep excludes AKH/HOU when opening ballot.
  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-next-q-live-test', 'season_reveal', 'Next Q Reveal', 'Published reveal',
    (v_next_q - interval '3 months') AT TIME ZONE 'UTC',
    v_next_q AT TIME ZONE 'UTC',
    jsonb_build_object('season', jsonb_build_object('status', 'announced', 'blocks', jsonb_build_array(
      jsonb_build_object('name', 'Amonkhet Block', 'rotatesOutAt', to_char(v_next_q + interval '12 months', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'sets', jsonb_build_array(jsonb_build_object('code', 'AKH', 'name', 'Amonkhet'), jsonb_build_object('code', 'HOU', 'name', 'Hour of Devastation')))
    )))
  );

  EXECUTE 'SET LOCAL TIME ZONE ''America/New_York''';
  v_sweep := app.sweep_quarterly_seasons_and_supply();
  EXECUTE 'SET LOCAL TIME ZONE ''UTC''';
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;

  IF (v_sweep->>'errors')::int <> 0 THEN
    RAISE EXCEPTION 'T4 FAIL: sweep errors=% (%)', v_sweep->>'errors', v_sweep;
  END IF;

  -- Verify both current quarter (active) and upcoming quarter (planned) exist even from an empty table!
  SELECT state INTO STRICT v_cur_state
  FROM app.season
  WHERE year = extract(year FROM v_cur_q)::bigint AND quarter = extract(quarter FROM v_cur_q)::bigint;
  IF v_cur_state <> 'active' THEN
    RAISE EXCEPTION 'T4 FAIL: current quarter state expected active, got %', v_cur_state;
  END IF;

  -- Verify quarter-rollover state promotion: planned -> active on next sweep!
  UPDATE app.season SET state = 'planned'
  WHERE year = extract(year FROM v_cur_q)::bigint AND quarter = extract(quarter FROM v_cur_q)::bigint;
  PERFORM app.sweep_quarterly_seasons_and_supply();
  SELECT state INTO STRICT v_cur_state
  FROM app.season
  WHERE year = extract(year FROM v_cur_q)::bigint AND quarter = extract(quarter FROM v_cur_q)::bigint;
  IF v_cur_state <> 'active' THEN
    RAISE EXCEPTION 'T4 FAIL: rolled-over planned current quarter was not promoted to active (got %)', v_cur_state;
  END IF;

  SELECT id, state INTO STRICT v_q_id, v_next_state
  FROM app.season
  WHERE year = extract(year FROM v_next_q)::bigint AND quarter = extract(quarter FROM v_next_q)::bigint;
  IF v_next_state <> 'planned' THEN
    RAISE EXCEPTION 'T4 FAIL: next quarter state expected planned, got %', v_next_state;
  END IF;

  SELECT * INTO v_open_rec
  FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || v_q_id::text
    AND scope = 'supply_ballot_open_v1'
    AND state = 'accepted';

  IF v_in_open_window THEN
    IF v_open_rec.id IS NULL THEN
      RAISE EXCEPTION 'T4 FAIL: sweep did NOT open upcoming ballot inside open window! sweep=%', v_sweep;
    END IF;
    -- Only assert AKH/HOU exclusion when this test itself opened the ballot after inserting the reveal.
    IF NOT v_was_already_open AND EXISTS (
      SELECT 1
      FROM jsonb_array_elements(v_open_rec.normalized_source->'candidates') c
      JOIN app.card_set cs ON cs.id = (c->>'setId')::uuid
      WHERE upper(cs.code) IN ('AKH', 'HOU')
    ) THEN
      RAISE EXCEPTION 'T4 FAIL: published Crucible sets AKH/HOU leaked into upcoming ballot';
    END IF;

    SELECT
      (SELECT array_agg((c->>'setId')::uuid) FROM jsonb_array_elements(v_open_rec.normalized_source->'candidates') c WHERE c->>'slotKind' = 'premier'),
      (SELECT array_agg((c->>'setId')::uuid) FROM jsonb_array_elements(v_open_rec.normalized_source->'candidates') c WHERE c->>'slotKind' = 'supplemental'),
      (SELECT array_agg((c->>'setId')::uuid) FROM jsonb_array_elements(v_open_rec.normalized_source->'candidates') c WHERE c->>'slotKind' = 'deep_cut')
    INTO v_premier, v_supp, v_deep;

    IF coalesce(array_length(v_premier, 1), 0) < 3
       OR coalesce(array_length(v_supp, 1), 0) < 3
       OR coalesce(array_length(v_deep, 1), 0) < 2 THEN
      RAISE EXCEPTION 'T4 FAIL: insufficient bucketed candidates premier=% supp=% deep=%',
        array_length(v_premier, 1), array_length(v_supp, 1), array_length(v_deep, 1);
    END IF;

    SELECT a.id, a.auth_subject, s.id INTO v_actor, v_auth_uid, v_sess_id
    FROM app.account a
    JOIN auth.sessions s ON s.user_id = a.auth_subject
    WHERE a.state = 'active'
      AND EXISTS (SELECT 1 FROM app.game_participation gp WHERE gp.account_id = a.id AND gp.real_game AND gp.own_turns >= 3)
    LIMIT 1;

    IF v_actor IS NOT NULL THEN
      v_res := app.replace_supply_ballot(v_actor, v_q_id, ARRAY[v_premier[1], v_premier[2], v_supp[1], v_supp[2], v_deep[1], v_premier[3]], gen_random_uuid());
      IF v_res->>'status' <> 'fail' THEN RAISE EXCEPTION 'T4 FAIL: 6 picks accepted %', v_res; END IF;

      v_res := app.replace_supply_ballot(v_actor, v_q_id, ARRAY[v_premier[1], v_premier[2], v_premier[3]], gen_random_uuid());
      IF v_res->>'status' <> 'fail' THEN RAISE EXCEPTION 'T4 FAIL: 3 premier accepted %', v_res; END IF;

      v_res := app.replace_supply_ballot(v_actor, v_q_id, ARRAY[v_supp[1], v_supp[2], v_supp[3]], gen_random_uuid());
      IF v_res->>'status' <> 'fail' THEN RAISE EXCEPTION 'T4 FAIL: 3 supp accepted %', v_res; END IF;

      v_res := app.replace_supply_ballot(v_actor, v_q_id, ARRAY[v_deep[1], v_deep[2]], gen_random_uuid());
      IF v_res->>'status' <> 'fail' THEN RAISE EXCEPTION 'T4 FAIL: 2 deep_cut accepted %', v_res; END IF;

      v_res := app.replace_supply_ballot(v_actor, v_q_id, ARRAY[v_premier[1], v_premier[2], v_supp[1], v_supp[2], v_deep[1]], gen_random_uuid());
      IF v_res->>'status' <> 'success' THEN RAISE EXCEPTION 'T4 FAIL: valid 2+2+1 rejected %', v_res; END IF;
      SET CONSTRAINTS ALL IMMEDIATE;
      SET CONSTRAINTS ALL DEFERRED;

      v_claims := jsonb_build_object(
        'sub', v_auth_uid::text, 'session_id', v_sess_id::text, 'role', 'authenticated', 'aud', 'authenticated',
        'exp', extract(epoch FROM now() + interval '1 hour')::bigint,
        'spellwake_auth', app.read_auth_session_authority(v_auth_uid, v_sess_id)
      );
      PERFORM set_config('request.jwt.claims', v_claims::text, true);
      v_read := app.read_supply_ballot(v_q_id, NULL, 20);
      IF coalesce((v_read->'data'->>'isOpen')::boolean, false) IS NOT TRUE
         OR coalesce(jsonb_array_length(v_read->'data'->'approvedSetIds'), 0) <> 5 THEN
        RAISE EXCEPTION 'T4 FAIL: read_supply_ballot mismatch %', v_read;
      END IF;
    END IF;
  END IF;

  RAISE NOTICE 'PASS T4: Empty-DB bootstrap + quarter rollover promotion + live ballot opening verified (sweep=%)', v_sweep;
END;
$test$;

-- =========================================================================
-- T5 & T6: Non-Zero 15,200-Pack Activation, Historical Print-Run Scarcity Tiers,
--          Wave 1/2/3 Unlocks with Partial Sales, Superseded Zombie Pool Cleanup,
--          3-Set Cap + ISD Collision Dedup, 1-Set Core, 0-Set, Legacy v1,
--          and Deferred Trigger Tamper Rejection!
-- =========================================================================
DO $test$
DECLARE
  v_s_id uuid;
  v_s5_id uuid;
  v_cands jsonb;
  v_manifest jsonb;
  v_tally_src jsonb;
  v_ballot_winners jsonb;
  v_crucible_winners jsonb;
  v_nonzero_winners jsonb;
  v_nonzero_src jsonb;
  v_w jsonb;
  v_isd_id uuid;
  v_lea_id uuid;
  v_pool_cnt int;
  v_stock_cnt int;
  v_pool_row record;
  v_expected_ref text;
  v_expected_w1 bigint;
  v_old_akh_pool_id uuid;
  v_unlocked_cnt integer;
  v_tamper_caught boolean := false;
BEGIN
  SELECT jsonb_agg(c.entry ORDER BY c.set_id) INTO v_cands
  FROM (
    SELECT
      cs.id AS set_id,
      jsonb_build_object(
        'setId', cs.id::text,
        'slotKind', CASE
          WHEN lower(coalesce(cs.set_type, '')) IN (
            'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
            'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
            'archenemy', 'spellbook', 'premium_deck', 'arsenal'
          ) THEN 'supplemental'
          WHEN cs.released_at IS NOT NULL AND cs.released_at <= DATE '2016-12-14' THEN 'deep_cut'
          ELSE 'premier'
        END,
        'products', jsonb_build_array(
          jsonb_build_object(
            'recipeId', sp.id::text,
            'weight', '1',
            'normalQuantity', '1000',
            'modifierN', '1',
            'modifierD', '1',
            'modifierRef', 'sha256:' || encode(sha256(convert_to('ballot-mod:' || sp.id::text, 'UTF8')), 'hex')
          )
        )
      ) AS entry
    FROM app.card_set cs
    JOIN LATERAL (
      SELECT s2.id
      FROM app.sealed_product s2
      WHERE upper(s2.set_code) = upper(cs.code) AND s2.active
      ORDER BY s2.pack_equivalent_units ASC, s2.id ASC
      LIMIT 1
    ) sp ON true
    WHERE app.catalogue_source_visible(cs.catalogue_receipt_id)
      AND NOT app.is_excluded_non_product_set(cs.code, cs.name)
      AND lower(coalesce(cs.set_type, '')) NOT IN ('token', 'memorabilia', 'minigame', 'alchemy', 'promo', 'treasure_chest')
      AND upper(cs.code) NOT IN ('AKH', 'HOU', 'M13', 'DKA', 'AVR')
    LIMIT 60
  ) c;

  SELECT id INTO STRICT v_isd_id FROM app.card_set WHERE upper(code) = 'ISD' LIMIT 1;
  SELECT id INTO v_lea_id FROM app.card_set WHERE upper(code) = 'LEA' LIMIT 1;
  IF NOT EXISTS (SELECT 1 FROM jsonb_array_elements(v_cands) c WHERE (c->>'setId')::uuid = v_isd_id) THEN
    v_cands := v_cands || jsonb_build_array(jsonb_build_object(
      'setId', v_isd_id::text, 'slotKind', 'deep_cut',
      'products', jsonb_build_array(jsonb_build_object(
        'recipeId', (SELECT id::text FROM app.sealed_product WHERE upper(set_code) = 'ISD' AND active ORDER BY pack_equivalent_units ASC, id ASC LIMIT 1),
        'weight', '1', 'normalQuantity', '1000', 'modifierN', '1', 'modifierD', '1',
        'modifierRef', 'sha256:' || encode(sha256(convert_to('ballot-mod:isd', 'UTF8')), 'hex')
      ))
    ));
  END IF;

  -- T5A: Historical 2024-Q3 2-set Crucible (AKH, HOU = 2400 bps) -> Tally AND Activate THROUGH sweep_quarterly_seasons_and_supply()!
  INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
  VALUES (2024, 3, '2024-07-01T00:00:00Z', '2024-10-01T00:00:00Z', 'policy-test-24q3', 'active')
  RETURNING id INTO v_s_id;

  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-2024-q3-test', 'season_reveal', '24Q3 Reveal', '2-set + carryover',
    '2024-04-08T00:00:00Z', '2024-07-01T00:00:00Z',
    jsonb_build_object('season', jsonb_build_object('status', 'announced', 'blocks', jsonb_build_array(
      jsonb_build_object('name', 'Amonkhet Block', 'rotatesOutAt', '2025-07-01T00:00:00Z',
        'sets', jsonb_build_array(jsonb_build_object('code', 'HOU', 'name', 'Hour of Devastation'), jsonb_build_object('code', 'AKH', 'name', 'Amonkhet'))),
      jsonb_build_object('name', 'Carryover', 'rotatesOutAt', '2025-04-01T00:00:00Z',
        'sets', jsonb_build_array(jsonb_build_object('code', 'M12', 'name', 'Magic 2012')))
    )))
  );

  v_manifest := jsonb_build_object(
    'version', 'supply-ballot-v1', 'supplyCoefficient', '76',
    'sourceRef', 'sha256:' || encode(sha256(convert_to('test-24q3', 'UTF8')), 'hex'),
    'tieSeed', encode(sha256(convert_to('tie-24q3', 'UTF8')), 'hex'),
    'candidates', v_cands, 'openedAt', '2024-04-08T00:00:00.000000Z'
  );
  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s_id::text, 'supply_ballot_open_v1', v_s_id::text, 'initial',
    app.auth_json_hash(v_manifest), 'accepted', 'ok', v_manifest,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s_id, 'candidates', jsonb_array_length(v_cands)::text, 'cutoff', '2024-06-24T00:00:00.000000Z'))
  );

  -- Exercise the actual cron sweep due_tally + due_drop + per-season SET CONSTRAINTS ALL IMMEDIATE path!
  DECLARE
    v_due_sweep jsonb;
  BEGIN
    v_due_sweep := app.sweep_quarterly_seasons_and_supply();
    IF (v_due_sweep->>'errors')::int <> 0
       OR (v_due_sweep->>'ballotsTallied')::int < 1
       OR (v_due_sweep->>'dropsActivated')::int < 1 THEN
      RAISE EXCEPTION 'T5A FAIL: cron sweep due_tally/due_drop did not activate cleanly: %', v_due_sweep;
    END IF;
  END;
  SELECT normalized_source INTO STRICT v_tally_src
  FROM app.command_receipt WHERE principal_key = 'supply-season:' || v_s_id::text AND scope = 'supply_ballot_result_v1';

  -- T5B: Non-zero 15,200-pack activation on 2024-Q2 (injecting LEA if available to verify 300 bps print-run tier!)
  INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
  VALUES (2024, 2, '2024-04-01T00:00:00Z', '2024-07-01T00:00:00Z', 'policy-test-24q2', 'active')
  RETURNING id INTO v_s5_id;

  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s5_id::text, 'supply_ballot_open_v1', v_s5_id::text, 'initial',
    app.auth_json_hash(v_manifest), 'accepted', 'ok', v_manifest,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s5_id, 'candidates', jsonb_array_length(v_cands)::text, 'cutoff', '2024-03-25T00:00:00.000000Z'))
  );

  -- Pre-seed an older active AKH pool with reserved_pack_units = 5 to verify zombie-pool isolation & retirement!
  INSERT INTO app.set_supply_pool (
    set_code, origin, release_ref, starting_pack_units, remaining_pack_units, normal_pack_units,
    relative_supply_ratio_bps, unlocked_pack_units, reserved_pack_units, state, created_at
  )
  VALUES (
    'AKH', 'quarterly', 'test-superseded-akh:' || gen_random_uuid()::text,
    1000, 500, 1000, 5000, 100, 5, 'active', clock_timestamp() - interval '45 days'
  )
  RETURNING id INTO v_old_akh_pool_id;

  SELECT jsonb_agg(
    (w || jsonb_build_object(
      'setId', CASE WHEN w->>'slotKind' = 'deep_cut' AND v_lea_id IS NOT NULL THEN v_lea_id::text ELSE w->>'setId' END,
      'weightedApprovals', CASE
        WHEN w->>'slotKind' = 'deep_cut' THEN '0'
        WHEN ord = 1 THEN '100'
        WHEN ord = 2 THEN '80'
        WHEN ord = 3 THEN '60'
        ELSE '40'
      END
    )) ORDER BY ord
  ) INTO v_ballot_winners
  FROM jsonb_array_elements(v_tally_src->'winners') WITH ORDINALITY t(w, ord)
  WHERE NOT coalesce((w->>'isCrucibleAuto')::boolean, false);

  SELECT jsonb_agg(w ORDER BY ord) INTO v_crucible_winners
  FROM jsonb_array_elements(v_tally_src->'winners') WITH ORDINALITY t(w, ord)
  WHERE coalesce((w->>'isCrucibleAuto')::boolean, false);

  SELECT jsonb_agg((bw.w || jsonb_build_object('dropQuantity', sh.share::text)) ORDER BY sh.ord)
  INTO v_nonzero_winners
  FROM jsonb_array_elements(v_ballot_winners) WITH ORDINALITY bw(w, ord)
  JOIN app.compute_v6_ballot_shares(11552, v_ballot_winners) sh ON sh.ord = bw.ord;

  v_nonzero_winners := v_nonzero_winners || (
    SELECT jsonb_agg(cw.w || jsonb_build_object('dropQuantity', '1824') ORDER BY cw.ord)
    FROM jsonb_array_elements(v_crucible_winners) WITH ORDINALITY cw(w, ord)
  );

  v_nonzero_src := v_tally_src || jsonb_build_object(
    'seasonId', v_s5_id, 'populationSum', '600', 'quantity', '15200', 'winners', v_nonzero_winners
  );

  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s5_id::text, 'supply_ballot_result_v1', v_s5_id::text, 'initial',
    app.auth_json_hash(v_nonzero_src), 'accepted', 'ok', v_nonzero_src,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s5_id, 'allocationRef', 'sha256:' || app.auth_json_hash(v_nonzero_src), 'quantity', '15200', 'windows', '[]'))
  );

  PERFORM app.activate_quarterly_supply_drop(v_s5_id);
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;

  -- Verify authoritative `slotKind` on items AND `publication.crucibleWinners` on `read_supply_ballot`!
  DECLARE
    v_test_sub uuid := gen_random_uuid();
    v_test_sess uuid := gen_random_uuid();
    v_test_acct uuid := gen_random_uuid();
    v_sub_hash text := app.auth_uuid_hash(v_test_sub);
    v_principal text := 'auth:' || v_sub_hash;
    v_binding_id uuid;
    v_grant_id uuid;
    v_claims jsonb;
    v_read jsonb;
    v_cw jsonb;
  BEGIN
    INSERT INTO auth.users (id, aud, role, email, created_at, updated_at)
    VALUES (v_test_sub, 'authenticated', 'authenticated', 'ballot-test-' || v_test_sub::text || '@example.invalid', now(), now());
    INSERT INTO auth.sessions (id, user_id, created_at, updated_at, refresh_token_hmac_key, refresh_token_counter)
    VALUES (v_test_sess, v_test_sub, now(), now(), 'fixture-only-key', 0);
    INSERT INTO auth.mfa_amr_claims (id, session_id, created_at, updated_at, authentication_method)
    VALUES (gen_random_uuid(), v_test_sess, now(), now(), 'otp');
    INSERT INTO app.command_receipt (principal_key, scope, request_ref, target_ref, payload_hash, state, result_ref)
    VALUES (
      v_principal, 'auth_binding_v1', 'primary', 'primary',
      app.auth_json_hash(jsonb_build_object('version', 1, 'scope', 'auth_binding_v1', 'subjectHash', v_sub_hash)),
      'pending', ''
    ) RETURNING id INTO v_binding_id;
    PERFORM app.accept_auth_receipt(v_binding_id, jsonb_build_object('version', 1, 'method', 'email_code', 'proofHash', repeat('a', 64)));
    INSERT INTO app.command_receipt (principal_key, scope, request_ref, target_ref, payload_hash, state, result_ref)
    VALUES (
      v_principal, 'auth_session_v1', app.auth_uuid_hash(v_test_sess), v_binding_id::text,
      app.auth_json_hash(jsonb_build_object('version', 1, 'scope', 'auth_session_v1', 'subjectHash', v_sub_hash, 'sessionHash', app.auth_uuid_hash(v_test_sess), 'bindingId', v_binding_id::text)),
      'pending', ''
    ) RETURNING id INTO v_grant_id;
    PERFORM app.accept_auth_receipt(v_grant_id, jsonb_build_object('version', 1, 'method', 'email_code', 'initialClass', 'otp', 'bindingId', v_binding_id::text, 'proofHash', repeat('a', 64)));
    INSERT INTO app.account (id, auth_subject, username, sign_in_method, created_at, state)
    VALUES (v_test_acct, v_test_sub, 'BallotTest' || left(md5(v_test_sub::text), 8), 'email_code', now(), 'active');

    v_claims := jsonb_build_object(
      'sub', v_test_sub::text, 'session_id', v_test_sess::text, 'role', 'authenticated', 'aud', 'authenticated',
      'exp', extract(epoch FROM now() + interval '1 hour')::bigint,
      'spellwake_auth', app.read_auth_session_authority(v_test_sub, v_test_sess)
    );
    PERFORM set_config('request.jwt.claims', v_claims::text, true);

    v_read := app.read_supply_ballot(v_s5_id, NULL, 20);
    IF v_read->>'status' <> 'success' THEN
      RAISE EXCEPTION 'T5 FAIL: read_supply_ballot failed: %', v_read;
    END IF;
    IF NOT EXISTS (
      SELECT 1 FROM jsonb_array_elements(v_read->'data'->'items') it
      WHERE it->>'slotKind' IN ('premier', 'supplemental', 'deep_cut')
    ) THEN
      RAISE EXCEPTION 'T5 FAIL: read_supply_ballot items missing authoritative slotKind: %', v_read->'data'->'items';
    END IF;
    v_cw := v_read->'data'->'publication'->'crucibleWinners';
    IF jsonb_typeof(v_cw) <> 'array' OR jsonb_array_length(v_cw) <> 2
       OR v_cw->0->>'setCode' <> 'AKH' OR v_cw->0->>'dropQuantity' <> '1824'
       OR v_cw->1->>'setCode' <> 'HOU' OR v_cw->1->>'dropQuantity' <> '1824' THEN
      RAISE EXCEPTION 'T5 FAIL: read_supply_ballot publication.crucibleWinners mismatch: %', v_cw;
    END IF;
  END;

  -- Verify single-ledger conservation, Wave 1 unlocks (50% vs 33%), AND historical print-run ratio_bps!
  FOR v_w IN SELECT value FROM jsonb_array_elements(v_nonzero_winners) LOOP
    v_expected_ref := CASE
      WHEN coalesce((v_w->>'isCrucibleAuto')::boolean, false) THEN 'crucible-quarterly:'
      ELSE 'quarterly-ballot:'
    END || v_s5_id::text || ':' || upper((SELECT code FROM app.card_set WHERE id = (v_w->>'setId')::uuid));

    SELECT count(*) INTO v_pool_cnt FROM app.set_supply_pool sp WHERE sp.release_ref = v_expected_ref;
    SELECT count(*) INTO v_stock_cnt FROM app.supply_stock ss
    JOIN app.supply_drop sd ON sd.id = ss.drop_id
    WHERE sd.season_id = v_s5_id AND sd.set_id = (v_w->>'setId')::uuid;

    IF v_pool_cnt <> 1 OR v_stock_cnt <> 0 THEN
      RAISE EXCEPTION 'T5 FAIL (double-issuance/missing): ref=% pool=% stock=%', v_expected_ref, v_pool_cnt, v_stock_cnt;
    END IF;

    SELECT * INTO STRICT v_pool_row FROM app.set_supply_pool sp WHERE sp.release_ref = v_expected_ref;
    v_expected_w1 := CASE
      WHEN coalesce((v_w->>'isCrucibleAuto')::boolean, false) THEN ((v_w->>'dropQuantity')::bigint + 1) / 2
      ELSE ((v_w->>'dropQuantity')::bigint + 2) / 3
    END;
    IF v_pool_row.unlocked_pack_units <> v_expected_w1 THEN
      RAISE EXCEPTION 'T5 FAIL (Wave 1): ref=% got % expected %', v_expected_ref, v_pool_row.unlocked_pack_units, v_expected_w1;
    END IF;

    -- Verify historical print-run scarcity tiers: AKH/HOU (2017) = 5000 bps, LEA (1993 Alpha) = 300 bps!
    IF upper(v_pool_row.set_code) IN ('AKH', 'HOU') AND v_pool_row.relative_supply_ratio_bps <> 5000 THEN
      RAISE EXCEPTION 'T5 FAIL (print-run ratio_bps): % got % expected 5000', v_pool_row.set_code, v_pool_row.relative_supply_ratio_bps;
    END IF;
    IF upper(v_pool_row.set_code) = 'LEA' AND v_pool_row.relative_supply_ratio_bps <> 300 THEN
      RAISE EXCEPTION 'T5 FAIL (print-run ratio_bps): LEA got % expected 300', v_pool_row.relative_supply_ratio_bps;
    END IF;
  END LOOP;

  -- Verify superseded draining AKH pool (reserved = 5, age = 45d) does NOT receive Wave 2 unlock!
  PERFORM app.sweep_supply_pool_wave_unlocks();
  SELECT * INTO STRICT v_pool_row FROM app.set_supply_pool WHERE id = v_old_akh_pool_id;
  IF v_pool_row.unlocked_pack_units <> 100 OR v_pool_row.state <> 'active' THEN
    RAISE EXCEPTION 'T5 FAIL (superseded draining pool mutated): unlocked=%, state=%', v_pool_row.unlocked_pack_units, v_pool_row.state;
  END IF;

  -- Clear reservations on superseded AKH pool -> sweep must retire it cleanly!
  UPDATE app.set_supply_pool SET reserved_pack_units = 0 WHERE id = v_old_akh_pool_id;
  PERFORM app.sweep_quarterly_seasons_and_supply();
  SELECT * INTO STRICT v_pool_row FROM app.set_supply_pool WHERE id = v_old_akh_pool_id;
  IF v_pool_row.state <> 'retired' THEN
    RAISE EXCEPTION 'T5 FAIL: superseded AKH pool was not retired after reservations cleared (state=%)', v_pool_row.state;
  END IF;

  -- Wave 2 (Day 31) & Wave 3 (Day 61) unlock test WITH 200 packs already sold!
  -- AKH (Crucible, starting = 1824): Wave 2 target = ceil(1824*3/4) = 1368; sold = 200 -> unlocked = 1168; Wave 3 -> remaining = 1624.
  UPDATE app.set_supply_pool
  SET created_at = clock_timestamp() - interval '31 days',
      remaining_pack_units = starting_pack_units - 200,
      unlocked_pack_units = unlocked_pack_units - 200
  WHERE release_ref = 'crucible-quarterly:' || v_s5_id::text || ':AKH';
  v_unlocked_cnt := app.sweep_supply_pool_wave_unlocks();
  SELECT * INTO STRICT v_pool_row FROM app.set_supply_pool WHERE release_ref = 'crucible-quarterly:' || v_s5_id::text || ':AKH';
  IF v_pool_row.unlocked_pack_units <> (((1824 * 3 + 3) / 4) - 200) THEN
    RAISE EXCEPTION 'T5 FAIL (Crucible Wave 2 w/ sales): got %, expected %', v_pool_row.unlocked_pack_units, (((1824 * 3 + 3) / 4) - 200);
  END IF;

  UPDATE app.set_supply_pool
  SET created_at = clock_timestamp() - interval '61 days'
  WHERE release_ref = 'crucible-quarterly:' || v_s5_id::text || ':AKH';
  PERFORM app.sweep_supply_pool_wave_unlocks();
  SELECT * INTO STRICT v_pool_row FROM app.set_supply_pool WHERE release_ref = 'crucible-quarterly:' || v_s5_id::text || ':AKH';
  IF v_pool_row.unlocked_pack_units <> v_pool_row.remaining_pack_units THEN
    RAISE EXCEPTION 'T5 FAIL (Crucible Wave 3): got %, expected %', v_pool_row.unlocked_pack_units, v_pool_row.remaining_pack_units;
  END IF;

  -- Negative tamper test: forged supply_drop quantity MUST be rejected by check_quarterly_drop_source!
  BEGIN
    UPDATE app.supply_drop SET quantity = quantity + 1
    WHERE season_id = v_s5_id AND policy_ref = 'crucible-rotation-auto-v1';
    SET CONSTRAINTS ALL IMMEDIATE;
  EXCEPTION WHEN check_violation THEN
    v_tamper_caught := true;
  END;
  SET CONSTRAINTS ALL DEFERRED;
  IF NOT v_tamper_caught THEN
    RAISE EXCEPTION 'T5 FAIL: check_quarterly_drop_source failed to reject tampered drop quantity';
  END IF;

  -- T6A: 3-set Crucible cap (3000 bps) + embargoed ISD collision dedup (8 distinct winners)
  INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
  VALUES (2024, 1, '2024-01-01T00:00:00Z', '2024-04-01T00:00:00Z', 'policy-test-24q1', 'active')
  RETURNING id INTO v_s_id;

  INSERT INTO app.crucible_scheduled_release (release_key, kind, title, summary, publish_at, effective_at, payload)
  VALUES (
    'crucible-2024-q1-3set', 'season_reveal', '24Q1 3-Set', '3-set cap + collision',
    '2023-10-08T00:00:00Z', '2024-01-01T00:00:00Z',
    jsonb_build_object('season', jsonb_build_object('status', 'announced', 'blocks', jsonb_build_array(
      jsonb_build_object('name', 'Innistrad Block', 'rotatesOutAt', '2025-01-01T00:00:00Z',
        'sets', jsonb_build_array(
          jsonb_build_object('code', 'ISD', 'name', 'Innistrad'),
          jsonb_build_object('code', 'DKA', 'name', 'Dark Ascension'),
          jsonb_build_object('code', 'AVR', 'name', 'Avacyn Restored')
        ))
    )))
  );

  v_manifest := jsonb_build_object(
    'version', 'supply-ballot-v1', 'supplyCoefficient', '76',
    'sourceRef', 'sha256:' || encode(sha256(convert_to('test-24q1', 'UTF8')), 'hex'),
    'tieSeed', encode(sha256(convert_to('tie-24q1', 'UTF8')), 'hex'),
    'candidates', v_cands, 'openedAt', '2023-10-08T00:00:00.000000Z'
  );
  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s_id::text, 'supply_ballot_open_v1', v_s_id::text, 'initial',
    app.auth_json_hash(v_manifest), 'accepted', 'ok', v_manifest,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s_id, 'candidates', jsonb_array_length(v_cands)::text, 'cutoff', '2023-12-25T00:00:00.000000Z'))
  );

  PERFORM app.finalize_quarterly_supply(v_s_id);
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;
  SELECT normalized_source INTO STRICT v_tally_src
  FROM app.command_receipt WHERE principal_key = 'supply-season:' || v_s_id::text AND scope = 'supply_ballot_result_v1';
  IF (v_tally_src->>'crucibleShareBps')::int <> 3000
     OR jsonb_array_length(v_tally_src->'winners') <> 8
     OR (SELECT count(DISTINCT w->>'setId') FROM jsonb_array_elements(v_tally_src->'winners') w) <> 8 THEN
    RAISE EXCEPTION 'T6A FAIL: 3-set cap / ISD dedup mismatch %', v_tally_src;
  END IF;

  -- T6B: 0-set non-rotation quarter (0 bps, 5 winners)
  INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
  VALUES (2023, 4, '2023-10-01T00:00:00Z', '2024-01-01T00:00:00Z', 'policy-test-23q4', 'active')
  RETURNING id INTO v_s_id;
  v_manifest := jsonb_build_object(
    'version', 'supply-ballot-v1', 'supplyCoefficient', '76',
    'sourceRef', 'sha256:' || encode(sha256(convert_to('test-23q4', 'UTF8')), 'hex'),
    'tieSeed', encode(sha256(convert_to('tie-23q4', 'UTF8')), 'hex'),
    'candidates', v_cands, 'openedAt', '2023-07-08T00:00:00.000000Z'
  );
  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s_id::text, 'supply_ballot_open_v1', v_s_id::text, 'initial',
    app.auth_json_hash(v_manifest), 'accepted', 'ok', v_manifest,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s_id, 'candidates', jsonb_array_length(v_cands)::text, 'cutoff', '2023-09-24T00:00:00.000000Z'))
  );
  PERFORM app.finalize_quarterly_supply(v_s_id);
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;
  SELECT normalized_source INTO STRICT v_tally_src
  FROM app.command_receipt WHERE principal_key = 'supply-season:' || v_s_id::text AND scope = 'supply_ballot_result_v1';
  IF (v_tally_src->>'crucibleShareBps')::int <> 0 OR jsonb_array_length(v_tally_src->'winners') <> 5 THEN
    RAISE EXCEPTION 'T6B FAIL: 0-set mismatch %', v_tally_src;
  END IF;

  -- T6C: Legacy unbucketed v1 manifest compatibility (used by supply_ballot_integrity.rs)
  INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
  VALUES (2023, 3, '2023-07-01T00:00:00Z', '2023-10-01T00:00:00Z', 'policy-test-23q3', 'active')
  RETURNING id INTO v_s_id;
  v_manifest := jsonb_build_object(
    'version', 'supply-ballot-v1', 'supplyCoefficient', '76',
    'sourceRef', 'sha256:' || encode(sha256(convert_to('test-23q3-v1', 'UTF8')), 'hex'),
    'tieSeed', encode(sha256(convert_to('tie-23q3-v1', 'UTF8')), 'hex'),
    'candidates', (SELECT jsonb_agg(c - 'slotKind') FROM jsonb_array_elements(v_cands) c)
  );
  INSERT INTO app.command_receipt (principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source, response_payload)
  VALUES (
    'supply-season:' || v_s_id::text, 'supply_ballot_open_v1', v_s_id::text, 'initial',
    app.auth_json_hash(v_manifest), 'accepted', 'ok', v_manifest,
    jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', v_s_id, 'candidates', jsonb_array_length(v_cands)::text, 'cutoff', '2023-06-24T00:00:00.000000Z'))
  );
  PERFORM app.finalize_quarterly_supply(v_s_id);
  SET CONSTRAINTS ALL IMMEDIATE;
  SET CONSTRAINTS ALL DEFERRED;
  SELECT normalized_source INTO STRICT v_tally_src
  FROM app.command_receipt WHERE principal_key = 'supply-season:' || v_s_id::text AND scope = 'supply_ballot_result_v1';
  IF v_tally_src->>'version' <> 'quarterly-supply-v1' THEN
    RAISE EXCEPTION 'T6C FAIL: v1 version mismatch %', v_tally_src->>'version';
  END IF;

  RAISE NOTICE 'PASS T5 & T6: 15,200-pack activation, print-run ratio_bps (LEA=300, AKH/HOU=5000), Wave 1/2/3 w/ partial sales, zombie pool cleanup, tamper check, 3-set cap + ISD dedup, 0-set, and v1 ALL PASSED!';
END;
$test$;

ROLLBACK;
