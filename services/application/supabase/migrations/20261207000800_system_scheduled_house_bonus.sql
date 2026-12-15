-- System-Scheduled League House Bonus (Positive-EV Scheduled Events)
--
-- Player-hosted events remain strictly zero-sum (hosts can only fund prizes from
-- their own inventory or Supply purchases; coin minting is prohibited).
--
-- System-scheduled League events (`origin = 'system_scheduled'`) now charge 0%
-- rake (`burn_coins = 0`) and add a bounded per-human-entrant House Bonus so
-- scheduled League flights are genuinely +EV:
--   - Weekly Swiss & Commander Brackets: 500 entry + 150/player house bonus (130% pool)
--   - FNM Keeper Draft & Flashback Draft: 600 entry + 200/player house bonus (133% coin pool)
--   - Weekend Majors:                     500 entry + 250/player house bonus (150% marquee pool)
--   - Keeper Sealed Challenge:            600 entry + 250/player house bonus (142% coin pool)
--   - Release Spoiler Preview / Prerelease: 0 burn + 150 / 200 / 250 house bonus
--
-- Anti-abuse guardrails enforced in Postgres:
--   1. `app.event` CHECK constraint guarantees only `origin = 'system_scheduled'`
--      can ever carry `system_house_bonus_coins > 0`.
--   2. House bonus activates only when at least `min_players` (8+) human entrants
--      fire the event and is capped at `house_bonus_max_players` (64).
--   3. House bonus credits are tagged with `source_kind = 'event_house_bonus_payout'`
--      in `app.ledger_posting` for exact macro coin-issuance auditing.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Drop legacy hardcoded-burn CHECK constraints superseded by pricing_check
-- ---------------------------------------------------------------------------
ALTER TABLE app.swiss_tournament
  DROP CONSTRAINT IF EXISTS swiss_tournament_check2;

ALTER TABLE app.limited_event
  DROP CONSTRAINT IF EXISTS limited_event_check7;

-- ---------------------------------------------------------------------------
-- 2. Add house_bonus_coins & house_bonus_max_players columns + invariants
-- ---------------------------------------------------------------------------
ALTER TABLE app.collection_event_schedule
  ADD COLUMN IF NOT EXISTS house_bonus_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (house_bonus_coins >= 0 AND scale(house_bonus_coins) = 0),
  ADD COLUMN IF NOT EXISTS house_bonus_max_players smallint NOT NULL DEFAULT 64
    CHECK (house_bonus_max_players BETWEEN 0 AND 256);

ALTER TABLE app.collection_scheduled_occurrence
  ADD COLUMN IF NOT EXISTS house_bonus_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (house_bonus_coins >= 0 AND scale(house_bonus_coins) = 0),
  ADD COLUMN IF NOT EXISTS house_bonus_max_players smallint NOT NULL DEFAULT 64
    CHECK (house_bonus_max_players BETWEEN 0 AND 256);

ALTER TABLE app.swiss_tournament
  ADD COLUMN IF NOT EXISTS house_bonus_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (house_bonus_coins >= 0 AND scale(house_bonus_coins) = 0),
  ADD COLUMN IF NOT EXISTS house_bonus_max_players smallint NOT NULL DEFAULT 64
    CHECK (house_bonus_max_players BETWEEN 0 AND 256);

ALTER TABLE app.limited_event
  ADD COLUMN IF NOT EXISTS house_bonus_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (house_bonus_coins >= 0 AND scale(house_bonus_coins) = 0),
  ADD COLUMN IF NOT EXISTS house_bonus_max_players smallint NOT NULL DEFAULT 64
    CHECK (house_bonus_max_players BETWEEN 0 AND 256);

ALTER TABLE app.event
  ADD COLUMN IF NOT EXISTS system_house_bonus_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (system_house_bonus_coins >= 0 AND scale(system_house_bonus_coins) = 0),
  ADD COLUMN IF NOT EXISTS system_house_bonus_max_players smallint NOT NULL DEFAULT 64
    CHECK (system_house_bonus_max_players BETWEEN 0 AND 256);

ALTER TABLE app.event
  DROP CONSTRAINT IF EXISTS event_system_house_bonus_origin_check;

ALTER TABLE app.event
  ADD CONSTRAINT event_system_house_bonus_origin_check
  CHECK (origin = 'system_scheduled' OR system_house_bonus_coins = 0);

GRANT SELECT (house_bonus_coins, house_bonus_max_players)
  ON app.collection_event_schedule TO authenticated;

GRANT SELECT (house_bonus_coins, house_bonus_max_players)
  ON app.collection_scheduled_occurrence TO authenticated;

-- ---------------------------------------------------------------------------
-- 3. Configure +EV House Bonus tiers on all active scheduled League flights
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule
SET burn_coins = 0,
    house_bonus_coins = CASE event_kind
      WHEN 'weekend_major_swiss'       THEN 250
      WHEN 'sealed_challenge'          THEN 250
      WHEN 'friday_night_draft'        THEN 200
      WHEN 'spotlight_flashback_draft' THEN 200
      WHEN 'weekly_swiss'              THEN 150
      WHEN 'commander_bracket_showcase' THEN 150
      ELSE 150
    END,
    house_bonus_max_players = 64
WHERE enabled = true;

-- Sync existing scheduled/open occurrences to the updated schedule terms.
UPDATE app.collection_scheduled_occurrence o
SET burn_coins = least(s.burn_coins, o.entry_coins),
    house_bonus_coins = s.house_bonus_coins,
    house_bonus_max_players = s.house_bonus_max_players
FROM app.collection_event_schedule s
WHERE o.schedule_id = s.id
  AND s.enabled = true
  AND o.state IN ('scheduled', 'open');

-- ---------------------------------------------------------------------------
-- 4. Propagate house bonus in materialize_collection_calendar_horizon
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  slot_row app.collection_event_schedule;
  rel_row app.automated_release_schedule;
  week_idx integer;
  rot_len integer;
  rot_pos integer;
  eff_format text;
  eff_title text;
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;

    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule WHERE enabled AND weekday = iso_dow
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;
      event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key,
        schedule_id,
        event_kind,
        title,
        format_key,
        set_code,
        starts_at,
        flight_label,
        commander_bracket,
        entry_coins,
        burn_coins,
        house_bonus_coins,
        house_bonus_max_players,
        required_product_kind,
        required_product_qty,
        min_players,
        max_players,
        trophy_title
      ) VALUES (
        slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD'),
        slot_row.id,
        slot_row.event_kind,
        left(eff_title, 160),
        eff_format,
        NULL,
        event_ts,
        slot_row.flight_label,
        slot_row.commander_bracket,
        slot_row.entry_coins,
        slot_row.burn_coins,
        slot_row.house_bonus_coins,
        slot_row.house_bonus_max_players,
        slot_row.required_product_kind,
        slot_row.required_product_qty,
        slot_row.min_players,
        slot_row.max_players,
        slot_row.trophy_title
      ) ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
    END LOOP;

    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase = 'spoiler_phantom_preview'
         AND target_date < (rel_row.global_release_date - 8)
         AND iso_dow IN (4, 6) THEN
        event_ts := (target_date::timestamp + interval '19 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'phantom-preview:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'phantom_preview_constructed',
          safe_set_name || ' Phantom Preview Constructed',
          'future',
          rel_row.set_code,
          event_ts,
          'Spoiler Preview',
          NULL,
          400,
          0,
          150,
          64,
          NULL,
          0,
          8,
          64,
          upper(rel_row.set_code) || ' Preview Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;
      END IF;

      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 8) AND (rel_row.global_release_date - 5) THEN
        event_ts := (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_sealed',
          safe_set_name || ' Pre-Prerelease Sealed',
          'sealed',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          0,
          250,
          64,
          'prerelease_pack',
          1,
          8,
          64,
          upper(rel_row.set_code) || ' Prerelease Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        event_ts := (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_draft',
          safe_set_name || ' Pre-Prerelease Draft',
          'draft',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          0,
          200,
          64,
          'play_booster',
          3,
          8,
          64,
          upper(rel_row.set_code) || ' Pre-Prerelease Draft Trophy'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        IF iso_dow IN (5, 6) THEN
          event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
          INSERT INTO app.collection_scheduled_occurrence (
            idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
            flight_label, commander_bracket, entry_coins, burn_coins,
            house_bonus_coins, house_bonus_max_players,
            required_product_kind, required_product_qty, min_players, max_players, trophy_title
          ) VALUES (
            'prerelease-2hg:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
            NULL,
            'quarterly_prerelease_two_headed_giant',
            safe_set_name || ' Pre-Prerelease 2HG',
            'sealed',
            rel_row.set_code,
            event_ts,
            'Prerelease 2HG',
            NULL,
            600,
            0,
            250,
            32,
            'prerelease_pack',
            1,
            4,
            32,
            upper(rel_row.set_code) || ' 2HG Prerelease Champion'
          ) ON CONFLICT (idempotency_key) DO NOTHING;
          GET DIAGNOSTICS row_added = ROW_COUNT;
          inserted_count := inserted_count + row_added;
        END IF;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

-- ---------------------------------------------------------------------------
-- 5. Propagate house bonus when opening system_scheduled lobbies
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
-- 6. Award bounded House Bonus in advance_or_finalize_swiss_tournament
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.advance_or_finalize_swiss_tournament(p_tournament uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  t app.swiss_tournament;
  occ app.collection_scheduled_occurrence;
  fmt_key text;
  pending_pairings integer;
  active_count integer;
  base_pool numeric(78,0);
  bonus_eligible_players integer := 0;
  house_bonus_pool numeric(78,0) := 0;
  prize_pool numeric(78,0);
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
     AND active_count >= coalesce(occ.min_players, 8) THEN
    bonus_eligible_players := least(active_count, coalesce(t.house_bonus_max_players, 64));
    house_bonus_pool := bonus_eligible_players::numeric * t.house_bonus_coins;
  END IF;
  prize_pool := base_pool + house_bonus_pool;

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

    IF prize_pool > 0 THEN
      IF active_count >= 4 THEN
        IF rank_idx = 1 THEN
          base_award := floor(base_pool * 50 / 100);
          bonus_award := floor(house_bonus_pool * 50 / 100);
        ELSIF rank_idx = 2 THEN
          base_award := floor(base_pool * 30 / 100);
          bonus_award := floor(house_bonus_pool * 30 / 100);
        ELSIF rank_idx IN (3, 4) THEN
          base_award := floor(base_pool * 10 / 100);
          bonus_award := floor(house_bonus_pool * 10 / 100);
        END IF;
      ELSIF active_count >= 2 THEN
        IF rank_idx = 1 THEN
          base_award := floor(base_pool * 65 / 100);
          bonus_award := floor(house_bonus_pool * 65 / 100);
        ELSIF rank_idx = 2 THEN
          base_award := base_pool - floor(base_pool * 65 / 100);
          bonus_award := house_bonus_pool - floor(house_bonus_pool * 65 / 100);
        END IF;
      ELSE
        IF rank_idx = 1 THEN
          base_award := base_pool;
          bonus_award := house_bonus_pool;
        END IF;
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

-- ---------------------------------------------------------------------------
-- 7. Expose houseBonusCoins & houseBonusMaxPlayers in read_collection_event_calendar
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
    'houseBonusCoins', o.house_bonus_coins::bigint,
    'houseBonusMaxPlayers', o.house_bonus_max_players,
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

COMMIT;
