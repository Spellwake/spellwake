-- When a scheduled event lobby clock reaches 0, kick any unready human
-- participants (releasing their entry holds and supply reservations) before
-- checking min_players and auto-starting the event with all ready players.

BEGIN;

CREATE OR REPLACE FUNCTION app.kick_unready_event_participants(
  p_event_id uuid,
  p_swiss_tournament_id uuid DEFAULT NULL,
  p_limited_event_id uuid DEFAULT NULL
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_unready_accounts uuid[];
  v_unready_holds uuid[];
  v_acc uuid;
  v_kicked integer := 0;
BEGIN
  SELECT
    coalesce(array_agg(ep.account_id) FILTER (WHERE ep.account_id IS NOT NULL), ARRAY[]::uuid[]),
    coalesce(array_agg(ep.entry_hold_id) FILTER (WHERE ep.entry_hold_id IS NOT NULL), ARRAY[]::uuid[])
  INTO v_unready_accounts, v_unready_holds
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id
    AND ep.controller_kind = 'human'
    AND NOT ep.is_ready
    AND NOT ep.dropped;

  IF coalesce(array_length(v_unready_accounts, 1), 0) = 0
     AND coalesce(array_length(v_unready_holds, 1), 0) = 0 THEN
    RETURN 0;
  END IF;

  FOREACH v_acc IN ARRAY v_unready_accounts LOOP
    PERFORM app.release_event_supply_reservations(p_event_id, v_acc);
  END LOOP;

  IF coalesce(array_length(v_unready_holds, 1), 0) > 0 THEN
    PERFORM i.id
    FROM app.inventory_asset i
    WHERE EXISTS (
      SELECT 1 FROM app.hold_line hl
      WHERE hl.inventory_asset_id = i.id
        AND hl.hold_id = ANY(v_unready_holds)
    )
    ORDER BY i.id FOR UPDATE;

    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id = ANY(v_unready_holds);
  END IF;

  IF p_swiss_tournament_id IS NOT NULL AND coalesce(array_length(v_unready_accounts, 1), 0) > 0 THEN
    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id IN (
        SELECT r.entry_hold_id FROM app.swiss_registration r
        WHERE r.tournament_id = p_swiss_tournament_id
          AND r.account_id = ANY(v_unready_accounts)
          AND r.entry_hold_id IS NOT NULL
      );

    UPDATE app.swiss_registration
    SET dropped = true
    WHERE tournament_id = p_swiss_tournament_id
      AND account_id = ANY(v_unready_accounts)
      AND NOT dropped;
  END IF;

  IF p_limited_event_id IS NOT NULL AND coalesce(array_length(v_unready_accounts, 1), 0) > 0 THEN
    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id IN (
        SELECT e.entry_hold_id FROM app.limited_enrollment e
        WHERE e.event_id = p_limited_event_id
          AND e.account_id = ANY(v_unready_accounts)
          AND e.entry_hold_id IS NOT NULL
      );

    UPDATE app.limited_enrollment
    SET dropped = true
    WHERE event_id = p_limited_event_id
      AND account_id = ANY(v_unready_accounts)
      AND NOT dropped;
  END IF;

  DELETE FROM app.event_participant ep
  WHERE ep.event_id = p_event_id
    AND ep.controller_kind = 'human'
    AND NOT ep.is_ready
    AND NOT ep.dropped;

  GET DIAGNOSTICS v_kicked = ROW_COUNT;
  RETURN v_kicked;
END $$;

REVOKE ALL ON FUNCTION app.kick_unready_event_participants(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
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
        entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
        total_rounds, max_players, commander_bracket, starts_at, state
      ) VALUES (
        left(occ.title, 128),
        fmt_id,
        'collection',
        CASE WHEN occ.max_players <= 8 THEN 'eight_player_pod' ELSE 'open_swiss' END,
        occ.entry_coins,
        occ.burn_coins,
        occ.house_bonus_coins,
        occ.house_bonus_max_players,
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
          system_house_bonus_coins, system_house_bonus_max_players,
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
          occ.house_bonus_coins, occ.house_bonus_max_players,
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
        entry_coins, entry_pack_count, required_product_kind, burn_coins,
        house_bonus_coins, house_bonus_max_players, state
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
        occ.house_bonus_coins,
        occ.house_bonus_max_players,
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
          system_house_bonus_coins, system_house_bonus_max_players,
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
          occ.house_bonus_coins, occ.house_bonus_max_players,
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
      SELECT state INTO unified_state
      FROM app.event
      WHERE id = occ.unified_event_id
      FOR UPDATE;

      IF unified_state = 'lobby' THEN
        PERFORM app.kick_unready_event_participants(occ.unified_event_id, occ.swiss_tournament_id, occ.limited_event_id);
      END IF;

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

      IF unified_state = 'lobby' THEN
        PERFORM app.kick_unready_event_participants(occ.unified_event_id, occ.swiss_tournament_id, occ.limited_event_id);
      END IF;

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

COMMIT;
