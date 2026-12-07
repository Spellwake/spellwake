-- 3-Tier Spoiler Threshold Preview Phantom Draft System
--
-- Automatically scales Spoiler Preview Phantom Drafts as an upcoming set in
-- `app.automated_release_schedule` accumulates spoiled cards:
--   - 25%–49% spoiled -> 3x / week (Tue, Thu, Sat): 1x NEW + 1x Prev1 + 1x Prev2
--   - 50%–74% spoiled -> 5x / week (Mon, Tue, Thu, Sat, Sun): 2x NEW + 1x Prev1
--   - 75%–100% spoiled -> 7x / week (Daily): 3x NEW (full set phantom draft)
--
-- Prev1 and Prev2 are dynamically resolved from the two most recently released
-- flagship `expansion` sets with active `play_booster` products in `app.card_set`.

BEGIN;

ALTER TABLE app.collection_scheduled_occurrence
  ADD COLUMN IF NOT EXISTS spoiler_pack_mix text[];

GRANT SELECT (spoiler_pack_mix)
  ON app.collection_scheduled_occurrence TO authenticated;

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
  takeover_rel app.automated_release_schedule;
  is_release_takeover boolean;
  week_idx integer;
  rot_len integer;
  rot_pos integer;
  eff_format text;
  eff_title text;
  eff_set_code text;
  play_sets text[] := ARRAY['TDM', 'EOE', 'DSK', 'BLB', 'FDN', 'OTJ'];
  flashback_sets text[] := ARRAY['MH2', 'ISD', 'KTK', 'DOM', 'RAV', 'TSP', 'LRW', '2X2'];
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
  -- Weekly wildcard scheduling variables
  wc_days integer[];
  wc_day_pos integer;
  wc_row app.collection_wildcard_pool;
  wc_hours integer[];
  wc_hour integer;
  wc_set_code text;
  wc_ts timestamptz;
  -- 3-tier spoiler preview variables
  spoiled_pct integer;
  prev_sets text[];
  prev_set_1 text;
  prev_set_2 text;
  sp_pack_mix text[];
  sp_label text;
  sp_should_run boolean;
  sp_hour integer;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;

    -- Check if target_date is a Release Thursday Takeover (global_release_date - 8 days).
    SELECT * INTO takeover_rel
    FROM app.automated_release_schedule r
    WHERE r.phase = 'pre_prerelease_live'
      AND target_date = (r.global_release_date - 8)
    ORDER BY r.global_release_date ASC
    LIMIT 1;
    is_release_takeover := FOUND;

    IF is_release_takeover THEN
      DELETE FROM app.collection_scheduled_occurrence o
      WHERE (o.starts_at AT TIME ZONE 'UTC')::date = target_date
        AND o.state = 'scheduled'
        AND o.event_kind NOT IN (
          'quarterly_prerelease_sealed',
          'quarterly_prerelease_draft',
          'quarterly_prerelease_two_headed_giant'
        );

      safe_set_name := left(takeover_rel.set_name, 120);

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES
        (
          'release-takeover-sealed-apac:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '9 hours') AT TIME ZONE 'UTC',
          'Release Day · APAC', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-sealed-eu:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC',
          'Release Day · Europe', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-draft-mid:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC',
          'Release Day · Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        ),
        (
          'release-takeover-sealed-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          ((target_date + 1)::timestamp + interval '1 hour') AT TIME ZONE 'UTC',
          'Release Day · Americas', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-2hg-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_two_headed_giant', safe_set_name || ' 2HG Prerelease', 'sealed', takeover_rel.set_code,
          ((target_date + 1)::timestamp + interval '2 hours') AT TIME ZONE 'UTC',
          'Release Day · 2HG', NULL, 600, 0, 250, 32, 'prerelease_pack', 1, 4, 32,
          upper(takeover_rel.set_code) || ' 2HG Release Champion'
        ),
        (
          'release-takeover-draft-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          ((target_date + 1)::timestamp + interval '3 hours') AT TIME ZONE 'UTC',
          'Release Day · Late Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        )
      ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
      CONTINUE;
    END IF;

    -- -----------------------------------------------------------------------
    -- Regular Weekly Core Slots
    -- -----------------------------------------------------------------------
    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule WHERE enabled AND weekday = iso_dow
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      eff_set_code := NULL;

      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;

      IF slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge') THEN
        eff_set_code := play_sets[mod(abs(week_idx), cardinality(play_sets)) + 1];
      ELSIF slot_row.event_kind = 'spotlight_flashback_draft' THEN
        eff_set_code := flashback_sets[mod(abs(week_idx), cardinality(flashback_sets)) + 1];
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
        eff_set_code,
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

    -- -----------------------------------------------------------------------
    -- 4 Weekly Random Wildcard Events (4 distinct days, 4 distinct events, open slot)
    -- -----------------------------------------------------------------------
    SELECT array_agg(d ORDER BY d)
    INTO wc_days
    FROM (
      SELECT d
      FROM generate_series(0, 6) AS d
      ORDER BY md5('wc-days:' || week_idx::text || ':' || d::text)
      LIMIT 4
    ) picked;

    wc_day_pos := array_position(wc_days, iso_dow);
    IF wc_day_pos IS NOT NULL THEN
      SELECT * INTO wc_row
      FROM (
        SELECT p.*, row_number() OVER (ORDER BY md5('wc-pool:' || week_idx::text || ':' || p.pool_key)) AS rn
        FROM app.collection_wildcard_pool p
        WHERE p.enabled
      ) ranked
      WHERE ranked.rn = wc_day_pos;

      IF FOUND THEN
        SELECT array_agg(h ORDER BY md5('wc-hour:' || week_idx::text || ':' || iso_dow::text || ':' || h::text))
        INTO wc_hours
        FROM unnest(ARRAY[15, 20, 22, 23]) AS h;

        wc_set_code := CASE wc_row.set_code_mode
          WHEN 'chaos' THEN 'CHAOS'
          WHEN 'current_play' THEN play_sets[mod(abs(week_idx), cardinality(play_sets)) + 1]
          WHEN 'flashback_draft' THEN flashback_sets[mod(abs(week_idx), cardinality(flashback_sets)) + 1]
          ELSE NULL
        END;

        FOREACH wc_hour IN ARRAY wc_hours LOOP
          wc_ts := (target_date::timestamp + make_interval(hours => wc_hour)) AT TIME ZONE 'UTC';
          IF NOT EXISTS (
            SELECT 1 FROM app.collection_scheduled_occurrence o
            WHERE abs(extract(epoch FROM (o.starts_at - wc_ts))) < 1800
          ) THEN
            INSERT INTO app.collection_scheduled_occurrence (
              idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
              flight_label, commander_bracket, entry_coins, burn_coins,
              house_bonus_coins, house_bonus_max_players,
              required_product_kind, required_product_qty, min_players, max_players, trophy_title
            ) VALUES (
              'wildcard:' || wc_row.pool_key || ':' || to_char(target_date, 'YYYY-MM-DD'),
              NULL,
              wc_row.event_kind,
              left(wc_row.title, 160),
              wc_row.format_key,
              wc_set_code,
              wc_ts,
              'Weekly Wildcard',
              wc_row.commander_bracket,
              wc_row.entry_coins,
              wc_row.burn_coins,
              wc_row.house_bonus_coins,
              wc_row.house_bonus_max_players,
              wc_row.required_product_kind,
              wc_row.required_product_qty,
              wc_row.min_players,
              wc_row.max_players,
              wc_row.trophy_title
            ) ON CONFLICT (idempotency_key) DO NOTHING;
            GET DIAGNOSTICS row_added = ROW_COUNT;
            inserted_count := inserted_count + row_added;
            EXIT;
          END IF;
        END LOOP;
      END IF;
    END IF;

    -- -----------------------------------------------------------------------
    -- Release Calendar: 3-Tier Spoiler Preview Phantom Drafts & Prerelease Fri-Sun
    -- -----------------------------------------------------------------------
    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase IN ('spoiler_open_play_only', 'spoiler_phantom_preview')
         AND rel_row.expected_set_size > 0
         AND target_date < (rel_row.global_release_date - 8) THEN
        spoiled_pct := floor((rel_row.spoiled_card_count::numeric * 100.0) / rel_row.expected_set_size::numeric)::integer;

        IF spoiled_pct >= 25 THEN
          -- Resolve the 2 most recent released flagship expansion sets for mixed spoiler packs.
          SELECT array_agg(code) INTO prev_sets
          FROM (
            SELECT upper(cs.code) AS code
            FROM app.card_set cs
            WHERE cs.set_type = 'expansion'
              AND cs.released_at IS NOT NULL
              AND cs.released_at <= target_date
              AND upper(cs.code) <> upper(rel_row.set_code)
              AND EXISTS (
                SELECT 1 FROM app.sealed_product sp
                WHERE upper(sp.set_code) = upper(cs.code)
                  AND sp.active = true
                  AND NOT sp.is_container
                  AND sp.product_line = 'play_booster'
              )
            ORDER BY cs.released_at DESC
            LIMIT 2
          ) recent;

          prev_set_1 := coalesce(prev_sets[1], 'FDN');
          prev_set_2 := coalesce(prev_sets[2], 'DSK');

          sp_should_run := false;
          IF spoiled_pct >= 75 THEN
            -- Tier 3 (75%-100%): Daily full-set Spoiler Preview Phantom Draft (3x NEW)
            sp_should_run := true;
            sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code)];
            sp_label := 'Spoiler Preview · 3× ' || upper(rel_row.set_code);
          ELSIF spoiled_pct >= 50 THEN
            -- Tier 2 (50%-74%): 5x / week (Mon, Tue, Thu, Sat, Sun) -> 2x NEW + 1x Prev1
            sp_should_run := (iso_dow IN (0, 1, 3, 5, 6));
            sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), prev_set_1];
            sp_label := 'Spoiler Preview · 2× ' || upper(rel_row.set_code) || ' + ' || prev_set_1;
          ELSE
            -- Tier 1 (25%-49%): 3x / week (Tue, Thu, Sat) -> 1x NEW + 1x Prev1 + 1x Prev2
            sp_should_run := (iso_dow IN (1, 3, 5));
            sp_pack_mix := ARRAY[upper(rel_row.set_code), prev_set_1, prev_set_2];
            sp_label := 'Spoiler Preview · ' || upper(rel_row.set_code) || ' / ' || prev_set_1 || ' / ' || prev_set_2;
          END IF;

          IF sp_should_run THEN
            FOREACH sp_hour IN ARRAY ARRAY[20, 22, 23, 15] LOOP
              event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'UTC';
              IF NOT EXISTS (
                SELECT 1 FROM app.collection_scheduled_occurrence o
                WHERE abs(extract(epoch FROM (o.starts_at - event_ts))) < 1800
              ) THEN
                INSERT INTO app.collection_scheduled_occurrence (
                  idempotency_key, schedule_id, event_kind, title, format_key, set_code,
                  spoiler_pack_mix, starts_at, flight_label, commander_bracket,
                  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
                  required_product_kind, required_product_qty, min_players, max_players, trophy_title
                ) VALUES (
                  'spoiler-preview-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
                  NULL,
                  'quarterly_prerelease_draft',
                  safe_set_name || ' Spoiler Preview Draft',
                  'draft',
                  upper(rel_row.set_code),
                  sp_pack_mix,
                  event_ts,
                  left(sp_label, 120),
                  NULL,
                  400,
                  0,
                  150,
                  64,
                  NULL,
                  0,
                  8,
                  64,
                  upper(rel_row.set_code) || ' Spoiler Preview Trophy'
                ) ON CONFLICT (idempotency_key) DO NOTHING;
                GET DIAGNOSTICS row_added = ROW_COUNT;
                inserted_count := inserted_count + row_added;
                EXIT;
              END IF;
            END LOOP;
          END IF;
        END IF;
      END IF;

      -- Prerelease Fri-Sun (days global_release_date - 7 through -5; Release Thu is handled above).
      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 7) AND (rel_row.global_release_date - 5) THEN
        FOREACH sp_hour IN ARRAY ARRAY[20, 22, 23, 15] LOOP
          event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'UTC';
          IF NOT EXISTS (
            SELECT 1 FROM app.collection_scheduled_occurrence o
            WHERE abs(extract(epoch FROM (o.starts_at - event_ts))) < 1800
          ) THEN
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
            EXIT;
          END IF;
        END LOOP;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

COMMIT;
