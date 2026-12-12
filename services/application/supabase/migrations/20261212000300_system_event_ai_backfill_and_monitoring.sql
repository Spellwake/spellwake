-- System-Hosted Events: Minimum-Seat Advanced AI Auto-Fill, Timer-Expiry Boot & Backfill,
-- and Daily Ops Email Monitoring.
--
-- Rules enforced atomically in Postgres:
--   1. Only applies to system-hosted scheduled events (`app.collection_scheduled_occurrence` /
--      `origin = 'system_scheduled'`). Never touches player-hosted lobbies.
--   2. When the lobby timer reaches 0 (`starts_at + 30 minutes`), FIRST kick any unready
--      human participants (releasing their entry holds and supply reservations).
--   3. If 0 ready humans remain (either nobody signed up, or every entrant was unready and
--      booted): DO NOT spin up AI bots. Cancel the event and mark `canceled_zero_humans = true`.
--   4. If >= 1 ready human remains and the ready count is below `min_players` (including the
--      case where booting unready humans dropped a lobby below `min_players`, e.g. 10 joined,
--      4 unready booted -> 6 ready, min 8 -> add 2 Advanced AI bots):
--      fill ONLY up to `min_players` (or next even count for 2HG — NEVER up to `max_players` /
--      128-seat cap!) using system-funded Advanced AI bots (`ai_tier = 'advanced'`,
--      `is_system_ai_fill = true`, zero host quota debit, uncapped) and start immediately!
--   5. Record exact telemetry on `app.collection_scheduled_occurrence` and expose every
--      AI-backfilled occurrence plus failed-zero-human vs organic vs AI-filled counts in
--      `app.read_event_attendance_report(p_days)` for the Daily Pulse ops email.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Schema Extensions for System-Funded Advanced AI Backfill & Telemetry
-- ---------------------------------------------------------------------------
ALTER TABLE app.event_participant
  ADD COLUMN IF NOT EXISTS is_system_ai_fill boolean NOT NULL DEFAULT false;

DO $$
DECLARE
  c_name text;
BEGIN
  FOR c_name IN
    SELECT conname
    FROM pg_catalog.pg_constraint
    WHERE conrelid = 'app.event_participant'::regclass
      AND contype = 'c'
      AND pg_catalog.pg_get_constraintdef(oid) ILIKE '%sponsor_account_id%'
  LOOP
    EXECUTE format('ALTER TABLE app.event_participant DROP CONSTRAINT %I', c_name);
  END LOOP;
END $$;

ALTER TABLE app.event_participant
  DROP CONSTRAINT IF EXISTS event_participant_controller_check_v2;

ALTER TABLE app.event_participant
  ADD CONSTRAINT event_participant_controller_check_v2
  CHECK (
    (controller_kind = 'human' AND account_id IS NOT NULL AND ai_tier IS NULL AND NOT is_system_ai_fill)
    OR (controller_kind = 'ai' AND account_id IS NULL AND NOT is_system_ai_fill AND sponsor_account_id IS NOT NULL AND ai_tier IS NOT NULL)
    OR (controller_kind = 'ai' AND account_id IS NULL AND is_system_ai_fill AND sponsor_account_id IS NULL AND ai_tier = 'advanced')
  );

ALTER TABLE app.swiss_registration
  ADD COLUMN IF NOT EXISTS controller_kind text NOT NULL DEFAULT 'human'
    CHECK (controller_kind IN ('human', 'ai')),
  ADD COLUMN IF NOT EXISTS ai_tier text
    CHECK (ai_tier IS NULL OR ai_tier IN ('normal', 'advanced')),
  ADD COLUMN IF NOT EXISTS is_system_ai_fill boolean NOT NULL DEFAULT false;

ALTER TABLE app.swiss_registration
  ALTER COLUMN account_id DROP NOT NULL,
  ALTER COLUMN deck_revision_id DROP NOT NULL;

ALTER TABLE app.swiss_registration
  DROP CONSTRAINT IF EXISTS swiss_registration_controller_check_v1;

ALTER TABLE app.swiss_registration
  ADD CONSTRAINT swiss_registration_controller_check_v1
  CHECK (
    (controller_kind = 'human' AND account_id IS NOT NULL AND deck_revision_id IS NOT NULL AND ai_tier IS NULL AND NOT is_system_ai_fill)
    OR (controller_kind = 'ai' AND account_id IS NULL AND is_system_ai_fill AND ai_tier = 'advanced')
  );

ALTER TABLE app.limited_enrollment
  ADD COLUMN IF NOT EXISTS ai_tier text
    CHECK (ai_tier IS NULL OR ai_tier IN ('normal', 'advanced')),
  ADD COLUMN IF NOT EXISTS is_system_ai_fill boolean NOT NULL DEFAULT false;

ALTER TABLE app.collection_scheduled_occurrence
  ADD COLUMN IF NOT EXISTS system_ai_fill_count smallint NOT NULL DEFAULT 0
    CHECK (system_ai_fill_count >= 0),
  ADD COLUMN IF NOT EXISTS human_entrants_at_start smallint NOT NULL DEFAULT 0
    CHECK (human_entrants_at_start >= 0),
  ADD COLUMN IF NOT EXISTS unready_kicked_count smallint NOT NULL DEFAULT 0
    CHECK (unready_kicked_count >= 0),
  ADD COLUMN IF NOT EXISTS canceled_zero_humans boolean NOT NULL DEFAULT false;

-- ---------------------------------------------------------------------------
-- 2. System-Funded Advanced AI Minimum-Seat Backfill Helper
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.backfill_system_event_advanced_ai(
  p_unified_event_id uuid,
  p_swiss_tournament_id uuid,
  p_limited_event_id uuid,
  p_min_seats integer,
  p_is_two_headed_giant boolean DEFAULT false
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_target_min integer := greatest(coalesce(p_min_seats, 2), 2);
  v_ready_humans integer := 0;
  v_existing_total integer := 0;
  v_needed integer := 0;
  v_i integer;
  v_next_seat smallint;
  v_lim_seat smallint;
  v_default_deck_rev uuid;
  v_format_id uuid;
  v_added integer := 0;
BEGIN
  IF p_is_two_headed_giant AND mod(v_target_min, 2) = 1 THEN
    v_target_min := v_target_min + 1;
  END IF;

  -- Count ready humans across ALL linked authoritative domains (unified lobby + Swiss + Limited)
  -- so humans registered via register_swiss_tournament or enroll_limited_event are never missed.
  IF p_unified_event_id IS NOT NULL THEN
    SELECT greatest(v_ready_humans, count(*) FILTER (WHERE controller_kind = 'human' AND is_ready AND NOT dropped)),
           greatest(v_existing_total, count(*) FILTER (WHERE NOT dropped))
    INTO v_ready_humans, v_existing_total
    FROM app.event_participant
    WHERE event_id = p_unified_event_id;
  END IF;
  IF p_swiss_tournament_id IS NOT NULL THEN
    SELECT greatest(v_ready_humans, count(*) FILTER (WHERE controller_kind = 'human' AND NOT dropped)),
           greatest(v_existing_total, count(*) FILTER (WHERE NOT dropped))
    INTO v_ready_humans, v_existing_total
    FROM app.swiss_registration
    WHERE tournament_id = p_swiss_tournament_id;
  END IF;
  IF p_limited_event_id IS NOT NULL THEN
    SELECT greatest(v_ready_humans, count(*) FILTER (WHERE controller_kind = 'human' AND NOT dropped)),
           greatest(v_existing_total, count(*) FILTER (WHERE NOT dropped))
    INTO v_ready_humans, v_existing_total
    FROM app.limited_enrollment
    WHERE event_id = p_limited_event_id;
  END IF;

  -- Strictly NEVER spin up AI bots when 0 ready humans are present.
  IF v_ready_humans < 1 THEN
    RETURN 0;
  END IF;

  -- For 2HG with an odd number of players above minimum, add 1 bot to make teams even.
  IF p_is_two_headed_giant AND v_existing_total >= v_target_min AND mod(v_existing_total, 2) = 1 THEN
    v_needed := 1;
  ELSE
    v_needed := greatest(v_target_min - v_existing_total, 0);
  END IF;

  IF v_needed <= 0 THEN
    RETURN 0;
  END IF;

  -- Pick a valid system-pool deck revision for Constructed Swiss/Unified AI backfill if available.
  IF p_swiss_tournament_id IS NOT NULL THEN
    SELECT format_id INTO v_format_id FROM app.swiss_tournament WHERE id = p_swiss_tournament_id;
  ELSIF p_unified_event_id IS NOT NULL THEN
    SELECT format_id INTO v_format_id
    FROM app.event
    WHERE id = p_unified_event_id AND card_source = 'constructed';
  END IF;
  IF v_format_id IS NOT NULL THEN
    SELECT dr.id INTO v_default_deck_rev
    FROM app.deck d
    JOIN app.deck_revision dr ON dr.deck_id = d.id AND dr.sealed_at IS NOT NULL
    WHERE d.source_kind = 'system_pool'
      AND d.format_id = v_format_id
    ORDER BY dr.created_at DESC
    LIMIT 1;
  END IF;

  FOR v_i IN 1..v_needed LOOP
    IF p_unified_event_id IS NOT NULL THEN
      SELECT coalesce(max(ep.seat_index), -1) + 1 INTO v_next_seat
      FROM app.event_participant ep
      WHERE ep.event_id = p_unified_event_id;

      INSERT INTO app.event_participant (
        event_id, seat_index, pod_index, account_id, controller_kind,
        sponsor_account_id, ai_tier, is_system_ai_fill,
        deck_revision_id, is_ready, active_commitment
      ) VALUES (
        p_unified_event_id, v_next_seat, 0, NULL, 'ai',
        NULL, 'advanced', true,
        v_default_deck_rev, true, false
      );
    END IF;

    IF p_swiss_tournament_id IS NOT NULL THEN
      INSERT INTO app.swiss_registration (
        tournament_id, account_id, deck_revision_id,
        controller_kind, ai_tier, is_system_ai_fill
      ) VALUES (
        p_swiss_tournament_id, NULL, v_default_deck_rev,
        'ai', 'advanced', true
      );
    END IF;

    IF p_limited_event_id IS NOT NULL THEN
      SELECT gs.s::smallint INTO v_lim_seat
      FROM generate_series(0, 127) AS gs(s)
      WHERE NOT EXISTS (
        SELECT 1 FROM app.limited_enrollment le
        WHERE le.event_id = p_limited_event_id
          AND le.seat_index = gs.s
          AND NOT le.dropped
      )
      ORDER BY gs.s ASC
      LIMIT 1;

      IF v_lim_seat IS NOT NULL AND v_lim_seat <= 7 THEN
        INSERT INTO app.limited_enrollment (
          event_id, seat_index, account_id, controller_kind,
          ai_tier, is_system_ai_fill
        ) VALUES (
          p_limited_event_id, v_lim_seat, NULL, 'ai',
          'advanced', true
        );
      END IF;
    END IF;

    v_added := v_added + 1;
  END LOOP;

  RETURN v_added;
END $$;

REVOKE ALL ON FUNCTION app.backfill_system_event_advanced_ai(uuid, uuid, uuid, integer, boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.backfill_system_event_advanced_ai(uuid, uuid, uuid, integer, boolean)
  TO postgres;

-- ---------------------------------------------------------------------------
-- 3. Update `app.sweep_collection_event_lifecycle` with Boot + Minimum AI Fill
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
  ready_human_count integer;
  kicked_unready integer;
  ai_filled integer;
  unified_state text;
  computed_rounds smallint;
  entry_op uuid;
  hold_rec record;
  line_rec record;
  adv_res jsonb;
  lim_state text;
  opened_count integer := 0;
  started_count integer := 0;
  started_with_ai_count integer := 0;
  total_ai_bots_filled integer := 0;
  canceled_count integer := 0;
  advanced_count integer := 0;
  completed_count integer := 0;
BEGIN
  -- -------------------------------------------------------------------------
  -- Stage 0: Expire stale scheduled occurrences whose 30-minute open window passed
  -- -------------------------------------------------------------------------
  IF lead_mins = 0 THEN
    UPDATE app.collection_scheduled_occurrence
    SET state = 'canceled',
        canceled_zero_humans = true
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
  -- Stage 2: At timer 0 -> boot unready humans -> if >= 1 ready human, fill
  -- ONLY up to `min_players` with System Advanced AI bots & start immediately!
  -- If 0 ready humans remain, cancel cleanly with `canceled_zero_humans = true`.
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
    ready_human_count := 0;
    kicked_unready := 0;
    ai_filled := 0;
    unified_state := NULL;

    IF occ.unified_event_id IS NOT NULL THEN
      SELECT state INTO unified_state
      FROM app.event
      WHERE id = occ.unified_event_id
      FOR UPDATE;

      IF unified_state = 'lobby' THEN
        kicked_unready := app.kick_unready_event_participants(
          occ.unified_event_id,
          occ.swiss_tournament_id,
          occ.limited_event_id
        );
      END IF;

      SELECT count(*) FILTER (WHERE NOT dropped),
             count(*) FILTER (WHERE controller_kind = 'human' AND NOT dropped)
      INTO unified_count, ready_human_count
      FROM app.event_participant
      WHERE event_id = occ.unified_event_id;
    END IF;

    IF occ.swiss_tournament_id IS NOT NULL THEN
      PERFORM id FROM app.swiss_tournament WHERE id = occ.swiss_tournament_id FOR UPDATE;
      SELECT count(*) INTO active_count
      FROM app.swiss_registration
      WHERE tournament_id = occ.swiss_tournament_id AND NOT dropped;

      SELECT greatest(
               ready_human_count,
               (SELECT count(*) FROM app.swiss_registration
                WHERE tournament_id = occ.swiss_tournament_id
                  AND controller_kind = 'human'
                  AND NOT dropped)
             )
      INTO ready_human_count;

      -- 0 ready humans -> cancel cleanly, NEVER fill an empty event with AI bots.
      IF ready_human_count < 1 THEN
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
        SET state = 'canceled',
            human_entrants_at_start = 0,
            system_ai_fill_count = 0,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = true
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
        -- Mirror ready unified human entrants into swiss_registration so Swiss pairings,
        -- standings, and finalization payouts include every human who joined via join_event_lobby.
        IF occ.unified_event_id IS NOT NULL THEN
          INSERT INTO app.swiss_registration (
            tournament_id, account_id, deck_revision_id,
            controller_kind, ai_tier, is_system_ai_fill
          )
          SELECT
            occ.swiss_tournament_id, ep.account_id, ep.deck_revision_id,
            'human', NULL, false
          FROM app.event_participant ep
          WHERE ep.event_id = occ.unified_event_id
            AND ep.controller_kind = 'human'
            AND ep.account_id IS NOT NULL
            AND ep.deck_revision_id IS NOT NULL
            AND NOT ep.dropped
            AND NOT EXISTS (
              SELECT 1 FROM app.swiss_registration sr
              WHERE sr.tournament_id = occ.swiss_tournament_id
                AND sr.account_id = ep.account_id
                AND NOT sr.dropped
            );
          SELECT count(*) INTO active_count
          FROM app.swiss_registration
          WHERE tournament_id = occ.swiss_tournament_id AND NOT dropped;
        END IF;

        -- >= 1 ready human: backfill ONLY up to min_players with System Advanced AI bots.
        IF greatest(active_count, unified_count) < occ.min_players THEN
          ai_filled := app.backfill_system_event_advanced_ai(
            occ.unified_event_id,
            occ.swiss_tournament_id,
            NULL,
            occ.min_players,
            false
          );
          SELECT count(*) INTO active_count
          FROM app.swiss_registration
          WHERE tournament_id = occ.swiss_tournament_id AND NOT dropped;
          IF occ.unified_event_id IS NOT NULL THEN
            SELECT count(*) INTO unified_count
            FROM app.event_participant
            WHERE event_id = occ.unified_event_id AND NOT dropped;
          END IF;
        END IF;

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
        SET state = 'running',
            human_entrants_at_start = ready_human_count::smallint,
            system_ai_fill_count = ai_filled::smallint,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = false
        WHERE id = occ.id;

        started_count := started_count + 1;
        IF ai_filled > 0 THEN
          started_with_ai_count := started_with_ai_count + 1;
          total_ai_bots_filled := total_ai_bots_filled + ai_filled;
        END IF;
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

      SELECT greatest(
               ready_human_count,
               (SELECT count(*) FROM app.limited_enrollment
                WHERE event_id = occ.limited_event_id
                  AND controller_kind = 'human'
                  AND NOT dropped)
             )
      INTO ready_human_count;

      -- 0 ready humans -> cancel cleanly, NEVER fill an empty limited event with AI bots.
      IF ready_human_count < 1 THEN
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
        SET state = 'canceled',
            human_entrants_at_start = 0,
            system_ai_fill_count = 0,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = true
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
        -- Mirror ready unified human entrants into limited_enrollment (up to 8-seat pod cap)
        -- so legacy limited_enrollment rosters & pairings include humans who joined via join_event_lobby.
        IF occ.unified_event_id IS NOT NULL THEN
          INSERT INTO app.limited_enrollment (
            event_id, seat_index, account_id, controller_kind,
            ai_tier, is_system_ai_fill
          )
          SELECT
            occ.limited_event_id,
            free_seats.seat_idx,
            missing_humans.account_id,
            'human',
            NULL,
            false
          FROM (
            SELECT ep.account_id, row_number() OVER (ORDER BY ep.seat_index ASC, ep.id ASC) AS rn
            FROM app.event_participant ep
            WHERE ep.event_id = occ.unified_event_id
              AND ep.controller_kind = 'human'
              AND ep.account_id IS NOT NULL
              AND ep.is_ready
              AND NOT ep.dropped
              AND NOT EXISTS (
                SELECT 1 FROM app.limited_enrollment le
                WHERE le.event_id = occ.limited_event_id
                  AND le.account_id = ep.account_id
                  AND NOT le.dropped
              )
          ) missing_humans
          JOIN (
            SELECT gs.s::smallint AS seat_idx, row_number() OVER (ORDER BY gs.s ASC) AS rn
            FROM generate_series(0, 7) AS gs(s)
            WHERE NOT EXISTS (
              SELECT 1 FROM app.limited_enrollment le
              WHERE le.event_id = occ.limited_event_id
                AND le.seat_index = gs.s
                AND NOT le.dropped
            )
          ) free_seats ON free_seats.rn = missing_humans.rn;

          SELECT count(*) INTO active_count
          FROM app.limited_enrollment
          WHERE event_id = occ.limited_event_id AND NOT dropped;
        END IF;

        -- >= 1 ready human: backfill ONLY up to min_players (or even count for 2HG) with Advanced AI.
        IF greatest(active_count, unified_count) < occ.min_players
           OR (lim_2hg AND mod(greatest(active_count, unified_count), 2) = 1) THEN
          ai_filled := app.backfill_system_event_advanced_ai(
            occ.unified_event_id,
            NULL,
            occ.limited_event_id,
            occ.min_players,
            lim_2hg
          );
          SELECT count(*) INTO active_count
          FROM app.limited_enrollment
          WHERE event_id = occ.limited_event_id AND NOT dropped;
          IF occ.unified_event_id IS NOT NULL THEN
            SELECT count(*) INTO unified_count
            FROM app.event_participant
            WHERE event_id = occ.unified_event_id AND NOT dropped;
          END IF;
        END IF;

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
        SET state = 'running',
            human_entrants_at_start = ready_human_count::smallint,
            system_ai_fill_count = ai_filled::smallint,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = false
        WHERE id = occ.id;

        started_count := started_count + 1;
        IF ai_filled > 0 THEN
          started_with_ai_count := started_with_ai_count + 1;
          total_ai_bots_filled := total_ai_bots_filled + ai_filled;
        END IF;
      END IF;

    ELSIF occ.unified_event_id IS NOT NULL THEN
      -- Unified-only scheduled occurrence (no legacy swiss_tournament / limited_event mirror).
      IF ready_human_count < 1 THEN
        IF unified_state = 'lobby' THEN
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
        SET state = 'canceled',
            human_entrants_at_start = 0,
            system_ai_fill_count = 0,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = true
        WHERE id = occ.id;
        canceled_count := canceled_count + 1;
      ELSE
        SELECT card_source INTO ev_card_source FROM app.event WHERE id = occ.unified_event_id;
        lim_2hg := (occ.event_kind = 'quarterly_prerelease_two_headed_giant');

        IF unified_count < occ.min_players OR (lim_2hg AND mod(unified_count, 2) = 1) THEN
          ai_filled := app.backfill_system_event_advanced_ai(
            occ.unified_event_id,
            NULL,
            NULL,
            occ.min_players,
            lim_2hg
          );
          SELECT count(*) INTO unified_count
          FROM app.event_participant
          WHERE event_id = occ.unified_event_id AND NOT dropped;
        END IF;

        IF unified_state = 'lobby' THEN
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
          SET state = CASE
                WHEN ev_card_source IN ('booster_draft', 'cube_draft') THEN 'drafting'
                WHEN ev_card_source IN ('sealed_deck', 'prerelease_sealed', 'cube_sealed') THEN 'deckbuilding'
                ELSE 'running'
              END,
              current_round = CASE WHEN ev_card_source = 'constructed' THEN 1 ELSE current_round END,
              started_at = coalesce(started_at, now_ts)
          WHERE id = occ.unified_event_id AND state = 'lobby';
        END IF;

        UPDATE app.collection_scheduled_occurrence
        SET state = 'running',
            human_entrants_at_start = ready_human_count::smallint,
            system_ai_fill_count = ai_filled::smallint,
            unready_kicked_count = kicked_unready::smallint,
            canceled_zero_humans = false
        WHERE id = occ.id;

        started_count := started_count + 1;
        IF ai_filled > 0 THEN
          started_with_ai_count := started_with_ai_count + 1;
          total_ai_bots_filled := total_ai_bots_filled + ai_filled;
        END IF;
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
    'startedWithAiFill', started_with_ai_count,
    'totalSystemAiBotsFilled', total_ai_bots_filled,
    'canceled', canceled_count,
    'advanced', advanced_count,
    'completed', completed_count
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_collection_event_lifecycle(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Update `app.read_event_attendance_report` with Zero-Human Failures &
--    Per-Event System Advanced AI Backfill Telemetry for Daily Pulse Email
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_event_attendance_report(p_days integer DEFAULT 7)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $$
DECLARE
  v_days integer := greatest(1, least(coalesce(p_days, 7), 90));
  v_since timestamptz := clock_timestamp() - make_interval(days => v_days);
  v_now timestamptz := clock_timestamp();
  v_summary jsonb;
  v_by_slot jsonb;
  v_unfired_slots jsonb;
  v_by_format jsonb;
  v_ai_filled_events jsonb;
BEGIN
  WITH window_occ AS (
    SELECT
      o.id,
      coalesce(s.slot_key, split_part(o.idempotency_key, ':', 1)) AS slot_key,
      o.title,
      o.format_key,
      coalesce(o.flight_label, '') AS flight_label,
      o.starts_at,
      o.min_players,
      o.state AS occ_state,
      o.system_ai_fill_count,
      o.human_entrants_at_start,
      o.unready_kicked_count,
      o.canceled_zero_humans,
      e.id AS event_id,
      e.state AS event_state,
      greatest(
        o.human_entrants_at_start::integer,
        coalesce((
          SELECT count(*)::integer
          FROM app.event_participant ep
          WHERE ep.event_id = e.id
            AND ep.controller_kind = 'human'
            AND NOT ep.dropped
        ), 0)
      ) AS human_players,
      greatest(
        o.system_ai_fill_count::integer,
        coalesce((
          SELECT count(*)::integer
          FROM app.event_participant ep
          WHERE ep.event_id = e.id
            AND ep.controller_kind = 'ai'
            AND ep.is_system_ai_fill
            AND NOT ep.dropped
        ), 0)
      ) AS ai_bots_filled
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.collection_event_schedule s ON s.id = o.schedule_id
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  unique_humans AS (
    SELECT count(DISTINCT ep.account_id)::integer AS cnt
    FROM window_occ w
    JOIN app.event_participant ep ON ep.event_id = w.event_id
    WHERE ep.controller_kind = 'human'
      AND NOT ep.dropped
      AND ep.account_id IS NOT NULL
  )
  SELECT jsonb_build_object(
    'totalOccurrences', count(*)::integer,
    'firedCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
    )::integer,
    'firedOrganicCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
        AND ai_bots_filled = 0
    )::integer,
    'firedWithAiFillCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
        AND ai_bots_filled > 0
    )::integer,
    'totalSystemAiBotsFilled', coalesce(sum(ai_bots_filled), 0)::integer,
    'totalUnreadyKicked', coalesce(sum(unready_kicked_count), 0)::integer,
    'canceledCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) = 'canceled'
    )::integer,
    'failedZeroHumansCount', count(*) FILTER (
      WHERE coalesce(event_state, occ_state) = 'canceled'
        AND (canceled_zero_humans OR human_players = 0)
    )::integer,
    'totalHumanEntrants', coalesce(sum(human_players), 0)::integer,
    'uniqueHumanAccounts', (SELECT cnt FROM unique_humans),
    'avgPlayersPerFired', coalesce(
      round(
        avg(human_players) FILTER (
          WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
        ),
        2
      ),
      0
    )
  )
  INTO v_summary
  FROM window_occ;

  -- Every individual event that required System Advanced AI backfill in this window.
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'occurrenceId', o.id,
    'slotKey', coalesce(s.slot_key, split_part(o.idempotency_key, ':', 1)),
    'title', o.title,
    'formatKey', o.format_key,
    'timeEt', to_char(o.starts_at AT TIME ZONE 'America/New_York', 'Dy FMHH12:MI AM') || ' ET',
    'startsAt', o.starts_at,
    'minSeats', o.min_players,
    'humanEntrants', greatest(
      o.human_entrants_at_start::integer,
      coalesce((
        SELECT count(*)::integer FROM app.event_participant ep
        WHERE ep.event_id = e.id AND ep.controller_kind = 'human' AND NOT ep.dropped
      ), 0)
    ),
    'aiBotsFilled', greatest(
      o.system_ai_fill_count::integer,
      coalesce((
        SELECT count(*)::integer FROM app.event_participant ep
        WHERE ep.event_id = e.id AND ep.controller_kind = 'ai' AND ep.is_system_ai_fill AND NOT ep.dropped
      ), 0)
    ),
    'unreadyKicked', o.unready_kicked_count::integer
  ) ORDER BY o.starts_at DESC, o.id DESC), '[]'::jsonb)
  INTO v_ai_filled_events
  FROM app.collection_scheduled_occurrence o
  LEFT JOIN app.collection_event_schedule s ON s.id = o.schedule_id
  LEFT JOIN app.event e
    ON e.id = o.unified_event_id
    OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
  WHERE o.starts_at >= v_since
    AND o.starts_at <= v_now
    AND (
      o.system_ai_fill_count > 0
      OR EXISTS (
        SELECT 1 FROM app.event_participant ep
        WHERE ep.event_id = e.id
          AND ep.controller_kind = 'ai'
          AND ep.is_system_ai_fill
          AND NOT ep.dropped
      )
    );

  WITH window_occ AS (
    SELECT
      coalesce(s.slot_key, split_part(o.idempotency_key, ':', 1)) AS slot_key,
      o.title,
      o.format_key,
      o.starts_at,
      o.state AS occ_state,
      o.system_ai_fill_count,
      e.state AS event_state,
      greatest(
        o.human_entrants_at_start::integer,
        coalesce((
          SELECT count(*)::integer
          FROM app.event_participant ep
          WHERE ep.event_id = e.id
            AND ep.controller_kind = 'human'
            AND NOT ep.dropped
        ), 0)
      ) AS human_players
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.collection_event_schedule s ON s.id = o.schedule_id
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  grouped AS (
    SELECT
      slot_key,
      max(title) AS title,
      max(format_key) AS format_key,
      to_char(max(starts_at) AT TIME ZONE 'America/New_York', 'Dy FMHH12:MI AM') || ' ET' AS time_et,
      count(*)::integer AS occurrences,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
      )::integer AS fired,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) = 'canceled'
      )::integer AS canceled,
      coalesce(sum(system_ai_fill_count), 0)::integer AS ai_bots_filled,
      coalesce(sum(human_players), 0)::integer AS total_players,
      coalesce(round(avg(human_players), 2), 0) AS avg_players,
      coalesce(max(human_players), 0)::integer AS max_players
    FROM window_occ
    GROUP BY slot_key
    ORDER BY total_players DESC, fired DESC, slot_key ASC
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'slotKey', slot_key,
    'title', title,
    'formatKey', format_key,
    'timeEt', time_et,
    'occurrences', occurrences,
    'fired', fired,
    'canceled', canceled,
    'aiBotsFilled', ai_bots_filled,
    'totalPlayers', total_players,
    'avgPlayers', avg_players,
    'maxPlayers', max_players
  )), '[]'::jsonb)
  INTO v_by_slot
  FROM grouped;

  SELECT coalesce(jsonb_agg(slot_row ORDER BY (slot_row->>'canceled')::integer DESC, (slot_row->>'totalPlayers')::integer ASC, slot_row->>'slotKey' ASC), '[]'::jsonb)
  INTO v_unfired_slots
  FROM jsonb_array_elements(coalesce(v_by_slot, '[]'::jsonb)) AS slot_row
  WHERE (slot_row->>'fired')::integer = 0
     OR (slot_row->>'canceled')::integer > 0;

  WITH window_occ AS (
    SELECT
      o.format_key,
      o.state AS occ_state,
      o.system_ai_fill_count,
      e.state AS event_state,
      greatest(
        o.human_entrants_at_start::integer,
        coalesce((
          SELECT count(*)::integer
          FROM app.event_participant ep
          WHERE ep.event_id = e.id
            AND ep.controller_kind = 'human'
            AND NOT ep.dropped
        ), 0)
      ) AS human_players
    FROM app.collection_scheduled_occurrence o
    LEFT JOIN app.event e
      ON e.id = o.unified_event_id
      OR (o.unified_event_id IS NULL AND e.schedule_occurrence_key = o.idempotency_key)
    WHERE o.starts_at >= v_since
      AND o.starts_at <= v_now
  ),
  grouped AS (
    SELECT
      format_key,
      count(*)::integer AS occurrences,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) IN ('drafting', 'deckbuilding', 'running', 'completed')
      )::integer AS fired,
      count(*) FILTER (
        WHERE coalesce(event_state, occ_state) = 'canceled'
      )::integer AS canceled,
      coalesce(sum(system_ai_fill_count), 0)::integer AS ai_bots_filled,
      coalesce(sum(human_players), 0)::integer AS total_players,
      coalesce(round(avg(human_players), 2), 0) AS avg_players
    FROM window_occ
    GROUP BY format_key
    ORDER BY total_players DESC, fired DESC, format_key ASC
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'formatKey', format_key,
    'occurrences', occurrences,
    'fired', fired,
    'canceled', canceled,
    'aiBotsFilled', ai_bots_filled,
    'totalPlayers', total_players,
    'avgPlayers', avg_players
  )), '[]'::jsonb)
  INTO v_by_format
  FROM grouped;

  RETURN jsonb_build_object(
    'generatedAt', v_now,
    'windowDays', v_days,
    'summary', coalesce(v_summary, '{}'::jsonb),
    'aiFilledEvents', coalesce(v_ai_filled_events, '[]'::jsonb),
    'bySlot', coalesce(v_by_slot, '[]'::jsonb),
    'unfiredSlots', coalesce(v_unfired_slots, '[]'::jsonb),
    'byFormat', coalesce(v_by_format, '[]'::jsonb)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_event_attendance_report(integer) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_event_attendance_report(integer) TO service_role;

-- ---------------------------------------------------------------------------
-- 5. Make `app.advance_or_finalize_swiss_tournament` safe with System AI Backfills
-- ---------------------------------------------------------------------------
-- System-funded Advanced AI seats have `account_id IS NULL` and pay 0 entry coins:
--   * Never mint prize pool or house bonus coins for unpaid AI seats.
--   * Assign `final_rank` across all active seats (human + AI), but award coin
--     payouts, rounding dust, and trophies ONLY to human accounts (`account_id IS NOT NULL`)
--     so an AI bot finishing 1st or in top cut never crashes finalization.
CREATE OR REPLACE FUNCTION app.advance_or_finalize_swiss_tournament(
  p_tournament uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  t app.swiss_tournament;
  occ app.collection_scheduled_occurrence;
  fmt_key text;
  pending_pairings integer;
  active_count integer;
  paying_human_count integer;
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
  human_rank_idx integer := 0;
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

  -- Final round complete -> assign final ranks, distribute entry pool + bounded House Bonus to paying humans.
  SELECT * INTO occ FROM app.collection_scheduled_occurrence WHERE swiss_tournament_id = p_tournament LIMIT 1;
  SELECT key INTO fmt_key FROM app.format WHERE id = t.format_id;
  SELECT count(*),
         count(*) FILTER (WHERE controller_kind = 'human' AND account_id IS NOT NULL AND NOT is_system_ai_fill)
  INTO active_count, paying_human_count
  FROM app.swiss_registration
  WHERE tournament_id = p_tournament AND NOT dropped;

  base_pool := greatest(0, paying_human_count::numeric * greatest(0, t.entry_coins - t.burn_coins));
  IF occ.id IS NOT NULL
     AND coalesce(t.house_bonus_coins, 0) > 0
     AND active_count >= coalesce(occ.min_players, 4)
     AND paying_human_count > 0 THEN
    bonus_eligible_players := least(paying_human_count, coalesce(t.house_bonus_max_players, 64));
    house_bonus_pool := bonus_eligible_players::numeric * t.house_bonus_coins;
  END IF;
  prize_pool := base_pool + house_bonus_pool;
  weights_bps := CASE
    WHEN paying_human_count > 0 THEN app.swiss_payout_weights_bps(paying_human_count)
    ELSE ARRAY[]::integer[]
  END;

  trophy_label := left(
    coalesce(NULLIF(btrim(occ.trophy_title), ''), t.title || ' Champion'),
    128
  );

  IF prize_pool > 0 AND paying_human_count > 0 THEN
    SELECT id INTO STRICT coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_payout', p_tournament::text, 'swiss_payout', NULL, clock_timestamp(), 'pending')
    RETURNING id INTO payout_op;
  END IF;

  FOR ranked IN
    SELECT r.id, r.account_id, r.controller_kind, r.match_points, r.matches_played, r.game_wins, r.game_losses
    FROM app.swiss_registration r
    WHERE r.tournament_id = p_tournament
      AND NOT r.dropped
    ORDER BY r.match_points DESC, r.game_wins DESC, r.game_losses ASC, r.id ASC
  LOOP
    rank_idx := rank_idx + 1;
    base_award := 0;
    bonus_award := 0;

    IF ranked.controller_kind = 'human' AND ranked.account_id IS NOT NULL THEN
      human_rank_idx := human_rank_idx + 1;

      IF prize_pool > 0 AND human_rank_idx <= coalesce(cardinality(weights_bps), 0) THEN
        rank_weight := weights_bps[human_rank_idx];
        IF rank_weight > 0 THEN
          base_award := floor(base_pool * rank_weight / 10000);
          bonus_award := floor(house_bonus_pool * rank_weight / 10000);
        END IF;
      END IF;

      IF human_rank_idx = 1 THEN
        first_reg_id := ranked.id;
        first_account_id := ranked.account_id;
      END IF;
    END IF;

    award_coins := base_award + bonus_award;

    IF award_coins > 0 AND ranked.account_id IS NOT NULL THEN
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

    -- Award trophy only to human finishers who finished 1st overall (or undefeated across all rounds).
    IF ranked.controller_kind = 'human' AND ranked.account_id IS NOT NULL THEN
      losses_count := greatest(0, ranked.matches_played - (ranked.match_points / 3));
      IF rank_idx = 1 OR (ranked.matches_played >= t.total_rounds AND losses_count = 0 AND ranked.match_points >= t.total_rounds * 3) THEN
        record_text := format('%s-%s', ranked.match_points / 3, losses_count);
        INSERT INTO app.event_trophy (account_id, event_kind, source_event_id, format_key, title, record_label)
        VALUES (ranked.account_id, 'weekly_swiss', p_tournament, coalesce(fmt_key, 'swiss'), trophy_label, record_text)
        ON CONFLICT (account_id, event_kind, source_event_id) DO NOTHING;
      END IF;
    END IF;
  END LOOP;

  -- Give any integer-division rounding dust to top human finisher so total payout == exact prize_pool.
  remainder_base := base_pool - allocated_base;
  remainder_bonus := house_bonus_pool - allocated_bonus;
  IF payout_op IS NOT NULL AND (remainder_base > 0 OR remainder_bonus > 0) AND first_reg_id IS NOT NULL AND first_account_id IS NOT NULL THEN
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

  IF occ.id IS NOT NULL AND occ.unified_event_id IS NOT NULL THEN
    UPDATE app.event_participant
    SET active_commitment = false
    WHERE event_id = occ.unified_event_id
      AND active_commitment;

    UPDATE app.event
    SET state = 'completed',
        completed_at = coalesce(completed_at, clock_timestamp())
    WHERE id = occ.unified_event_id
      AND state <> 'completed';
  END IF;

  RETURN jsonb_build_object(
    'status', 'completed',
    'players', active_count,
    'payingHumans', paying_human_count,
    'basePool', base_pool::bigint,
    'houseBonusPool', house_bonus_pool::bigint,
    'prizePool', prize_pool::bigint
  );
END $$;

COMMIT;
