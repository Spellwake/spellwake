-- Standardize Event Payout Splits & Expose System House Bonus on Unified Tables
--
-- 1. Grants SELECT on `app.event.system_house_bonus_coins` and
--    `app.event.system_house_bonus_max_players` to `authenticated` so
--    `GET /v1/events/{event}` can include house bonus data under RLS.
-- 2. Adds `app.swiss_payout_weights_bps(integer)` matching `swiss.rs` and
--    TypeScript (`tables-types.ts`):
--      - 1 player:        100%
--      - 2..=3 (Top 2):   65% / 35%
--      - 4..=15 (Top 4):  50% / 25% / 12.5% / 12.5%
--      - 16..=32 (Top 8): 35% / 20% / 11% x2 / 5.75% x4
--      - 33..=64 (Top 16): 25% / 15% / 9% x2 / 5.5% x4 / 2.5% x8
--      - 65+ (Top 32):    18% / 12% / 7% x2 / 4.5% x4 / 2.25% x8 / 1.25% x16
-- 3. Updates `app.advance_or_finalize_swiss_tournament` to use
--    `app.swiss_payout_weights_bps(active_count)`.
-- 4. Updates `app.read_tables_directory` to return `system_house_bonus_coins`,
--    `system_house_bonus_max_players`, `system_burn_coins`, and `prize_slot_count`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Grant authenticated SELECT on system house bonus columns of app.event
-- ---------------------------------------------------------------------------
GRANT SELECT (system_house_bonus_coins, system_house_bonus_max_players)
  ON app.event TO authenticated;

-- ---------------------------------------------------------------------------
-- 2. Canonical Swiss payout weights in basis points (out of 10,000)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.swiss_payout_weights_bps(p_player_count integer)
RETURNS integer[]
LANGUAGE sql
IMMUTABLE
SET search_path = '' AS $$
  SELECT CASE
    WHEN coalesce(p_player_count, 0) <= 1 THEN
      ARRAY[10000]
    WHEN p_player_count < 4 THEN
      ARRAY[6500, 3500]
    WHEN p_player_count < 16 THEN
      ARRAY[5000, 2500, 1250, 1250]
    WHEN p_player_count <= 32 THEN
      ARRAY[3500, 2000, 1100, 1100, 575, 575, 575, 575]
    WHEN p_player_count <= 64 THEN
      ARRAY[
        2500, 1500, 900, 900,
        550, 550, 550, 550,
        250, 250, 250, 250, 250, 250, 250, 250
      ]
    ELSE
      ARRAY[
        1800, 1200, 700, 700,
        450, 450, 450, 450,
        225, 225, 225, 225, 225, 225, 225, 225,
        125, 125, 125, 125, 125, 125, 125, 125,
        125, 125, 125, 125, 125, 125, 125, 125
      ]
  END;
$$;

REVOKE ALL ON FUNCTION app.swiss_payout_weights_bps(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 3. Sync advance_or_finalize_swiss_tournament to canonical Swiss brackets
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.advance_or_finalize_swiss_tournament(p_tournament uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  t app.swiss_tournament;
  occ app.collection_scheduled_occurrence;
  fmt_key text;
  pending_pairings integer;
  active_count integer;
  bonus_eligible_players integer := 0;
  base_pool numeric(78,0);
  house_bonus_pool numeric(78,0) := 0;
  prize_pool numeric(78,0);
  weights_bps integer[];
  rank_weight integer;
  payout_op uuid;
  coin_def uuid;
  ranked record;
  rank_idx integer := 0;
  base_award numeric(78,0);
  bonus_award numeric(78,0);
  award_coins numeric(78,0);
  allocated_base numeric(78,0) := 0;
  allocated_bonus numeric(78,0) := 0;
  first_reg_id uuid;
  first_account_id uuid;
  first_owner_id uuid;
  first_coin_inv uuid;
  player_owner_id uuid;
  player_coin_inv uuid;
  remainder_base numeric(78,0);
  remainder_bonus numeric(78,0);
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

  -- Final round complete -> assign final ranks, distribute entry pool + bounded House Bonus.
  SELECT * INTO occ FROM app.collection_scheduled_occurrence WHERE swiss_tournament_id = p_tournament LIMIT 1;
  SELECT key INTO fmt_key FROM app.format WHERE id = t.format_id;
  SELECT count(*) INTO active_count FROM app.swiss_registration WHERE tournament_id = p_tournament AND NOT dropped;

  base_pool := greatest(0, active_count::numeric * greatest(0, t.entry_coins - t.burn_coins));
  IF occ.id IS NOT NULL
     AND coalesce(t.house_bonus_coins, 0) > 0
     AND active_count >= coalesce(occ.min_players, 4) THEN
    bonus_eligible_players := least(active_count, coalesce(t.house_bonus_max_players, 64));
    house_bonus_pool := bonus_eligible_players::numeric * t.house_bonus_coins;
  END IF;
  prize_pool := base_pool + house_bonus_pool;
  weights_bps := app.swiss_payout_weights_bps(active_count);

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
    base_award := 0;
    bonus_award := 0;

    IF prize_pool > 0 AND rank_idx <= coalesce(cardinality(weights_bps), 0) THEN
      rank_weight := weights_bps[rank_idx];
      IF rank_weight > 0 THEN
        base_award := floor(base_pool * rank_weight / 10000);
        bonus_award := floor(house_bonus_pool * rank_weight / 10000);
      END IF;
    END IF;

    award_coins := base_award + bonus_award;

    IF rank_idx = 1 THEN
      first_reg_id := ranked.id;
      first_account_id := ranked.account_id;
    END IF;

    IF award_coins > 0 THEN
      SELECT id INTO STRICT player_owner_id FROM app.asset_owner WHERE account_id = ranked.account_id AND state = 'active';
      player_coin_inv := app.ensure_inventory(player_owner_id, coin_def);
      IF base_award > 0 THEN
        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (payout_op, player_coin_inv, 'credit', base_award, 'event_payout', p_tournament::text);
        allocated_base := allocated_base + base_award;
      END IF;
      IF bonus_award > 0 THEN
        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (payout_op, player_coin_inv, 'credit', bonus_award, 'event_house_bonus_payout', p_tournament::text);
        allocated_bonus := allocated_bonus + bonus_award;
      END IF;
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
  remainder_base := base_pool - allocated_base;
  remainder_bonus := house_bonus_pool - allocated_bonus;
  IF payout_op IS NOT NULL AND (remainder_base > 0 OR remainder_bonus > 0) AND first_reg_id IS NOT NULL THEN
    SELECT id INTO STRICT first_owner_id FROM app.asset_owner WHERE account_id = first_account_id AND state = 'active';
    first_coin_inv := app.ensure_inventory(first_owner_id, coin_def);
    IF remainder_base > 0 THEN
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (payout_op, first_coin_inv, 'credit', remainder_base, 'event_payout', p_tournament::text);
    END IF;
    IF remainder_bonus > 0 THEN
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (payout_op, first_coin_inv, 'credit', remainder_bonus, 'event_house_bonus_payout', p_tournament::text);
    END IF;
    UPDATE app.swiss_registration
    SET payout_coins = payout_coins + remainder_base + remainder_bonus,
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
    'basePool', base_pool::bigint,
    'houseBonusPool', house_bonus_pool::bigint,
    'prizePool', prize_pool::bigint
  );
END $$;

REVOKE ALL ON FUNCTION app.advance_or_finalize_swiss_tournament(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Expose system house bonus, burn, and prize slot count in read_tables_directory
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_tables_directory(
  p_play_mode text DEFAULT NULL,
  p_state text DEFAULT NULL,
  p_limit integer DEFAULT 50
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_limit integer := greatest(1, least(coalesce(p_limit, 50), 100));
  v_rows jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_play_mode IS NOT NULL AND p_play_mode NOT IN ('open', 'collection') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('playMode', 'invalid'));
  END IF;

  IF p_state IS NOT NULL AND p_state NOT IN ('scheduled', 'lobby', 'drafting', 'deckbuilding', 'running', 'completed') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('state', 'invalid'));
  END IF;

  SELECT coalesce(jsonb_agg(row_json ORDER BY sort_member DESC, sort_created DESC), '[]'::jsonb)
  INTO v_rows
  FROM (
    SELECT
      (e.host_account_id = actor OR EXISTS (
        SELECT 1 FROM app.event_participant ep_me
        WHERE ep_me.event_id = e.id AND ep_me.account_id = actor AND NOT ep_me.dropped
      )) AS sort_member,
      e.created_at AS sort_created,
      jsonb_build_object(
        'id', e.id,
        'origin', e.origin,
        'host_account_id', e.host_account_id,
        'host_is_spectator', e.host_is_spectator,
        'host_username', host_acc.username,
        'play_mode', e.play_mode,
        'visibility', e.visibility,
        'title', e.title,
        'flight_label', e.flight_label,
        'card_source', e.card_source,
        'tournament_structure', e.tournament_structure,
        'table_profile_revision_id', e.table_profile_revision_id,
        'table_profile_key', tpr.key,
        'format_id', e.format_id,
        'commander_bracket', e.commander_bracket,
        'cube_revision_id', e.cube_revision_id,
        'limited_ownership', e.limited_ownership,
        'pack_funding_mode', e.pack_funding_mode,
        'required_sealed_product_id', e.required_sealed_product_id,
        'required_product_qty', e.required_product_qty,
        'set_name', cs.name,
        'pack_mix_label', e.pack_mix_label,
        'conspiracy_enabled', e.conspiracy_enabled,
        'target_seats', e.target_seats,
        'min_seats', e.min_seats,
        'total_rounds', e.total_rounds,
        'current_round', e.current_round,
        'allow_ai_bots', e.allow_ai_bots,
        'allow_custom_cards', e.allow_custom_cards,
        'share_host_decks', e.share_host_decks,
        'planechase_enabled', e.planechase_enabled,
        'range_of_influence', e.range_of_influence,
        'is_two_headed_giant', e.is_two_headed_giant,
        'is_ranked', e.is_ranked,
        'entry_product_unit_coins', e.entry_product_unit_coins,
        'prize_fee_per_player_coins', e.prize_fee_per_player_coins,
        'host_extra_fee_coins', e.host_extra_fee_coins,
        'system_entry_coins', e.system_entry_coins,
        'system_burn_coins', e.system_burn_coins,
        'system_house_bonus_coins', e.system_house_bonus_coins,
        'system_house_bonus_max_players', e.system_house_bonus_max_players,
        'spectator_delay_seconds', e.spectator_delay_seconds,
        'organizer_zero_delay', e.organizer_zero_delay,
        'state', e.state,
        'starts_at', e.starts_at,
        'lobby_expires_at', e.lobby_expires_at,
        'trophy_title', e.trophy_title,
        'created_at', e.created_at,
        'started_at', e.started_at,
        'completed_at', e.completed_at
      ) || jsonb_build_object(
        'prize_slot_count', (
          SELECT count(*)::integer
          FROM app.event_prize_slot ps_cnt
          WHERE ps_cnt.event_id = e.id
            AND ps_cnt.disposition = 'pending'
        ),
        'filled_seats', (
          SELECT count(*)::integer
          FROM app.event_participant ep_cnt
          WHERE ep_cnt.event_id = e.id AND NOT ep_cnt.dropped
        ),
        'is_host', (e.host_account_id = actor),
        'is_member', (
          e.host_account_id = actor AND e.host_is_spectator
          OR EXISTS (
            SELECT 1 FROM app.event_participant ep_me
            WHERE ep_me.event_id = e.id
              AND ep_me.account_id = actor
              AND ep_me.active_commitment
              AND NOT ep_me.dropped
          )
        ),
        'has_friend_in_lobby', (
          NOT app.is_blind_event_draft(e.id)
          AND (
            EXISTS (
              SELECT 1
              FROM app.event_participant ep_f
              JOIN app.friendship f
                ON f.account_low_id = least(actor, ep_f.account_id)
               AND f.account_high_id = greatest(actor, ep_f.account_id)
               AND f.state = 'accepted'
              WHERE ep_f.event_id = e.id
                AND NOT ep_f.dropped
                AND ep_f.account_id IS NOT NULL
                AND ep_f.account_id <> actor
            )
            OR (
              e.host_account_id IS NOT NULL
              AND e.host_account_id <> actor
              AND EXISTS (
                SELECT 1
                FROM app.friendship f
                WHERE f.account_low_id = least(actor, e.host_account_id)
                  AND f.account_high_id = greatest(actor, e.host_account_id)
                  AND f.state = 'accepted'
              )
            )
          )
        ),
        'participants_preview', (
          SELECT coalesce(jsonb_agg(
            jsonb_build_object(
              'id', ep.id,
              'seat_index', ep.seat_index,
              'controller_kind', ep.controller_kind,
              'ai_tier', ep.ai_tier,
              'team_ref', ep.team_ref,
              'account_id', CASE
                WHEN app.is_blind_event_draft(e.id) AND ep.account_id IS DISTINCT FROM actor THEN NULL
                ELSE ep.account_id
              END,
              'username', CASE
                WHEN ep.controller_kind = 'ai' THEN
                  CASE WHEN ep.ai_tier = 'advanced' THEN 'Advanced Bot' ELSE 'Bot' END
                WHEN app.is_blind_event_draft(e.id) AND ep.account_id IS DISTINCT FROM actor THEN 'Seated Player'
                ELSE coalesce(p_acc.username, 'Player')
              END,
              'is_self', (ep.account_id = actor)
            ) ORDER BY ep.seat_index ASC
          ), '[]'::jsonb)
          FROM app.event_participant ep
          LEFT JOIN app.account p_acc ON p_acc.id = ep.account_id
          WHERE ep.event_id = e.id AND NOT ep.dropped
        )
      ) AS row_json
    FROM app.event e
    LEFT JOIN app.account host_acc ON host_acc.id = e.host_account_id
    LEFT JOIN app.table_profile_revision tpr ON tpr.id = e.table_profile_revision_id
    LEFT JOIN app.sealed_product sp ON sp.id = e.required_sealed_product_id
    LEFT JOIN app.card_set cs ON cs.id = sp.set_id
    WHERE (p_play_mode IS NULL OR e.play_mode = p_play_mode)
      AND (
        (p_state IS NOT NULL AND e.state = p_state)
        OR (p_state IS NULL AND e.state IN ('scheduled', 'lobby', 'drafting', 'deckbuilding', 'running'))
      )
      AND NOT (
        e.state = 'lobby'
        AND e.lobby_expires_at IS NOT NULL
        AND e.lobby_expires_at <= clock_timestamp()
      )
      AND (
        e.visibility = 'open'
        OR e.host_account_id = actor
        OR app.is_event_participant(e.id)
        OR (
          e.visibility = 'friends_only'
          AND e.host_account_id IS NOT NULL
          AND EXISTS (
            SELECT 1
            FROM app.friendship f
            WHERE f.account_low_id = least(actor, e.host_account_id)
              AND f.account_high_id = greatest(actor, e.host_account_id)
              AND f.state = 'accepted'
          )
        )
      )
    ORDER BY sort_member DESC, e.created_at DESC
    LIMIT v_limit
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('events', v_rows));
END;
$$;

REVOKE ALL ON FUNCTION app.read_tables_directory(text, text, integer)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_tables_directory(text, text, integer)
  TO authenticated;

COMMIT;
