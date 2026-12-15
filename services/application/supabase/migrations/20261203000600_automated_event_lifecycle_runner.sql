-- Automated Collection Play Event Lifecycle Runner:
-- 1. Opens scheduled occurrences into playable swiss_tournament / limited_event rows
--    within the registration lead window (default 120 minutes before starts_at).
-- 2. At starts_at, launches events that meet min_players (consuming escrowed entry holds,
--    debiting ledger balances, and generating Swiss Round 1 pairings / starting Limited pods),
--    or auto-cancels under-enrolled events and releases all entry holds.
-- 3. Advances Swiss rounds once all pairings are reported, distributes exact net prize pools
--    (active_players * (entry_coins - burn_coins)), awards permanent account trophies, and
--    syncs terminal states back to collection_scheduled_occurrence.
-- 4. Hooks directly into app.enqueue_background_reconcile_wake() (pg_cron every 30s,
--    zero external Fly wake cost).
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Internal helper: generate Swiss pairings for a given round
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.generate_swiss_round_pairings(
  p_tournament uuid,
  p_round smallint
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ordered_regs uuid[];
  remaining uuid[];
  seat_a uuid;
  seat_b uuid;
  candidate uuid;
  candidate_idx integer;
  chosen_idx integer;
  tbl integer := 0;
  pair_count integer := 0;
  bye_reg uuid;
BEGIN
  IF p_tournament IS NULL OR p_round IS NULL OR p_round < 1 THEN
    RETURN 0;
  END IF;

  -- Idempotency: do not duplicate pairings if this round already has rows.
  IF EXISTS (
    SELECT 1 FROM app.swiss_pairing
    WHERE tournament_id = p_tournament AND round_number = p_round
  ) THEN
    RETURN 0;
  END IF;

  SELECT array_agg(r.id ORDER BY r.match_points DESC, r.game_wins DESC, r.game_losses ASC, r.id ASC)
  INTO ordered_regs
  FROM app.swiss_registration r
  WHERE r.tournament_id = p_tournament
    AND NOT r.dropped;

  IF ordered_regs IS NULL OR cardinality(ordered_regs) = 0 THEN
    RETURN 0;
  END IF;

  remaining := ordered_regs;

  -- Odd player count: assign a bye to the lowest-ranked player who has not yet had a bye
  -- (falling back to the lowest-ranked player overall).
  IF mod(cardinality(remaining), 2) = 1 THEN
    bye_reg := NULL;
    FOR i IN REVERSE cardinality(remaining)..1 LOOP
      IF NOT EXISTS (
        SELECT 1 FROM app.swiss_pairing sp
        WHERE sp.tournament_id = p_tournament
          AND sp.is_bye
          AND sp.seat_a_registration_id = remaining[i]
      ) THEN
        bye_reg := remaining[i];
        remaining := remaining[1:i-1] || remaining[i+1:cardinality(remaining)];
        EXIT;
      END IF;
    END LOOP;

    IF bye_reg IS NULL THEN
      bye_reg := remaining[cardinality(remaining)];
      remaining := remaining[1:cardinality(remaining)-1];
    END IF;
  END IF;

  -- Greedy standings-ordered pairing avoiding rematches where possible.
  WHILE cardinality(remaining) >= 2 LOOP
    seat_a := remaining[1];
    chosen_idx := 2;

    FOR candidate_idx IN 2..cardinality(remaining) LOOP
      candidate := remaining[candidate_idx];
      IF NOT EXISTS (
        SELECT 1 FROM app.swiss_pairing sp
        WHERE sp.tournament_id = p_tournament
          AND NOT sp.is_bye
          AND (
            (sp.seat_a_registration_id = seat_a AND sp.seat_b_registration_id = candidate)
            OR (sp.seat_a_registration_id = candidate AND sp.seat_b_registration_id = seat_a)
          )
      ) THEN
        chosen_idx := candidate_idx;
        EXIT;
      END IF;
    END LOOP;

    seat_b := remaining[chosen_idx];
    remaining := remaining[2:chosen_idx-1] || remaining[chosen_idx+1:cardinality(remaining)];

    tbl := tbl + 1;
    INSERT INTO app.swiss_pairing (
      tournament_id, round_number, table_number,
      seat_a_registration_id, seat_b_registration_id,
      is_bye, state
    ) VALUES (
      p_tournament, p_round, tbl,
      seat_a, seat_b,
      false, 'paired'
    );
    pair_count := pair_count + 1;
  END LOOP;

  IF bye_reg IS NOT NULL THEN
    tbl := tbl + 1;
    INSERT INTO app.swiss_pairing (
      tournament_id, round_number, table_number,
      seat_a_registration_id, seat_b_registration_id,
      winner_registration_id, is_bye, a_game_wins, b_game_wins, state
    ) VALUES (
      p_tournament, p_round, tbl,
      bye_reg, NULL,
      bye_reg, true, 2, 0, 'reported'
    );
    UPDATE app.swiss_registration
    SET match_points = match_points + 3,
        matches_played = matches_played + 1,
        game_wins = game_wins + 2
    WHERE id = bye_reg;
    pair_count := pair_count + 1;
  END IF;

  RETURN pair_count;
END $$;

-- ---------------------------------------------------------------------------
-- 2. Advance Swiss round or finalize standings, payouts, and trophies
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.advance_or_finalize_swiss_tournament(p_tournament uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  t app.swiss_tournament;
  occ app.collection_scheduled_occurrence;
  fmt_key text;
  pending_pairings integer;
  active_count integer;
  prize_pool numeric(78,0);
  payout_op uuid;
  coin_def uuid;
  ranked record;
  rank_idx integer := 0;
  award_coins numeric(78,0);
  allocated_coins numeric(78,0) := 0;
  first_reg_id uuid;
  first_account_id uuid;
  first_owner_id uuid;
  first_coin_inv uuid;
  player_owner_id uuid;
  player_coin_inv uuid;
  remainder_coins numeric(78,0);
  trophy_label text;
  record_text text;
  losses_count integer;
  next_round smallint;
  pairings_created integer;
BEGIN
  SELECT * INTO t FROM app.swiss_tournament WHERE id = p_tournament FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'missing');
  END IF;
  IF t.state <> 'running' THEN
    RETURN jsonb_build_object('status', 'skipped', 'state', t.state);
  END IF;

  -- Wait until every pairing in the current round is reported.
  SELECT count(*) INTO pending_pairings
  FROM app.swiss_pairing
  WHERE tournament_id = p_tournament
    AND round_number = t.current_round
    AND state <> 'reported';

  IF pending_pairings > 0 THEN
    RETURN jsonb_build_object('status', 'waiting', 'round', t.current_round, 'pendingPairings', pending_pairings);
  END IF;

  -- More rounds remain -> advance round and generate pairings.
  IF t.current_round < t.total_rounds THEN
    next_round := t.current_round + 1;
    UPDATE app.swiss_tournament
    SET current_round = next_round
    WHERE id = p_tournament;

    pairings_created := app.generate_swiss_round_pairings(p_tournament, next_round);
    RETURN jsonb_build_object(
      'status', 'advanced',
      'round', next_round,
      'pairingsCreated', pairings_created
    );
  END IF;

  -- Final round complete -> assign final ranks, distribute exact net prize pool, award trophies.
  SELECT * INTO occ FROM app.collection_scheduled_occurrence WHERE swiss_tournament_id = p_tournament LIMIT 1;
  SELECT key INTO fmt_key FROM app.format WHERE id = t.format_id;
  SELECT count(*) INTO active_count FROM app.swiss_registration WHERE tournament_id = p_tournament AND NOT dropped;

  prize_pool := greatest(0, active_count::numeric * (t.entry_coins - t.burn_coins));
  trophy_label := left(
    coalesce(NULLIF(btrim(occ.trophy_title), ''), t.title || ' Champion'),
    128
  );

  IF prize_pool > 0 THEN
    SELECT id INTO STRICT coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_payout', p_tournament::text, 'swiss_payout', NULL, clock_timestamp(), 'pending')
    RETURNING id INTO payout_op;
  END IF;

  FOR ranked IN
    SELECT r.id, r.account_id, r.match_points, r.matches_played, r.game_wins, r.game_losses
    FROM app.swiss_registration r
    WHERE r.tournament_id = p_tournament
      AND NOT r.dropped
    ORDER BY r.match_points DESC, r.game_wins DESC, r.game_losses ASC, r.id ASC
  LOOP
    rank_idx := rank_idx + 1;
    award_coins := 0;

    IF prize_pool > 0 THEN
      IF active_count >= 4 THEN
        IF rank_idx = 1 THEN
          award_coins := floor(prize_pool * 50 / 100);
        ELSIF rank_idx = 2 THEN
          award_coins := floor(prize_pool * 30 / 100);
        ELSIF rank_idx IN (3, 4) THEN
          award_coins := floor(prize_pool * 10 / 100);
        END IF;
      ELSIF active_count >= 2 THEN
        IF rank_idx = 1 THEN
          award_coins := floor(prize_pool * 65 / 100);
        ELSIF rank_idx = 2 THEN
          award_coins := prize_pool - floor(prize_pool * 65 / 100);
        END IF;
      ELSE
        IF rank_idx = 1 THEN
          award_coins := prize_pool;
        END IF;
      END IF;
    END IF;

    IF rank_idx = 1 THEN
      first_reg_id := ranked.id;
      first_account_id := ranked.account_id;
    END IF;

    IF award_coins > 0 THEN
      SELECT id INTO STRICT player_owner_id FROM app.asset_owner WHERE account_id = ranked.account_id AND state = 'active';
      player_coin_inv := app.ensure_inventory(player_owner_id, coin_def);
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (payout_op, player_coin_inv, 'credit', award_coins, 'event_payout', p_tournament::text);
      allocated_coins := allocated_coins + award_coins;
    END IF;

    UPDATE app.swiss_registration
    SET final_rank = rank_idx,
        payout_coins = award_coins,
        payout_operation_id = CASE WHEN award_coins > 0 THEN payout_op ELSE NULL END
    WHERE id = ranked.id;

    -- Award trophy to 1st place (and any undefeated finishers who completed all rounds).
    losses_count := greatest(0, ranked.matches_played - (ranked.match_points / 3));
    IF rank_idx = 1 OR (ranked.matches_played >= t.total_rounds AND losses_count = 0 AND ranked.match_points >= t.total_rounds * 3) THEN
      record_text := format('%s-%s', ranked.match_points / 3, losses_count);
      INSERT INTO app.event_trophy (account_id, event_kind, source_event_id, format_key, title, record_label)
      VALUES (ranked.account_id, 'weekly_swiss', p_tournament, coalesce(fmt_key, 'swiss'), trophy_label, record_text)
      ON CONFLICT (account_id, event_kind, source_event_id) DO NOTHING;
    END IF;
  END LOOP;

  -- Give any integer-division rounding dust to 1st place so total payout == exact prize_pool.
  remainder_coins := prize_pool - allocated_coins;
  IF payout_op IS NOT NULL AND remainder_coins > 0 AND first_reg_id IS NOT NULL THEN
    SELECT id INTO STRICT first_owner_id FROM app.asset_owner WHERE account_id = first_account_id AND state = 'active';
    first_coin_inv := app.ensure_inventory(first_owner_id, coin_def);
    INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (payout_op, first_coin_inv, 'credit', remainder_coins, 'event_payout', p_tournament::text);
    UPDATE app.swiss_registration
    SET payout_coins = payout_coins + remainder_coins,
        payout_operation_id = payout_op
    WHERE id = first_reg_id;
  END IF;

  IF payout_op IS NOT NULL THEN
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = payout_op;
  END IF;

  UPDATE app.swiss_tournament
  SET state = 'completed',
      completed_at = clock_timestamp()
  WHERE id = p_tournament;

  UPDATE app.collection_scheduled_occurrence
  SET state = 'completed'
  WHERE swiss_tournament_id = p_tournament
    AND state <> 'completed';

  RETURN jsonb_build_object(
    'status', 'completed',
    'players', active_count,
    'prizePool', prize_pool::bigint
  );
END $$;

-- ---------------------------------------------------------------------------
-- 3. Unified Automated Collection Play Event Lifecycle Sweeper
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_collection_event_lifecycle(
  p_open_lead_minutes integer DEFAULT 120
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  lead_mins integer := least(greatest(coalesce(p_open_lead_minutes, 120), 5), 1440);
  now_ts timestamptz := clock_timestamp();
  occ app.collection_scheduled_occurrence;
  fmt_id uuid;
  new_swiss_id uuid;
  new_limited_id uuid;
  recipe_id uuid;
  lim_variant text;
  lim_econ text;
  lim_2hg boolean;
  lim_pack_count smallint;
  active_count integer;
  computed_rounds smallint;
  entry_op uuid;
  hold_rec record;
  line_rec record;
  adv_res jsonb;
  lim_state text;
  opened_count integer := 0;
  started_count integer := 0;
  canceled_count integer := 0;
  advanced_count integer := 0;
  completed_count integer := 0;
BEGIN
  -- -------------------------------------------------------------------------
  -- Stage 1: Open scheduled occurrences within lead window (scheduled -> open)
  -- -------------------------------------------------------------------------
  FOR occ IN
    SELECT * FROM app.collection_scheduled_occurrence
    WHERE state = 'scheduled'
      AND limited_event_id IS NULL
      AND swiss_tournament_id IS NULL
      AND starts_at <= now_ts + make_interval(mins => lead_mins)
    ORDER BY starts_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    IF occ.event_kind IN (
      'weekly_swiss',
      'weekend_major_swiss',
      'commander_bracket_showcase',
      'phantom_preview_constructed'
    ) THEN
      SELECT id INTO fmt_id FROM app.format WHERE key = occ.format_key;
      IF fmt_id IS NULL THEN
        CONTINUE;
      END IF;

      INSERT INTO app.swiss_tournament (
        title, format_id, play_mode, bracket_kind,
        entry_coins, burn_coins, total_rounds, max_players,
        commander_bracket, starts_at, state
      ) VALUES (
        left(occ.title, 128),
        fmt_id,
        'collection',
        CASE WHEN occ.max_players <= 8 THEN 'eight_player_pod' ELSE 'open_swiss' END,
        occ.entry_coins,
        occ.burn_coins,
        CASE
          WHEN occ.max_players <= 8 THEN 3
          WHEN occ.max_players <= 32 THEN 4
          ELSE 5
        END,
        least(greatest(occ.max_players, 4), 256),
        occ.commander_bracket,
        occ.starts_at,
        'registering'
      ) RETURNING id INTO new_swiss_id;

      UPDATE app.collection_scheduled_occurrence
      SET swiss_tournament_id = new_swiss_id,
          state = 'open'
      WHERE id = occ.id;
      opened_count := opened_count + 1;

    ELSIF occ.event_kind IN (
      'spotlight_flashback_draft',
      'friday_night_draft',
      'sealed_challenge',
      'quarterly_prerelease_sealed',
      'quarterly_prerelease_draft',
      'quarterly_prerelease_two_headed_giant'
    ) THEN
      lim_2hg := (occ.event_kind = 'quarterly_prerelease_two_headed_giant');
      IF occ.event_kind IN ('spotlight_flashback_draft', 'friday_night_draft', 'quarterly_prerelease_draft') THEN
        lim_variant := 'booster_draft';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_draft' ELSE 'collection_phantom_draft' END;
      ELSIF occ.event_kind IN ('quarterly_prerelease_sealed', 'quarterly_prerelease_two_headed_giant') THEN
        lim_variant := 'prerelease_sealed';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      ELSE
        lim_variant := 'sealed_deck';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      END IF;

      lim_pack_count := least(greatest(occ.required_product_qty, 0), 12)::smallint;
      recipe_id := NULL;
      IF lim_pack_count > 0 THEN
        -- Resolve a matching booster_recipe linked to a pack asset_definition.
        SELECT ad.recipe_id INTO recipe_id
        FROM app.asset_definition ad
        JOIN app.booster_recipe br ON br.id = ad.recipe_id
        LEFT JOIN app.booster_product bp ON bp.id = br.product_id
        LEFT JOIN app.card_set cs ON cs.id = bp.set_id
        WHERE ad.kind = 'pack'
          AND ad.recipe_id IS NOT NULL
          AND (occ.set_code IS NULL OR lower(coalesce(cs.code, '')) = lower(occ.set_code))
        ORDER BY br.id DESC
        LIMIT 1;

        IF recipe_id IS NULL THEN
          -- Fallback to any available pack recipe if set-specific recipe isn't synced yet.
          SELECT ad.recipe_id INTO recipe_id
          FROM app.asset_definition ad
          WHERE ad.kind = 'pack' AND ad.recipe_id IS NOT NULL
          ORDER BY ad.recipe_id DESC
          LIMIT 1;
        END IF;

        IF recipe_id IS NULL THEN
          -- Fail closed: do not open a keeper event until a pack recipe exists.
          CONTINUE;
        END IF;
      END IF;

      INSERT INTO app.limited_event (
        title, format_variant, match_structure, economy_mode, play_mode,
        set_code, pack_recipe_id, max_seats, allow_ai_bots, is_two_headed_giant,
        entry_coins, entry_pack_count, required_product_kind, burn_coins, state
      ) VALUES (
        left(occ.title, 128),
        lim_variant,
        'pod_swiss',
        lim_econ,
        'collection',
        CASE WHEN occ.set_code IS NOT NULL AND lower(occ.set_code) ~ '^[a-z0-9]{2,8}$' THEN lower(occ.set_code) ELSE NULL END,
        recipe_id,
        least(greatest(occ.max_players, CASE WHEN lim_2hg THEN 4 ELSE 2 END), 128)::smallint,
        false,
        lim_2hg,
        occ.entry_coins,
        lim_pack_count,
        occ.required_product_kind,
        occ.burn_coins,
        'registering'
      ) RETURNING id INTO new_limited_id;

      UPDATE app.collection_scheduled_occurrence
      SET limited_event_id = new_limited_id,
          state = 'open'
      WHERE id = occ.id;
      opened_count := opened_count + 1;
    END IF;
  END LOOP;

  -- -------------------------------------------------------------------------
  -- Stage 2: Launch or cancel open occurrences at starts_at
  -- -------------------------------------------------------------------------
  FOR occ IN
    SELECT * FROM app.collection_scheduled_occurrence
    WHERE state = 'open'
      AND starts_at <= now_ts
    ORDER BY starts_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    IF occ.swiss_tournament_id IS NOT NULL THEN
      PERFORM id FROM app.swiss_tournament WHERE id = occ.swiss_tournament_id FOR UPDATE;
      SELECT count(*) INTO active_count
      FROM app.swiss_registration
      WHERE tournament_id = occ.swiss_tournament_id AND NOT dropped;

      IF active_count < occ.min_players THEN
        -- Under-enrolled: release all held entries and cancel cleanly.
        FOR hold_rec IN
          SELECT r.id AS reg_id, r.entry_hold_id
          FROM app.swiss_registration r
          WHERE r.tournament_id = occ.swiss_tournament_id AND NOT r.dropped
          ORDER BY r.id
        LOOP
          IF hold_rec.entry_hold_id IS NOT NULL THEN
            UPDATE app.asset_hold SET state = 'released'
            WHERE id = hold_rec.entry_hold_id AND state = 'held';
          END IF;
        END LOOP;

        UPDATE app.swiss_tournament
        SET state = 'canceled', completed_at = now_ts
        WHERE id = occ.swiss_tournament_id;

        UPDATE app.collection_scheduled_occurrence
        SET state = 'canceled'
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
        -- Meet min_players: consume all entry holds and debit held assets atomically.
        IF EXISTS (
          SELECT 1
          FROM app.swiss_registration r
          JOIN app.asset_hold h ON h.id = r.entry_hold_id
          WHERE r.tournament_id = occ.swiss_tournament_id AND NOT r.dropped AND h.state = 'held'
        ) THEN
          INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
          VALUES ('event_entry', occ.swiss_tournament_id::text, 'swiss_start', NULL, now_ts, 'pending')
          RETURNING id INTO entry_op;

          FOR hold_rec IN
            SELECT r.entry_hold_id
            FROM app.swiss_registration r
            JOIN app.asset_hold h ON h.id = r.entry_hold_id
            WHERE r.tournament_id = occ.swiss_tournament_id AND NOT r.dropped AND h.state = 'held'
            ORDER BY r.entry_hold_id
          LOOP
            UPDATE app.asset_hold SET state = 'consumed' WHERE id = hold_rec.entry_hold_id AND state = 'held';
            FOR line_rec IN
              SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = hold_rec.entry_hold_id ORDER BY inventory_asset_id
            LOOP
              INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
              VALUES (entry_op, line_rec.inventory_asset_id, 'debit', line_rec.quantity, 'event_entry', occ.swiss_tournament_id::text);
            END LOOP;
          END LOOP;

          UPDATE app.ledger_operation SET state = 'committed' WHERE id = entry_op;
        END IF;

        computed_rounds := least(greatest(ceil(log(2.0, active_count::numeric))::smallint, 1), 9);
        UPDATE app.swiss_tournament
        SET state = 'running',
            current_round = 1,
            total_rounds = computed_rounds
        WHERE id = occ.swiss_tournament_id;

        PERFORM app.generate_swiss_round_pairings(occ.swiss_tournament_id, 1::smallint);

        UPDATE app.collection_scheduled_occurrence
        SET state = 'running'
        WHERE id = occ.id;
        started_count := started_count + 1;
      END IF;

    ELSIF occ.limited_event_id IS NOT NULL THEN
      SELECT format_variant, is_two_headed_giant
      INTO lim_variant, lim_2hg
      FROM app.limited_event
      WHERE id = occ.limited_event_id
      FOR UPDATE;

      SELECT count(*) INTO active_count
      FROM app.limited_enrollment
      WHERE event_id = occ.limited_event_id AND NOT dropped;

      IF active_count < occ.min_players OR (lim_2hg AND mod(active_count, 2) = 1) THEN
        FOR hold_rec IN
          SELECT e.entry_hold_id
          FROM app.limited_enrollment e
          WHERE e.event_id = occ.limited_event_id AND NOT e.dropped
          ORDER BY e.id
        LOOP
          IF hold_rec.entry_hold_id IS NOT NULL THEN
            UPDATE app.asset_hold SET state = 'released'
            WHERE id = hold_rec.entry_hold_id AND state = 'held';
          END IF;
        END LOOP;

        UPDATE app.limited_event
        SET state = 'canceled', completed_at = now_ts
        WHERE id = occ.limited_event_id;

        UPDATE app.collection_scheduled_occurrence
        SET state = 'canceled'
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
        IF EXISTS (
          SELECT 1
          FROM app.limited_enrollment e
          JOIN app.asset_hold h ON h.id = e.entry_hold_id
          WHERE e.event_id = occ.limited_event_id AND NOT e.dropped AND h.state = 'held'
        ) THEN
          INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
          VALUES ('event_entry', occ.limited_event_id::text, 'limited_start', NULL, now_ts, 'pending')
          RETURNING id INTO entry_op;

          FOR hold_rec IN
            SELECT e.entry_hold_id
            FROM app.limited_enrollment e
            JOIN app.asset_hold h ON h.id = e.entry_hold_id
            WHERE e.event_id = occ.limited_event_id AND NOT e.dropped AND h.state = 'held'
            ORDER BY e.entry_hold_id
          LOOP
            UPDATE app.asset_hold SET state = 'consumed' WHERE id = hold_rec.entry_hold_id AND state = 'held';
            FOR line_rec IN
              SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = hold_rec.entry_hold_id ORDER BY inventory_asset_id
            LOOP
              INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
              VALUES (entry_op, line_rec.inventory_asset_id, 'debit', line_rec.quantity, 'event_entry', occ.limited_event_id::text);
            END LOOP;
          END LOOP;

          UPDATE app.ledger_operation SET state = 'committed' WHERE id = entry_op;
        END IF;

        UPDATE app.limited_event
        SET state = CASE WHEN lim_variant IN ('booster_draft', 'cube_draft') THEN 'drafting' ELSE 'deckbuilding' END
        WHERE id = occ.limited_event_id;

        UPDATE app.collection_scheduled_occurrence
        SET state = 'running'
        WHERE id = occ.id;
        started_count := started_count + 1;
      END IF;
    END IF;
  END LOOP;

  -- -------------------------------------------------------------------------
  -- Stage 3: Advance running Swiss rounds & sync completed/canceled events
  -- -------------------------------------------------------------------------
  FOR occ IN
    SELECT * FROM app.collection_scheduled_occurrence
    WHERE state = 'running'
    ORDER BY starts_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    IF occ.swiss_tournament_id IS NOT NULL THEN
      adv_res := app.advance_or_finalize_swiss_tournament(occ.swiss_tournament_id);
      IF adv_res->>'status' = 'advanced' THEN
        advanced_count := advanced_count + 1;
      ELSIF adv_res->>'status' = 'completed' THEN
        completed_count := completed_count + 1;
      END IF;
    ELSIF occ.limited_event_id IS NOT NULL THEN
      SELECT state INTO lim_state FROM app.limited_event WHERE id = occ.limited_event_id;
      IF lim_state IN ('completed', 'canceled') THEN
        UPDATE app.collection_scheduled_occurrence
        SET state = lim_state
        WHERE id = occ.id;
        IF lim_state = 'completed' THEN
          completed_count := completed_count + 1;
        ELSE
          canceled_count := canceled_count + 1;
        END IF;
      END IF;
    END IF;
  END LOOP;

  RETURN jsonb_build_object(
    'opened', opened_count,
    'started', started_count,
    'canceled', canceled_count,
    'advanced', advanced_count,
    'completed', completed_count
  );
END $$;

REVOKE ALL ON FUNCTION
  app.generate_swiss_round_pairings(uuid, smallint),
  app.advance_or_finalize_swiss_tournament(uuid),
  app.sweep_collection_event_lifecycle(integer)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Wire into the existing 30-second zero-cost Postgres reconciler cron
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  -- Run pure-Postgres maintenance directly inside Postgres (zero external wake).
  PERFORM app.sweep_prediction_maintenance(50);
  PERFORM app.sweep_collection_event_lifecycle(120);

  IF jsonb_array_length(app.read_stripe_work('purchase', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('event', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('evidence', NULL, 1, 'spellwake-payment-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'stripe');
  END IF;

  IF jsonb_array_length(app.read_patreon_work('evidence', NULL, 1, 'spellwake-patreon-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'patreon');
  END IF;

  IF jsonb_array_length(COALESCE(app.read_deletion_account_page(NULL, 1)->'items', '[]'::jsonb)) > 0 THEN
    due_domains := array_append(due_domains, 'deletion');
  END IF;

  -- When zero external work is queued, do NOT wake the scale-to-zero Fly app.
  IF cardinality(due_domains) = 0 THEN
    RETURN NULL;
  END IF;

  SELECT decrypted_secret INTO secret_value
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_reconcile_secret'
  LIMIT 1;

  IF secret_value IS NULL OR length(secret_value) < 32 THEN
    RETURN NULL;
  END IF;

  RETURN net.http_post(
    url := 'https://spellwake-api.fly.dev/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(due_domains)),
    timeout_milliseconds := 25000
  );
END $$;

REVOKE ALL ON FUNCTION app.enqueue_background_reconcile_wake()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
