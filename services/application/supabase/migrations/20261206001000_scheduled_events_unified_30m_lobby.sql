-- Wire scheduled Collection Play occurrences directly into the unified `app.event`
-- 30-minute lobby lifecycle (`starts_at` -> `starts_at + 30 minutes`), fix
-- `system_entry_coins` in `app.join_event_lobby`, seed canonical table profiles,
-- and make `app.read_collection_event_calendar` self-heal locally when `pg_cron`
-- is absent.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Seed canonical table profiles required by unified `app.event` lobbies
-- ---------------------------------------------------------------------------
INSERT INTO app.table_profile_revision (
  key, revision_ref, rules_ref,
  entry_unit, sides_per_match, min_seats_per_match, max_seats_per_match,
  is_asymmetric_roles, allows_multi_round, requires_scheme_pool,
  supports_planechase, supports_roi, engine_supported
) VALUES
  (
    'duel_1v1', 'v1', 'rules:duel-1v1-v1',
    'solo', 2, 2, 2,
    false, true, false,
    true, false, true
  ),
  (
    'commander_ffa', 'v1', 'rules:commander-ffa-v1',
    'solo', NULL, 4, 4,
    false, true, false,
    true, true, true
  ),
  (
    'two_headed_giant', 'v1', 'rules:2hg-v1',
    'team_2', 2, 4, 4,
    false, true, false,
    true, false, true
  )
ON CONFLICT (key, revision_ref) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 2. Link `app.collection_scheduled_occurrence` to unified `app.event`
-- ---------------------------------------------------------------------------
ALTER TABLE app.collection_scheduled_occurrence
  ADD COLUMN IF NOT EXISTS unified_event_id uuid REFERENCES app.event(id) ON DELETE RESTRICT;

CREATE INDEX IF NOT EXISTS collection_scheduled_occurrence_unified_event_idx
  ON app.collection_scheduled_occurrence (unified_event_id)
  WHERE unified_event_id IS NOT NULL;

GRANT SELECT (unified_event_id)
  ON app.collection_scheduled_occurrence TO authenticated;

-- ---------------------------------------------------------------------------
-- 3. Include `system_entry_coins` when joining a `system_scheduled` event lobby
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.join_event_lobby(
  p_event_id uuid,
  p_team_ref text DEFAULT NULL,
  p_deck_revision_id uuid DEFAULT NULL,
  p_owned_packs_to_use smallint DEFAULT 0,
  p_pool_id uuid DEFAULT NULL,
  p_invite_code text DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  prof app.table_profile_revision;
  seat_count integer;
  next_seat smallint;
  clean_team text := NULLIF(btrim(coalesce(p_team_ref, '')), '');
  team_cap integer;
  team_count integer;
  owned_packs smallint := greatest(0, coalesce(p_owned_packs_to_use, 0));
  missing_packs integer := 0;
  v_pool_id uuid := p_pool_id;
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  entry_coins numeric(78,0) := 0;
  total_coins numeric(78,0) := 0;
  v_owner_id uuid;
  v_coin_def uuid;
  v_pack_def uuid;
  v_coin_inv uuid;
  v_pack_inv uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_res jsonb;
  v_part_id uuid;
  v_deck_bracket smallint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event row
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  -- Enforce event visibility access control.
  IF ev.visibility = 'friends_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.friendship f
      WHERE f.account_low_id = least(actor, ev.host_account_id)
        AND f.account_high_id = greatest(actor, ev.host_account_id)
        AND f.state = 'accepted'
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'event is restricted to friends of the host'));
    END IF;
  ELSIF ev.visibility = 'invite_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF ev.invite_code IS NULL OR p_invite_code IS NULL OR btrim(p_invite_code) <> ev.invite_code THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'valid invite code is required to join this event'));
    END IF;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  -- Scheduled Collection Play eligibility: maturity, format-matching Collection deck, Commander Bracket.
  IF ev.origin = 'system_scheduled' AND ev.play_mode = 'collection' THEN
    IF app.account_trade_restricted(actor) THEN
      RETURN jsonb_build_object(
        'status', 'fail',
        'data', jsonb_build_object(
          'restriction',
          'collection scheduled events unlock at account maturity (7 days and 25 real matchmade PvP games)'
        )
      );
    END IF;

    IF ev.card_source = 'constructed' THEN
      IF p_deck_revision_id IS NULL OR NOT EXISTS (
        SELECT 1
        FROM app.deck_revision r
        JOIN app.deck d ON d.id = r.deck_id
        WHERE r.id = p_deck_revision_id
          AND d.account_id = actor
          AND d.mode = 'collection'
          AND d.format_id = ev.format_id
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('deck', 'valid owned collection deck matching the event format is required')
        );
      END IF;

      IF ev.commander_bracket IS NOT NULL THEN
        SELECT a.assessed_bracket INTO v_deck_bracket
        FROM app.deck_bracket_assessment a
        WHERE a.deck_revision_id = p_deck_revision_id
          AND a.owner_account_id = actor;

        IF v_deck_bracket IS NULL OR v_deck_bracket <> ev.commander_bracket THEN
          RETURN jsonb_build_object(
            'status', 'fail',
            'data', jsonb_build_object(
              'bracket',
              format('deck must be assessed in Commander Bracket %s to enter this event', ev.commander_bracket)
            )
          );
        END IF;
      END IF;
    END IF;
  END IF;

  SELECT * INTO STRICT prof FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count >= ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'event lobby is full'));
  END IF;

  IF prof.entry_unit IN ('team_2', 'team_3') THEN
    team_cap := CASE WHEN prof.entry_unit = 'team_2' THEN 2 ELSE 3 END;
    IF clean_team IS NULL AND ev.origin = 'system_scheduled' THEN
      SELECT 'team-' || gs::text INTO clean_team
      FROM generate_series(1, greatest(1, ceil(ev.target_seats::numeric / team_cap)::integer)) AS gs
      WHERE (
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = p_event_id AND ep.team_ref = 'team-' || gs::text
      ) < team_cap
      ORDER BY gs ASC
      LIMIT 1;
    END IF;
    IF clean_team IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'teamRef is required for team events'));
    END IF;
    SELECT count(*)::integer INTO team_count
    FROM app.event_participant
    WHERE event_id = p_event_id AND team_ref = clean_team;
    IF team_count >= team_cap THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'selected team is full'));
    END IF;
  END IF;

  -- Pick lowest unused seat_index in [0, target_seats - 1].
  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.target_seats - 1) AS gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND ep.seat_index = gs
  )
  ORDER BY gs ASC
  LIMIT 1;

  -- Compute entry packs + system entry fee + prize fee + host extra fee for Collection Play.
  IF ev.play_mode = 'collection' THEN
    IF ev.pack_funding_mode = 'player_funded' AND ev.required_product_qty > 0 AND ev.required_sealed_product_id IS NOT NULL THEN
      IF owned_packs > ev.required_product_qty THEN
        owned_packs := ev.required_product_qty;
      END IF;
      missing_packs := ev.required_product_qty - owned_packs;
    ELSE
      owned_packs := 0;
      missing_packs := 0;
    END IF;

    IF missing_packs > 0 THEN
      IF v_pool_id IS NULL THEN
        SELECT p.id INTO v_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = ev.required_sealed_product_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
      END IF;

      -- Lock 2: Supply pool before inventory_asset
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = ev.required_sealed_product_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'supply pool or sealed product unavailable'));
      END IF;

      entry_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        missing_packs,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF entry_coins IS NULL OR entry_coins <= 0 THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock for entry packs'));
      END IF;
    END IF;

    total_coins := entry_coins + ev.system_entry_coins + ev.prize_fee_per_player_coins + ev.host_extra_fee_coins;

    IF total_coins > 0 OR owned_packs > 0 THEN
      SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
      IF v_owner_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'active asset owner unavailable'));
      END IF;

      IF total_coins > 0 THEN
        SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
        v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);
      END IF;
      IF owned_packs > 0 THEN
        v_pack_def := app.ensure_sealed_product_asset(ev.required_sealed_product_id);
        v_pack_inv := app.ensure_inventory(v_owner_id, v_pack_def);
      END IF;

      -- Lock 3: Inventory rows strictly ordered by id
      PERFORM id FROM app.inventory_asset
      WHERE id IN (v_coin_inv, v_pack_inv)
      ORDER BY id FOR UPDATE;

      IF total_coins > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', total_coins::text))) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('coins', 'not enough available coins'));
      END IF;
      IF owned_packs > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', owned_packs::text))) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packs', 'not enough available owned packs'));
      END IF;

      INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES ('event_entry_hold', p_event_id::text || ':' || actor::text || ':' || gen_random_uuid()::text, 'unified_event_join_v1', actor, clock_timestamp(), 'pending')
      RETURNING id INTO v_hold_op;

      INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
      VALUES (v_owner_id, 'event_entry', p_event_id::text || ':' || v_hold_op::text, 'held', v_hold_op)
      RETURNING id INTO v_hold_id;

      IF total_coins > 0 THEN
        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_coin_inv, total_coins);
      END IF;
      IF owned_packs > 0 THEN
        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_pack_inv, owned_packs);
      END IF;

      UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      IF missing_packs > 0 THEN
        v_res := app.reserve_set_supply_units(
          v_pool_id,
          ev.required_sealed_product_id,
          p_event_id,
          actor,
          'entry_pack',
          missing_packs,
          v_hold_id,
          coalesce(ev.lobby_expires_at, clock_timestamp() + interval '30 minutes')
        );
        IF v_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'supply reservation failed');
        END IF;
      END IF;
    END IF;
  END IF;

  INSERT INTO app.event_participant (
    event_id, seat_index, team_ref, account_id, controller_kind,
    deck_revision_id, owned_packs_used, entry_hold_id
  ) VALUES (
    p_event_id, next_seat, clean_team, actor, 'human',
    p_deck_revision_id, owned_packs, v_hold_id
  ) RETURNING id INTO v_part_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'participantId', v_part_id,
      'seatIndex', next_seat,
      'breakdown', jsonb_build_object(
        'ownedPacksUsed', owned_packs,
        'missingPacks', missing_packs,
        'entryCoins', entry_coins::text,
        'systemEntryCoins', ev.system_entry_coins::text,
        'prizeFeeCoins', ev.prize_fee_per_player_coins::text,
        'hostExtraFeeCoins', ev.host_extra_fee_coins::text,
        'totalCoins', total_coins::text
      )
    )
  );
EXCEPTION
  WHEN unique_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event or seat conflict'));
  WHEN check_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $$;

-- ---------------------------------------------------------------------------
-- 4. Unified 30-Minute Scheduled Event Lifecycle Sweeper
--    Canonical mode (`p_open_lead_minutes = 0`): opens at exact `starts_at`,
--    creates a unified `app.event` (`origin = 'system_scheduled'`, `state = 'lobby'`,
--    `lobby_expires_at = starts_at + 30 minutes`), and auto-launches or auto-closes
--    after 30 minutes matching player-hosted tables.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_collection_event_lifecycle(
  p_open_lead_minutes integer DEFAULT 0
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  lead_mins integer := least(greatest(coalesce(p_open_lead_minutes, 0), 0), 1440);
  now_ts timestamptz := clock_timestamp();
  occ app.collection_scheduled_occurrence;
  fmt_id uuid;
  profile_id uuid;
  sealed_prod_id uuid;
  new_event_id uuid;
  new_swiss_id uuid;
  new_limited_id uuid;
  recipe_id uuid;
  lim_variant text;
  lim_econ text;
  lim_2hg boolean;
  lim_pack_count smallint;
  ev_card_source text;
  ev_structure text;
  ev_rounds smallint;
  ev_min_seats smallint;
  ev_target_seats smallint;
  ev_expires_at timestamptz;
  active_count integer;
  unified_count integer;
  unified_state text;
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
  -- Stage 0: Expire stale scheduled occurrences whose 30-minute open window passed
  -- -------------------------------------------------------------------------
  IF lead_mins = 0 THEN
    UPDATE app.collection_scheduled_occurrence
    SET state = 'canceled'
    WHERE state = 'scheduled'
      AND starts_at + interval '30 minutes' <= now_ts;
  END IF;

  -- -------------------------------------------------------------------------
  -- Stage 1: Open scheduled occurrences at starts_at (or starts_at - lead_mins)
  -- -------------------------------------------------------------------------
  FOR occ IN
    SELECT * FROM app.collection_scheduled_occurrence
    WHERE state = 'scheduled'
      AND unified_event_id IS NULL
      AND limited_event_id IS NULL
      AND swiss_tournament_id IS NULL
      AND starts_at <= now_ts + make_interval(mins => lead_mins)
      AND (lead_mins > 0 OR starts_at + interval '30 minutes' > now_ts)
    ORDER BY starts_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    new_event_id := NULL;
    new_swiss_id := NULL;
    new_limited_id := NULL;
    fmt_id := NULL;
    profile_id := NULL;
    sealed_prod_id := NULL;
    ev_expires_at := CASE
      WHEN lead_mins = 0 THEN occ.starts_at + interval '30 minutes'
      ELSE greatest(occ.starts_at, now_ts + interval '30 minutes')
    END;
    ev_min_seats := least(greatest(occ.min_players, 2), 128)::smallint;
    ev_target_seats := least(greatest(occ.max_players, ev_min_seats), 128)::smallint;
    ev_rounds := CASE
      WHEN ev_target_seats <= 8 THEN 3
      WHEN ev_target_seats <= 32 THEN 4
      ELSE 5
    END;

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
        ev_rounds,
        least(greatest(occ.max_players, 4), 256),
        occ.commander_bracket,
        occ.starts_at,
        'registering'
      ) RETURNING id INTO new_swiss_id;

      ev_card_source := 'constructed';
      IF occ.event_kind = 'commander_bracket_showcase' THEN
        ev_structure := 'multiplayer_pods';
        SELECT id INTO profile_id
        FROM app.table_profile_revision
        WHERE key = 'commander_ffa' AND engine_supported
        ORDER BY revision_ref DESC LIMIT 1;
      ELSE
        ev_structure := 'swiss';
        SELECT id INTO profile_id
        FROM app.table_profile_revision
        WHERE key = 'duel_1v1' AND engine_supported
        ORDER BY revision_ref DESC LIMIT 1;
      END IF;

      IF profile_id IS NOT NULL THEN
        INSERT INTO app.event (
          origin, schedule_occurrence_key, host_account_id, host_is_spectator,
          play_mode, visibility, title, flight_label,
          card_source, tournament_structure, table_profile_revision_id,
          format_id, commander_bracket, limited_ownership, pack_funding_mode,
          required_sealed_product_id, required_product_qty,
          target_seats, min_seats, total_rounds,
          allow_ai_bots, allow_custom_cards, share_host_decks,
          planechase_enabled, is_two_headed_giant, is_ranked,
          system_entry_coins, system_burn_coins,
          state, starts_at, lobby_expires_at, trophy_title
        ) VALUES (
          'system_scheduled', occ.idempotency_key, NULL, false,
          'collection', 'open', left(occ.title, 160), NULLIF(left(btrim(coalesce(occ.flight_label, '')), 120), ''),
          ev_card_source, ev_structure, profile_id,
          fmt_id, occ.commander_bracket, 'system_phantom', 'none',
          NULL, 0,
          ev_target_seats, ev_min_seats, ev_rounds,
          false, false, false,
          false, false, true,
          occ.entry_coins, occ.burn_coins,
          'lobby', occ.starts_at, ev_expires_at, NULLIF(left(btrim(occ.trophy_title), 120), '')
        )
        ON CONFLICT (schedule_occurrence_key) DO NOTHING
        RETURNING id INTO new_event_id;

        IF new_event_id IS NULL THEN
          SELECT id INTO new_event_id FROM app.event WHERE schedule_occurrence_key = occ.idempotency_key;
        END IF;
      END IF;

      UPDATE app.collection_scheduled_occurrence
      SET swiss_tournament_id = new_swiss_id,
          unified_event_id = new_event_id,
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
        ev_card_source := 'booster_draft';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_draft' ELSE 'collection_phantom_draft' END;
      ELSIF occ.event_kind IN ('quarterly_prerelease_sealed', 'quarterly_prerelease_two_headed_giant') THEN
        lim_variant := 'prerelease_sealed';
        ev_card_source := 'prerelease_sealed';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      ELSE
        lim_variant := 'sealed_deck';
        ev_card_source := 'sealed_deck';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      END IF;

      lim_pack_count := least(greatest(occ.required_product_qty, 0), 12)::smallint;
      recipe_id := NULL;
      IF lim_pack_count > 0 THEN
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
          SELECT ad.recipe_id INTO recipe_id
          FROM app.asset_definition ad
          WHERE ad.kind = 'pack' AND ad.recipe_id IS NOT NULL
          ORDER BY ad.recipe_id DESC
          LIMIT 1;
        END IF;

        IF recipe_id IS NULL THEN
          CONTINUE;
        END IF;

        SELECT sp.id INTO sealed_prod_id
        FROM app.sealed_product sp
        WHERE sp.active
          AND NOT sp.is_container
          AND (occ.set_code IS NULL OR upper(sp.set_code) = upper(occ.set_code))
          AND (occ.required_product_kind IS NULL OR sp.product_line = occ.required_product_kind)
        ORDER BY sp.id DESC
        LIMIT 1;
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

      SELECT id INTO fmt_id FROM app.format WHERE key = occ.format_key;
      SELECT id INTO profile_id
      FROM app.table_profile_revision
      WHERE key = CASE WHEN lim_2hg THEN 'two_headed_giant' ELSE 'duel_1v1' END
        AND engine_supported
      ORDER BY revision_ref DESC LIMIT 1;

      IF profile_id IS NOT NULL AND (lim_pack_count = 0 OR sealed_prod_id IS NOT NULL) THEN
        INSERT INTO app.event (
          origin, schedule_occurrence_key, host_account_id, host_is_spectator,
          play_mode, visibility, title, flight_label,
          card_source, tournament_structure, table_profile_revision_id,
          format_id, commander_bracket, limited_ownership, pack_funding_mode,
          required_sealed_product_id, required_product_qty,
          target_seats, min_seats, total_rounds,
          allow_ai_bots, allow_custom_cards, share_host_decks,
          planechase_enabled, is_two_headed_giant, is_ranked,
          system_entry_coins, system_burn_coins,
          state, starts_at, lobby_expires_at, trophy_title
        ) VALUES (
          'system_scheduled', occ.idempotency_key, NULL, false,
          'collection', 'open', left(occ.title, 160), NULLIF(left(btrim(coalesce(occ.flight_label, '')), 120), ''),
          ev_card_source, 'swiss', profile_id,
          fmt_id, NULL,
          CASE WHEN lim_pack_count > 0 THEN 'keeper' ELSE 'system_phantom' END,
          CASE WHEN lim_pack_count > 0 AND sealed_prod_id IS NOT NULL THEN 'player_funded' ELSE 'none' END,
          sealed_prod_id, CASE WHEN sealed_prod_id IS NOT NULL THEN lim_pack_count ELSE 0 END,
          ev_target_seats, ev_min_seats, 3,
          false, false, false,
          false, lim_2hg, true,
          occ.entry_coins, occ.burn_coins,
          'lobby', occ.starts_at, ev_expires_at, NULLIF(left(btrim(occ.trophy_title), 120), '')
        )
        ON CONFLICT (schedule_occurrence_key) DO NOTHING
        RETURNING id INTO new_event_id;

        IF new_event_id IS NULL THEN
          SELECT id INTO new_event_id FROM app.event WHERE schedule_occurrence_key = occ.idempotency_key;
        END IF;
      END IF;

      UPDATE app.collection_scheduled_occurrence
      SET limited_event_id = new_limited_id,
          unified_event_id = new_event_id,
          state = 'open'
      WHERE id = occ.id;
      opened_count := opened_count + 1;
    END IF;
  END LOOP;

  -- -------------------------------------------------------------------------
  -- Stage 2: Launch or cancel open occurrences when the 30-minute window ends
  --          (or at starts_at when legacy explicit lead_mins > 0 is passed)
  -- -------------------------------------------------------------------------
  FOR occ IN
    SELECT * FROM app.collection_scheduled_occurrence
    WHERE state = 'open'
      AND (
        (lead_mins = 0 AND starts_at + interval '30 minutes' <= now_ts)
        OR (lead_mins > 0 AND starts_at <= now_ts)
      )
    ORDER BY starts_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    unified_count := 0;
    unified_state := NULL;
    IF occ.unified_event_id IS NOT NULL THEN
      -- Lock 1 (global hierarchy): app.event before supply/inventory/participants
      SELECT state INTO unified_state
      FROM app.event
      WHERE id = occ.unified_event_id
      FOR UPDATE;

      SELECT count(*) INTO unified_count
      FROM app.event_participant
      WHERE event_id = occ.unified_event_id AND NOT dropped;
    END IF;

    IF occ.swiss_tournament_id IS NOT NULL THEN
      PERFORM id FROM app.swiss_tournament WHERE id = occ.swiss_tournament_id FOR UPDATE;
      SELECT count(*) INTO active_count
      FROM app.swiss_registration
      WHERE tournament_id = occ.swiss_tournament_id AND NOT dropped;

      IF greatest(active_count, unified_count) < occ.min_players THEN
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

        IF occ.unified_event_id IS NOT NULL AND unified_state = 'lobby' THEN
          PERFORM app.release_event_supply_reservations(occ.unified_event_id, NULL);
          PERFORM i.id
          FROM app.inventory_asset i
          WHERE EXISTS (
            SELECT 1 FROM app.hold_line hl
            WHERE hl.inventory_asset_id = i.id
              AND hl.hold_id IN (
                SELECT ep.entry_hold_id FROM app.event_participant ep
                WHERE ep.event_id = occ.unified_event_id AND ep.entry_hold_id IS NOT NULL
              )
          )
          ORDER BY i.id FOR UPDATE;

          UPDATE app.asset_hold
          SET state = 'released'
          WHERE state = 'held'
            AND id IN (
              SELECT ep.entry_hold_id FROM app.event_participant ep
              WHERE ep.event_id = occ.unified_event_id AND ep.entry_hold_id IS NOT NULL
            );

          UPDATE app.event_participant
          SET active_commitment = false
          WHERE event_id = occ.unified_event_id AND active_commitment;

          UPDATE app.event
          SET state = 'canceled', completed_at = coalesce(completed_at, now_ts)
          WHERE id = occ.unified_event_id AND state = 'lobby';
        END IF;

        UPDATE app.collection_scheduled_occurrence
        SET state = 'canceled'
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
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

        computed_rounds := least(greatest(ceil(log(2.0, greatest(active_count, unified_count)::numeric))::smallint, 1), 9);
        UPDATE app.swiss_tournament
        SET state = 'running',
            current_round = 1,
            total_rounds = computed_rounds
        WHERE id = occ.swiss_tournament_id;

        IF active_count >= occ.min_players THEN
          PERFORM app.generate_swiss_round_pairings(occ.swiss_tournament_id, 1::smallint);
        END IF;

        IF occ.unified_event_id IS NOT NULL AND unified_state = 'lobby' THEN
          PERFORM app.consume_event_supply_reservations(occ.unified_event_id);
          IF EXISTS (
            SELECT 1
            FROM app.event_participant ep
            JOIN app.asset_hold h ON h.id = ep.entry_hold_id
            WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND h.state = 'held'
          ) THEN
            PERFORM i.id
            FROM app.inventory_asset i
            WHERE EXISTS (
              SELECT 1 FROM app.hold_line hl
              WHERE hl.inventory_asset_id = i.id
                AND hl.hold_id IN (
                  SELECT ep.entry_hold_id FROM app.event_participant ep
                  WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND ep.entry_hold_id IS NOT NULL
                )
            )
            ORDER BY i.id FOR UPDATE;

            INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
            VALUES ('event_start', occ.unified_event_id::text, 'system_event_start_v1', NULL, now_ts, 'pending')
            RETURNING id INTO entry_op;

            FOR hold_rec IN
              SELECT ep.entry_hold_id
              FROM app.event_participant ep
              JOIN app.asset_hold h ON h.id = ep.entry_hold_id
              WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND h.state = 'held'
              ORDER BY ep.entry_hold_id
            LOOP
              UPDATE app.asset_hold SET state = 'consumed' WHERE id = hold_rec.entry_hold_id AND state = 'held';
              FOR line_rec IN
                SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = hold_rec.entry_hold_id ORDER BY inventory_asset_id
              LOOP
                INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
                VALUES (entry_op, line_rec.inventory_asset_id, 'debit', line_rec.quantity, 'event_start', occ.unified_event_id::text);
              END LOOP;
            END LOOP;

            UPDATE app.ledger_operation SET state = 'committed' WHERE id = entry_op;
          END IF;

          UPDATE app.event
          SET state = 'running',
              current_round = 1,
              started_at = coalesce(started_at, now_ts)
          WHERE id = occ.unified_event_id AND state = 'lobby';
        END IF;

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

      IF greatest(active_count, unified_count) < occ.min_players OR (lim_2hg AND mod(greatest(active_count, unified_count), 2) = 1) THEN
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

        IF occ.unified_event_id IS NOT NULL AND unified_state = 'lobby' THEN
          PERFORM app.release_event_supply_reservations(occ.unified_event_id, NULL);
          PERFORM i.id
          FROM app.inventory_asset i
          WHERE EXISTS (
            SELECT 1 FROM app.hold_line hl
            WHERE hl.inventory_asset_id = i.id
              AND hl.hold_id IN (
                SELECT ep.entry_hold_id FROM app.event_participant ep
                WHERE ep.event_id = occ.unified_event_id AND ep.entry_hold_id IS NOT NULL
              )
          )
          ORDER BY i.id FOR UPDATE;

          UPDATE app.asset_hold
          SET state = 'released'
          WHERE state = 'held'
            AND id IN (
              SELECT ep.entry_hold_id FROM app.event_participant ep
              WHERE ep.event_id = occ.unified_event_id AND ep.entry_hold_id IS NOT NULL
            );

          UPDATE app.event_participant
          SET active_commitment = false
          WHERE event_id = occ.unified_event_id AND active_commitment;

          UPDATE app.event
          SET state = 'canceled', completed_at = coalesce(completed_at, now_ts)
          WHERE id = occ.unified_event_id AND state = 'lobby';
        END IF;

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

        IF occ.unified_event_id IS NOT NULL AND unified_state = 'lobby' THEN
          PERFORM app.consume_event_supply_reservations(occ.unified_event_id);
          IF EXISTS (
            SELECT 1
            FROM app.event_participant ep
            JOIN app.asset_hold h ON h.id = ep.entry_hold_id
            WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND h.state = 'held'
          ) THEN
            PERFORM i.id
            FROM app.inventory_asset i
            WHERE EXISTS (
              SELECT 1 FROM app.hold_line hl
              WHERE hl.inventory_asset_id = i.id
                AND hl.hold_id IN (
                  SELECT ep.entry_hold_id FROM app.event_participant ep
                  WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND ep.entry_hold_id IS NOT NULL
                )
            )
            ORDER BY i.id FOR UPDATE;

            INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
            VALUES ('event_start', occ.unified_event_id::text, 'system_event_start_v1', NULL, now_ts, 'pending')
            RETURNING id INTO entry_op;

            FOR hold_rec IN
              SELECT ep.entry_hold_id
              FROM app.event_participant ep
              JOIN app.asset_hold h ON h.id = ep.entry_hold_id
              WHERE ep.event_id = occ.unified_event_id AND NOT ep.dropped AND h.state = 'held'
              ORDER BY ep.entry_hold_id
            LOOP
              UPDATE app.asset_hold SET state = 'consumed' WHERE id = hold_rec.entry_hold_id AND state = 'held';
              FOR line_rec IN
                SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = hold_rec.entry_hold_id ORDER BY inventory_asset_id
              LOOP
                INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
                VALUES (entry_op, line_rec.inventory_asset_id, 'debit', line_rec.quantity, 'event_start', occ.unified_event_id::text);
              END LOOP;
            END LOOP;

            UPDATE app.ledger_operation SET state = 'committed' WHERE id = entry_op;
          END IF;

          UPDATE app.event
          SET state = CASE WHEN lim_variant IN ('booster_draft', 'cube_draft') THEN 'drafting' ELSE 'deckbuilding' END,
              started_at = coalesce(started_at, now_ts)
          WHERE id = occ.unified_event_id AND state = 'lobby';
        END IF;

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
    unified_state := NULL;
    IF occ.unified_event_id IS NOT NULL THEN
      SELECT state INTO unified_state
      FROM app.event
      WHERE id = occ.unified_event_id
      FOR UPDATE;

      IF unified_state IN ('completed', 'canceled') THEN
        UPDATE app.event_participant
        SET active_commitment = false
        WHERE event_id = occ.unified_event_id AND active_commitment;

        UPDATE app.collection_scheduled_occurrence
        SET state = unified_state
        WHERE id = occ.id;

        IF occ.swiss_tournament_id IS NOT NULL THEN
          UPDATE app.swiss_tournament
          SET state = unified_state, completed_at = coalesce(completed_at, now_ts)
          WHERE id = occ.swiss_tournament_id AND state NOT IN ('completed', 'canceled');
        ELSIF occ.limited_event_id IS NOT NULL THEN
          UPDATE app.limited_event
          SET state = unified_state, completed_at = coalesce(completed_at, now_ts)
          WHERE id = occ.limited_event_id AND state NOT IN ('completed', 'canceled');
        END IF;

        IF unified_state = 'completed' THEN
          completed_count := completed_count + 1;
        ELSE
          canceled_count := canceled_count + 1;
        END IF;
        CONTINUE;
      END IF;
    END IF;

    IF occ.swiss_tournament_id IS NOT NULL THEN
      -- Only advance legacy Swiss brackets when players actually enrolled via swiss_registration.
      IF EXISTS (
        SELECT 1 FROM app.swiss_registration r
        WHERE r.tournament_id = occ.swiss_tournament_id AND NOT r.dropped
      ) THEN
        adv_res := app.advance_or_finalize_swiss_tournament(occ.swiss_tournament_id);
        IF adv_res->>'status' = 'advanced' THEN
          advanced_count := advanced_count + 1;
        ELSIF adv_res->>'status' = 'completed' THEN
          IF occ.unified_event_id IS NOT NULL THEN
            UPDATE app.event_participant
            SET active_commitment = false
            WHERE event_id = occ.unified_event_id AND active_commitment;

            UPDATE app.event SET state = 'completed', completed_at = coalesce(completed_at, now_ts)
            WHERE id = occ.unified_event_id AND state NOT IN ('completed', 'canceled');
          END IF;
          completed_count := completed_count + 1;
        END IF;
      END IF;
    ELSIF occ.limited_event_id IS NOT NULL THEN
      SELECT state INTO lim_state FROM app.limited_event WHERE id = occ.limited_event_id;
      IF lim_state IN ('completed', 'canceled') THEN
        UPDATE app.collection_scheduled_occurrence
        SET state = lim_state
        WHERE id = occ.id;
        IF occ.unified_event_id IS NOT NULL THEN
          UPDATE app.event_participant
          SET active_commitment = false
          WHERE event_id = occ.unified_event_id AND active_commitment;

          UPDATE app.event SET state = lim_state, completed_at = coalesce(completed_at, now_ts)
          WHERE id = occ.unified_event_id AND state NOT IN ('completed', 'canceled');
        END IF;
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

REVOKE ALL ON FUNCTION app.sweep_collection_event_lifecycle(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5. Expire non-scheduled unified event lobbies (`player` / `system_queue`);
--    `system_scheduled` launch-vs-cancel is owned solely by `sweep_collection_event_lifecycle`.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_unified_event_lifecycle() RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_event_id uuid;
  v_canceled integer := 0;
BEGIN
  FOR v_event_id IN
    SELECT id FROM app.event
    WHERE state = 'lobby'
      AND origin <> 'system_scheduled'
      AND lobby_expires_at IS NOT NULL
      AND lobby_expires_at <= clock_timestamp()
    ORDER BY lobby_expires_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    PERFORM app.release_event_supply_reservations(v_event_id, NULL);

    PERFORM i.id
    FROM app.inventory_asset i
    WHERE EXISTS (
      SELECT 1 FROM app.hold_line hl
      WHERE hl.inventory_asset_id = i.id
        AND hl.hold_id IN (
          SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
          UNION
          SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
          UNION
          SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
        )
    )
    ORDER BY i.id FOR UPDATE;

    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
        UNION
        SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
      );

    UPDATE app.event_prize_slot
    SET disposition = 'released',
        resolved_at = clock_timestamp()
    WHERE event_id = v_event_id AND disposition = 'pending';

    UPDATE app.event_participant
    SET active_commitment = false
    WHERE event_id = v_event_id AND active_commitment;

    UPDATE app.event
    SET state = 'canceled',
        completed_at = clock_timestamp()
    WHERE id = v_event_id;

    v_canceled := v_canceled + 1;
  END LOOP;

  RETURN v_canceled;
END $$;

REVOKE ALL ON FUNCTION app.sweep_unified_event_lifecycle()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 6. Self-healing calendar read RPC returning unified event links & self seat
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_collection_event_calendar(
  p_from timestamptz,
  p_until timestamptz
) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  now_ts timestamptz := clock_timestamp();
  default_week_start timestamptz := (date_trunc('week', now_ts AT TIME ZONE 'UTC') AT TIME ZONE 'UTC') - interval '1 day';
  window_from timestamptz := coalesce(p_from, default_week_start);
  window_until timestamptz := coalesce(p_until, greatest(window_from + interval '14 days', now_ts + interval '14 days'));
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF window_until < window_from OR window_until - window_from > interval '60 days' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('window', 'calendar window must be between 0 and 60 days'));
  END IF;

  -- Self-heal when pg_cron is absent (e.g. local dev): only write when needed.
  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE o.starts_at >= now_ts - interval '1 day'
      AND o.starts_at <= now_ts + interval '7 days'
  ) OR (
    window_until > now_ts + interval '7 days'
    AND window_until <= now_ts + interval '58 days'
    AND NOT EXISTS (
      SELECT 1 FROM app.collection_scheduled_occurrence o
      WHERE o.starts_at >= window_until - interval '7 days'
        AND o.starts_at <= window_until
    )
  ) THEN
    PERFORM app.materialize_collection_calendar_horizon(
      least(greatest(ceil(extract(epoch FROM (window_until - now_ts)) / 86400.0)::integer + 2, 14), 60)
    );
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE (o.state = 'scheduled' AND o.starts_at <= now_ts)
       OR (o.state = 'open' AND o.starts_at + interval '30 minutes' <= now_ts)
  ) OR EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.state = 'lobby'
      AND e.origin <> 'system_scheduled'
      AND e.lobby_expires_at IS NOT NULL
      AND e.lobby_expires_at <= now_ts
  ) THEN
    PERFORM app.sweep_collection_event_lifecycle(0);
    PERFORM app.sweep_unified_event_lifecycle();
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'flightLabel', o.flight_label,
    'commanderBracket', o.commander_bracket,
    'entryCoins', o.entry_coins::bigint,
    'burnCoins', o.burn_coins::bigint,
    'requiredProductKind', o.required_product_kind,
    'requiredProductQty', o.required_product_qty,
    'minPlayers', o.min_players,
    'maxPlayers', o.max_players,
    'trophyTitle', o.trophy_title,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'lobbyExpiresAt', CASE
      WHEN e.lobby_expires_at IS NOT NULL THEN to_char(e.lobby_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      ELSE to_char((o.starts_at + interval '30 minutes') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    END,
    'unifiedEventId', o.unified_event_id,
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'participantCount', coalesce((
      SELECT count(*)::integer FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND NOT ep.dropped
    ), 0),
    'myParticipantId', (
      SELECT ep.id FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND ep.account_id = actor AND NOT ep.dropped
      LIMIT 1
    ),
    'myOwnedPacks', coalesce((
      SELECT greatest(
        ia.owned_quantity - coalesce((
          SELECT sum(hl.quantity)
          FROM app.hold_line hl
          JOIN app.asset_hold ah ON ah.id = hl.hold_id
          WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
        ), 0),
        0
      )::integer
      FROM app.asset_owner ao
      JOIN app.asset_definition ad
        ON ad.kind = 'sealed_product'
       AND ad.sealed_product_id = e.required_sealed_product_id
      JOIN app.inventory_asset ia
        ON ia.owner_id = ao.id
       AND ia.asset_definition_id = ad.id
      WHERE ao.account_id = actor
        AND ao.state = 'active'
        AND e.required_sealed_product_id IS NOT NULL
      LIMIT 1
    ), 0),
    'state', CASE
      WHEN e.state = 'lobby' THEN 'open'
      WHEN e.state IN ('drafting', 'deckbuilding', 'running') THEN 'running'
      WHEN e.state IN ('completed', 'canceled') THEN e.state
      ELSE o.state
    END
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  LEFT JOIN app.event e ON e.id = o.unified_event_id
  WHERE o.starts_at >= window_from
    AND o.starts_at <= window_until;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 7. Update background reconciler cron to use 0-minute lead (exact starts_at + 30m)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  PERFORM app.materialize_collection_calendar_horizon(14);
  PERFORM app.sweep_prediction_maintenance(50);
  PERFORM app.sweep_collection_event_lifecycle(0);
  PERFORM app.sweep_unified_event_lifecycle();
  PERFORM app.sweep_expired_supply_reservations();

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
