-- Allow player-hosted multi-round tournaments to start once min_seats are filled
-- (treating target_seats as max seats with automatic byes in pairing) and validate
-- team_3 divisibility for Three-Headed Giant tournaments.

BEGIN;

CREATE OR REPLACE FUNCTION app.create_event_lobby(p_params jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_play_mode text;
  v_visibility text;
  v_title text;
  v_card_source text;
  v_structure text;
  v_profile_id uuid;
  v_profile app.table_profile_revision;
  v_format_id uuid;
  v_commander_bracket smallint;
  v_cube_rev_id uuid;
  v_cube_mode text;
  v_cube_cards integer;
  v_cube_custom boolean;
  v_cube_sealed timestamptz;
  v_limited_ownership text;
  v_pack_funding_mode text;
  v_req_prod_id uuid;
  v_req_prod_qty smallint;
  v_target_seats smallint;
  v_min_seats smallint;
  v_total_rounds smallint;
  v_allow_ai boolean;
  v_allow_custom boolean;
  v_share_decks boolean;
  v_planechase boolean;
  v_roi smallint;
  v_is_2hg boolean;
  v_host_is_spectator boolean;
  v_host_team_ref text;
  v_host_deck_rev_id uuid;
  v_host_owned_packs smallint := 0;
  v_entry_pool_id uuid;
  v_entry_unit_coins numeric(78,0);
  v_prize_fee_coins numeric(78,0);
  v_host_extra_fee numeric(78,0);
  v_spectator_delay integer;
  v_org_zero_delay boolean;
  v_is_restricted boolean;
  v_event_id uuid;
  v_invite_code text := NULL;
  v_expires_at timestamptz := clock_timestamp() + interval '30 minutes';
  v_prize_slots jsonb;
  v_slot jsonb;
  v_slot_rank smallint;
  v_slot_kind text;
  v_slot_asset_def uuid;
  v_slot_sealed_id uuid;
  v_slot_pool_id uuid;
  v_slot_qty integer;
  v_slot_res jsonb;
  v_slot_res_id uuid;
  v_slot_quote numeric(78,0);
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  v_all_pool_ids uuid[] := ARRAY[]::uuid[];
  v_all_inv_ids uuid[] := ARRAY[]::uuid[];
  v_host_owner_id uuid;
  v_coin_def uuid;
  v_coin_inv uuid;
  v_pack_def uuid;
  v_pack_inv uuid;
  v_inv_id uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_host_part_id uuid;
  v_host_entry_hold_id uuid;
  v_host_funding_hold_id uuid;
  v_host_seat_owned smallint := 0;
  v_host_seat_missing smallint := 0;
  v_host_seat_entry_coins numeric(78,0) := 0;
  v_host_seat_total_coins numeric(78,0) := 0;
  v_funded_total_req integer := 0;
  v_funded_owned integer := 0;
  v_funded_missing integer := 0;
  v_funded_coins numeric(78,0) := 0;
  v_rem integer;
  v_chunk integer;
  v_res jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_params IS NULL OR jsonb_typeof(p_params) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'event payload must be an object'));
  END IF;

  -- Serialize per-account active-event check cleanly.
  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  BEGIN
    v_play_mode := coalesce(p_params->>'playMode', 'open');
    v_visibility := coalesce(p_params->>'visibility', 'open');
    v_title := btrim(coalesce(p_params->>'title', ''));
    v_card_source := coalesce(p_params->>'cardSource', 'constructed');
    v_structure := coalesce(p_params->>'tournamentStructure', 'single_match');
    v_profile_id := (p_params->>'tableProfileRevisionId')::uuid;
    v_format_id := NULLIF(p_params->>'formatId', '')::uuid;
    v_commander_bracket := NULLIF(p_params->>'commanderBracket', '')::smallint;
    v_cube_rev_id := NULLIF(p_params->>'cubeRevisionId', '')::uuid;
    v_limited_ownership := coalesce(
      p_params->>'limitedOwnership',
      CASE WHEN v_play_mode = 'open' THEN 'open_free' ELSE 'keeper' END
    );
    v_pack_funding_mode := coalesce(p_params->>'packFundingMode', 'none');
    v_req_prod_id := NULLIF(p_params->>'requiredSealedProductId', '')::uuid;
    v_req_prod_qty := coalesce((p_params->>'requiredProductQty')::smallint, 0);
    v_target_seats := coalesce((p_params->>'targetSeats')::smallint, 2);
    v_total_rounds := coalesce((p_params->>'totalRounds')::smallint, 1);
    v_allow_ai := coalesce((p_params->>'allowAiBots')::boolean, false);
    v_allow_custom := coalesce((p_params->>'allowCustomCards')::boolean, false);
    v_share_decks := coalesce((p_params->>'shareHostDecks')::boolean, false);
    v_planechase := coalesce((p_params->>'planechaseEnabled')::boolean, false);
    v_roi := NULLIF(p_params->>'rangeOfInfluence', '')::smallint;
    v_host_is_spectator := coalesce((p_params->>'hostIsSpectator')::boolean, false);
    v_host_team_ref := NULLIF(btrim(coalesce(p_params->>'hostTeamRef', '')), '');
    v_host_deck_rev_id := NULLIF(p_params->>'hostDeckRevisionId', '')::uuid;
    v_host_owned_packs := greatest(0, coalesce((p_params->>'hostOwnedPacksToUse')::smallint, 0));
    v_entry_pool_id := NULLIF(p_params->>'poolId', '')::uuid;
    v_entry_unit_coins := coalesce((p_params->>'entryProductUnitCoins')::numeric(78,0), 0);
    v_prize_fee_coins := coalesce((p_params->>'prizeFeePerPlayerCoins')::numeric(78,0), 0);
    v_host_extra_fee := coalesce((p_params->>'hostExtraFeeCoins')::numeric(78,0), 0);
    v_spectator_delay := coalesce((p_params->>'spectatorDelaySeconds')::integer, 240);
    v_org_zero_delay := coalesce((p_params->>'organizerZeroDelay')::boolean, false);
    v_prize_slots := coalesce(p_params->'prizeSlots', '[]'::jsonb);
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event parameter type'));
  END;

  IF v_play_mode NOT IN ('open', 'collection')
     OR v_visibility NOT IN ('open', 'friends_only', 'invite_only')
     OR length(v_title) NOT BETWEEN 1 AND 160
     OR v_card_source NOT IN ('constructed', 'booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed')
     OR v_structure NOT IN ('single_match', 'swiss', 'single_elimination', 'round_robin', 'multiplayer_pods')
     OR v_profile_id IS NULL
     OR v_target_seats NOT BETWEEN 2 AND 128
     OR v_total_rounds NOT BETWEEN 1 AND 16
     OR v_entry_unit_coins < 0 OR v_prize_fee_coins < 0 OR v_host_extra_fee < 0
     OR jsonb_typeof(v_prize_slots) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event configuration'));
  END IF;

  IF v_play_mode = 'open' AND (v_host_extra_fee > 0 OR v_prize_fee_coins > 0 OR v_entry_unit_coins > 0) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('fees', 'open play events must be free to enter'));
  END IF;

  -- Enforce 6 orthogonal matrix rules from declarative table_profile_revision capabilities.
  SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile unavailable'));
  END IF;

  -- Rule 1: Hard runtime gate.
  IF NOT v_profile.engine_supported THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile is not supported by the rules engine'));
  END IF;

  -- Rule 2: Structure x Profile.
  IF v_structure = 'single_match' THEN
    IF v_target_seats < v_profile.min_seats_per_match OR v_target_seats > v_profile.max_seats_per_match THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats outside profile seat bounds'));
    END IF;
    IF (v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0)
       OR (v_profile.entry_unit = 'team_3' AND (v_target_seats % 3) <> 0) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats must be divisible by team size'));
    END IF;
  ELSIF v_structure IN ('swiss', 'single_elimination', 'round_robin') THEN
    IF NOT v_profile.allows_multi_round OR v_profile.sides_per_match IS DISTINCT FROM 2 OR v_profile.is_asymmetric_roles THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'table profile does not support two-sided multi-round tournaments'));
    END IF;
    IF (v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0)
       OR (v_profile.entry_unit = 'team_3' AND (v_target_seats % 3) <> 0) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'tournament seats must be divisible by team size'));
    END IF;
  ELSIF v_structure = 'multiplayer_pods' THEN
    IF NOT v_profile.allows_multi_round OR v_profile.entry_unit <> 'solo' OR v_profile.sides_per_match IS NOT NULL OR v_profile.is_asymmetric_roles OR v_target_seats < 4 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'multiplayer_pods requires a solo FFA profile with at least 4 seats'));
    END IF;
  END IF;

  v_is_2hg := (v_profile.entry_unit = 'team_2');

  -- Rule 3: Team ref required for team profiles when host is seated.
  IF NOT v_host_is_spectator AND v_profile.entry_unit IN ('team_2', 'team_3') AND v_host_team_ref IS NULL THEN
    v_host_team_ref := 'team_a';
  END IF;

  -- Rule 4 & 5: Modifiers and Card Source gating.
  IF v_planechase AND NOT v_profile.supports_planechase THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('planechase', 'table profile does not support planechase'));
  END IF;
  IF v_roi IS NOT NULL AND (NOT v_profile.supports_roi OR v_target_seats < 4) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rangeOfInfluence', 'range of influence requires a supported 4+ seat profile'));
  END IF;
  IF (v_allow_custom OR v_share_decks) THEN
    IF v_play_mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('customCards', 'custom cards and shared host decks require open play'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  IF v_card_source = 'constructed' AND v_format_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('formatId', 'constructed events require a formatId'));
  END IF;

  IF v_card_source IN ('cube_draft', 'cube_sealed') THEN
    IF v_cube_rev_id IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube events require a sealed cubeRevisionId'));
    END IF;
    SELECT c.mode, r.card_count, r.has_custom_cards, r.sealed_at
    INTO v_cube_mode, v_cube_cards, v_cube_custom, v_cube_sealed
    FROM app.cube_revision r
    JOIN app.cube c ON c.id = r.cube_id
    WHERE r.id = v_cube_rev_id AND c.account_id = actor AND c.archived_at IS NULL;
    IF v_cube_mode IS NULL OR v_cube_sealed IS NULL OR v_cube_mode <> v_play_mode OR v_cube_cards < 180 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube revision must be owned, sealed, mode-matched, and at least 180 cards'));
    END IF;
    IF v_cube_custom AND NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  -- Enforce trade_restricted host rule: host_extra_fee_coins = 0.
  v_is_restricted := app.account_trade_restricted(actor);
  IF v_is_restricted AND v_host_extra_fee > 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('tradeRestricted', 'trade_restricted hosts cannot charge an extra coin fee'));
  END IF;

  FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
    v_slot_kind := v_slot->>'sourceKind';
    IF v_slot_kind = 'system_coin_pool' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'player-hosted events cannot pay coin prizes'));
    END IF;
    IF v_slot_kind NOT IN ('host_asset', 'supply_purchase') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'invalid prize slot sourceKind'));
    END IF;
    IF v_play_mode = 'open' AND v_slot_kind = 'supply_purchase' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'open play events only support host_asset prizes'));
    END IF;
    IF v_slot_kind = 'supply_purchase' THEN
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      IF v_slot_pool_id IS NULL OR v_slot_sealed_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'supply_purchase prize slots require poolId and sealedProductId'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_slot_pool_id);
    END IF;
  END LOOP;

  -- Resolve entry supply pool if host_funded or seated player_funded needs Supply packs.
  IF v_play_mode = 'collection' AND v_req_prod_qty > 0 AND v_req_prod_id IS NOT NULL THEN
    IF v_pack_funding_mode = 'host_funded' THEN
      v_funded_total_req := v_target_seats::integer * v_req_prod_qty::integer;
      v_funded_owned := least(v_funded_total_req, v_host_owned_packs::integer);
      v_funded_missing := v_funded_total_req - v_funded_owned;
    ELSIF v_pack_funding_mode = 'player_funded' AND NOT v_host_is_spectator THEN
      v_host_seat_owned := least(v_req_prod_qty, v_host_owned_packs);
      v_host_seat_missing := v_req_prod_qty - v_host_seat_owned;
    END IF;

    IF v_funded_missing > 0 OR v_host_seat_missing > 0 THEN
      IF v_entry_pool_id IS NULL THEN
        SELECT p.id INTO v_entry_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = v_req_prod_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_entry_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_entry_pool_id);
    END IF;
  END IF;

  IF v_visibility = 'invite_only' THEN
    v_invite_code := substr(md5(gen_random_uuid()::text || ':' || actor::text), 1, 12);
  END IF;

  v_min_seats := CASE
    WHEN v_structure IN ('swiss', 'single_elimination', 'round_robin') THEN
      CASE
        WHEN v_profile.entry_unit = 'team_3' THEN least(v_target_seats, 6::smallint)
        ELSE least(v_target_seats, 4::smallint)
      END
    ELSE v_target_seats
  END;

  INSERT INTO app.event (
    origin, host_account_id, host_is_spectator, play_mode, visibility, title,
    card_source, tournament_structure, table_profile_revision_id,
    format_id, commander_bracket, cube_revision_id,
    limited_ownership, pack_funding_mode, required_sealed_product_id, required_product_qty,
    target_seats, min_seats, total_rounds,
    allow_ai_bots, allow_custom_cards, share_host_decks,
    planechase_enabled, range_of_influence, is_two_headed_giant, is_ranked,
    entry_product_unit_coins, prize_fee_per_player_coins, host_extra_fee_coins,
    spectator_delay_seconds, organizer_zero_delay,
    state, lobby_expires_at, invite_code
  ) VALUES (
    'player', actor, v_host_is_spectator, v_play_mode, v_visibility, v_title,
    v_card_source, v_structure, v_profile_id,
    v_format_id, v_commander_bracket, v_cube_rev_id,
    v_limited_ownership, v_pack_funding_mode, v_req_prod_id, v_req_prod_qty,
    v_target_seats, v_min_seats, v_total_rounds,
    v_allow_ai, v_allow_custom, v_share_decks,
    v_planechase, v_roi, v_is_2hg, false,
    v_entry_unit_coins, v_prize_fee_coins, v_host_extra_fee,
    v_spectator_delay, v_org_zero_delay,
    'lobby', v_expires_at, v_invite_code
  ) RETURNING id INTO v_event_id;

  -- Lock 2: Lock all affected set_supply_pool rows strictly ORDER BY id before any inventory_asset.
  IF cardinality(v_all_pool_ids) > 0 THEN
    PERFORM id FROM app.set_supply_pool
    WHERE id = ANY(v_all_pool_ids)
    ORDER BY id FOR UPDATE;
  END IF;

  -- Ensure all required host inventory_asset rows exist, then lock ALL strictly ORDER BY id (Lock 3).
  SELECT id INTO v_host_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  SELECT id INTO v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';

  IF v_host_owner_id IS NOT NULL THEN
    IF v_coin_def IS NOT NULL AND (
      v_prize_fee_coins > 0 OR v_funded_missing > 0 OR v_host_seat_missing > 0
      OR EXISTS (SELECT 1 FROM jsonb_array_elements(v_prize_slots) el WHERE el->>'sourceKind' = 'supply_purchase')
    ) THEN
      v_coin_inv := app.ensure_inventory(v_host_owner_id, v_coin_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_coin_inv);
    END IF;

    IF (v_funded_owned > 0 OR v_host_seat_owned > 0) AND v_req_prod_id IS NOT NULL THEN
      v_pack_def := app.ensure_sealed_product_asset(v_req_prod_id);
      v_pack_inv := app.ensure_inventory(v_host_owner_id, v_pack_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_pack_inv);
    END IF;

    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      IF v_slot->>'sourceKind' = 'host_asset' THEN
        v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
        IF v_slot_asset_def IS NOT NULL THEN
          v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
          v_all_inv_ids := array_append(v_all_inv_ids, v_inv_id);
        END IF;
      END IF;
    END LOOP;

    IF cardinality(v_all_inv_ids) > 0 THEN
      PERFORM id FROM app.inventory_asset
      WHERE id = ANY(v_all_inv_ids)
      ORDER BY id FOR UPDATE;
    END IF;
  END IF;

  -- Escrow prize slots (`host_asset` and escrow-backed `supply_purchase`).
  IF jsonb_array_length(v_prize_slots) > 0 THEN
    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      v_slot_rank := (v_slot->>'targetRank')::smallint;
      v_slot_kind := v_slot->>'sourceKind';
      v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_qty := (v_slot->>'quantity')::integer;
      v_hold_id := NULL;
      v_slot_res_id := NULL;

      IF v_slot_rank IS NULL OR v_slot_rank < 1 OR v_slot_rank > v_target_seats
         OR v_slot_qty IS NULL OR v_slot_qty < 1 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid prize slot rank or quantity';
      END IF;

      IF v_slot_kind = 'host_asset' THEN
        IF v_host_owner_id IS NULL OR v_slot_asset_def IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'host_asset prize requires active owner and assetDefinitionId';
        END IF;
        v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_slot_asset_def, 'quantity', v_slot_qty::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient host inventory for prize slot';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_inv_id, v_slot_qty);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      ELSIF v_slot_kind = 'supply_purchase' THEN
        IF v_host_owner_id IS NULL OR v_coin_inv IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'active host coin inventory required for supply_purchase prize';
        END IF;
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_slot_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_slot_sealed_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool or sealed product unavailable for prize slot';
        END IF;
        v_slot_quote := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_slot_qty,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_slot_quote IS NULL OR v_slot_quote <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for prize slot';
        END IF;
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_slot_quote::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins to escrow supply_purchase prize';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':supply_rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_coin_inv, v_slot_quote);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        v_slot_res := app.reserve_set_supply_units(
          v_slot_pool_id, v_slot_sealed_id, v_event_id, actor, 'prize_pack',
          v_slot_qty, v_hold_id, v_expires_at
        );
        IF v_slot_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_slot_res->'data'->>'stock', v_slot_res->'data'->>'limit', v_slot_res->'data'->>'hold', 'supply prize reservation failed');
        END IF;
        v_slot_res_id := (v_slot_res->'data'->>'reservationId')::uuid;
      END IF;

      INSERT INTO app.event_prize_slot (
        event_id, target_rank, source_kind, asset_definition_id, sealed_product_id,
        quantity, host_hold_id, supply_reservation_id
      ) VALUES (
        v_event_id, v_slot_rank, v_slot_kind, v_slot_asset_def, v_slot_sealed_id,
        v_slot_qty, v_hold_id, v_slot_res_id
      );
    END LOOP;
  END IF;

  -- Escrow host_funded packs upfront for all target_seats (owned packs + Supply reservations).
  IF v_play_mode = 'collection' AND v_pack_funding_mode = 'host_funded' AND v_funded_total_req > 0 THEN
    IF v_host_owner_id IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for host_funded packs';
    END IF;
    IF v_funded_missing > 0 THEN
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host_funded packs';
      END IF;
      v_funded_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        v_funded_missing,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF v_funded_coins IS NULL OR v_funded_coins <= 0 THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host_funded packs';
      END IF;
      IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_funded_coins::text))) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins for host_funded packs';
      END IF;
    END IF;
    IF v_funded_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_funded_owned::text))) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available owned packs for host_funded event';
    END IF;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry_hold', v_event_id::text || ':host_funded:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
    RETURNING id INTO v_hold_op;

    INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
    RETURNING id INTO v_host_funding_hold_id;

    IF v_funded_coins > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_coin_inv, v_funded_coins);
    END IF;
    IF v_funded_owned > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_pack_inv, v_funded_owned);
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;
    UPDATE app.event SET host_funding_hold_id = v_host_funding_hold_id WHERE id = v_event_id;

    v_rem := v_funded_missing;
    WHILE v_rem > 0 LOOP
      v_chunk := least(v_rem, 72);
      v_res := app.reserve_set_supply_units(
        v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
        v_chunk, v_host_funding_hold_id, v_expires_at
      );
      IF v_res->>'status' <> 'success' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'limit', v_res->'data'->>'hold', 'host_funded supply reservation failed');
      END IF;
      v_rem := v_rem - v_chunk;
    END LOOP;
  END IF;

  -- Seat the host at seat_index 0 unless host chose non-playing spectator mode.
  -- In Collection Play, escrow host's seat 0 entry packs + prize fee (excluding host_extra_fee_coins).
  IF NOT v_host_is_spectator THEN
    IF v_play_mode = 'collection' THEN
      IF v_host_seat_missing > 0 THEN
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host entry packs';
        END IF;
        v_host_seat_entry_coins := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_host_seat_missing,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_host_seat_entry_coins IS NULL OR v_host_seat_entry_coins <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host entry packs';
        END IF;
      END IF;

      v_host_seat_total_coins := v_host_seat_entry_coins + v_prize_fee_coins;

      IF v_host_seat_total_coins > 0 OR v_host_seat_owned > 0 THEN
        IF v_host_owner_id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for seat entry escrow';
        END IF;
        IF v_host_seat_total_coins > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_host_seat_total_coins::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available coins for seat entry';
        END IF;
        IF v_host_seat_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_host_seat_owned::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available owned packs for seat entry';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_entry_hold', v_event_id::text || ':host_seat:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_host_entry_hold_id;

        IF v_host_seat_total_coins > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_coin_inv, v_host_seat_total_coins);
        END IF;
        IF v_host_seat_owned > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_pack_inv, v_host_seat_owned);
        END IF;

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        IF v_host_seat_missing > 0 THEN
          v_res := app.reserve_set_supply_units(
            v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
            v_host_seat_missing, v_host_entry_hold_id, v_expires_at
          );
          IF v_res->>'status' <> 'success' THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'host entry supply reservation failed');
          END IF;
        END IF;
      END IF;
    END IF;

    INSERT INTO app.event_participant (
      event_id, seat_index, team_ref, account_id, controller_kind,
      deck_revision_id, owned_packs_used, entry_hold_id
    ) VALUES (
      v_event_id, 0, v_host_team_ref, actor, 'human',
      v_host_deck_rev_id, v_host_seat_owned, v_host_entry_hold_id
    ) RETURNING id INTO v_host_part_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', v_event_id,
      'hostParticipantId', v_host_part_id,
      'inviteCode', v_invite_code,
      'lobbyExpiresAt', to_char(v_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
EXCEPTION
  WHEN check_violation OR foreign_key_violation OR invalid_parameter_value THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $function$
;

CREATE OR REPLACE FUNCTION app.start_event(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  v_entry_unit text;
  seat_count integer;
  non_host_humans integer;
  host_fee_credit numeric(78,0) := 0;
  v_host_owner_id uuid;
  v_coin_def uuid;
  v_host_coin_inv uuid;
  v_op_id uuid;
  v_line record;
  v_next_state text;
  v_sides integer;
  v_resolved_rounds smallint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable or caller is not host'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id AND NOT dropped;
  IF seat_count < ev.min_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'not enough seated players to start'));
  END IF;
  SELECT tpr.entry_unit INTO v_entry_unit FROM app.table_profile_revision tpr WHERE tpr.id = ev.table_profile_revision_id;
  IF (v_entry_unit = 'team_2' AND (seat_count % 2) <> 0)
     OR (v_entry_unit = 'team_3' AND (seat_count % 3) <> 0) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'seated players must form complete teams before starting'));
  END IF;

  -- Lock 2: Consume all Supply reservations for this event (locks set_supply_pool ORDER BY id)
  PERFORM app.consume_event_supply_reservations(p_event_id);

  SELECT count(*)::integer INTO non_host_humans
  FROM app.event_participant
  WHERE event_id = p_event_id
    AND controller_kind = 'human'
    AND account_id IS DISTINCT FROM ev.host_account_id;

  host_fee_credit := ev.host_extra_fee_coins * non_host_humans::numeric;
  IF host_fee_credit > 0 THEN
    SELECT id INTO v_host_owner_id FROM app.asset_owner WHERE account_id = ev.host_account_id AND state = 'active';
    SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    IF v_host_owner_id IS NOT NULL THEN
      v_host_coin_inv := app.ensure_inventory(v_host_owner_id, v_coin_def);
    END IF;
  END IF;

  -- Lock 3: Pre-lock ALL affected inventory_asset rows strictly ORDER BY id
  -- (entry holds + host_funded hold + supply_purchase prize coin holds + host fee credit).
  PERFORM i.id
  FROM app.inventory_asset i
  WHERE i.id = v_host_coin_inv
     OR EXISTS (
       SELECT 1 FROM app.hold_line hl
       WHERE hl.inventory_asset_id = i.id
         AND hl.hold_id IN (
           SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
           UNION
           SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
           UNION
           SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
         )
     )
  ORDER BY i.id FOR UPDATE;

  -- Consume entry holds, host_funded hold, and supply_purchase coin holds
  -- (host_asset prize holds stay 'held' until completion!).
  IF EXISTS (
    SELECT 1 FROM app.asset_hold h
    WHERE h.state = 'held'
      AND h.id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      )
  ) OR host_fee_credit > 0 THEN
    UPDATE app.asset_hold
    SET state = 'consumed'
    WHERE state = 'held'
      AND id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      );

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_start', p_event_id::text, 'unified_event_start_v1', actor, clock_timestamp(), 'pending')
    RETURNING id INTO v_op_id;

    FOR v_line IN
      SELECT hl.inventory_asset_id, sum(hl.quantity) AS qty
      FROM app.hold_line hl
      WHERE hl.hold_id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      )
      GROUP BY hl.inventory_asset_id
      ORDER BY hl.inventory_asset_id ASC
    LOOP
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (v_op_id, v_line.inventory_asset_id, 'debit', v_line.qty, 'event_start', p_event_id::text);
    END LOOP;

    -- Credit 100% of host_extra_fee_coins to host (0% platform burn).
    IF host_fee_credit > 0 AND v_host_coin_inv IS NOT NULL THEN
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (v_op_id, v_host_coin_inv, 'credit', host_fee_credit, 'event_host_fee', p_event_id::text);
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_op_id;
  END IF;

  v_next_state := CASE
    WHEN ev.card_source IN ('booster_draft', 'cube_draft') THEN 'drafting'
    WHEN ev.card_source IN ('sealed_deck', 'prerelease_sealed', 'cube_sealed') THEN 'deckbuilding'
    ELSE 'running'
  END;

  v_sides := CASE
    WHEN v_entry_unit = 'team_3' THEN greatest(2, seat_count / 3)
    WHEN v_entry_unit = 'team_2' THEN greatest(2, seat_count / 2)
    ELSE greatest(2, seat_count)
  END;

  v_resolved_rounds := CASE
    WHEN ev.tournament_structure IN ('swiss', 'single_elimination') THEN
      greatest(1, ceil(ln(v_sides::double precision) / ln(2.0))::integer)::smallint
    WHEN ev.tournament_structure = 'round_robin' THEN
      greatest(1, v_sides - 1)::smallint
    ELSE ev.total_rounds
  END;

  UPDATE app.event
  SET state = v_next_state,
      total_rounds = v_resolved_rounds,
      current_round = CASE WHEN v_next_state = 'running' THEN 1 ELSE 0 END,
      started_at = clock_timestamp()
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'state', v_next_state,
      'hostFeeCreditedCoins', host_fee_credit::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.create_event_lobby(jsonb) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.create_event_lobby(jsonb) TO authenticated;

REVOKE ALL ON FUNCTION app.start_event(uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.start_event(uuid) TO authenticated;

COMMIT;
