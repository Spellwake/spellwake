-- DST-Aware Regional Wall-Clock Anchoring for `app.collection_event_schedule`
--
-- Instead of fixed UTC hours that drift by 1 hour during summer Daylight Saving Time,
-- every scheduled slot is anchored to its regional IANA timezone (`anchor_tz`),
-- local weekday (`anchor_weekday`, 0=Mon..6=Sun), and local hour (`anchor_hour`):
--   - APAC Prime flights: `Australia/Sydney` at 19:00 (7:00 PM AEST / AEDT)
--   - Europe Prime weekday flights + Sun CanLander: `Europe/Berlin` at 19:00 (7:00 PM CET / CEST)
--   - Americas & Weekend flights: `America/New_York` at exact local wall-clock hour (EST / EDT)
--   - Weekly Wildcards & Spoiler Previews: `America/New_York` open prime hours (10, 15, 17, 18)

BEGIN;

ALTER TABLE app.collection_event_schedule
  ADD COLUMN IF NOT EXISTS anchor_tz text NOT NULL DEFAULT 'America/New_York',
  ADD COLUMN IF NOT EXISTS anchor_weekday smallint CHECK (anchor_weekday IS NULL OR anchor_weekday BETWEEN 0 AND 6),
  ADD COLUMN IF NOT EXISTS anchor_hour smallint CHECK (anchor_hour IS NULL OR anchor_hour BETWEEN 0 AND 23);

-- Populate exact regional IANA anchors for all 38 active core slots.
UPDATE app.collection_event_schedule
SET anchor_tz = CASE
      WHEN slot_key LIKE '%-apac' THEN 'Australia/Sydney'
      WHEN slot_key IN ('mon-pauper-eu', 'tue-premodern-eu', 'wed-commander-b3-eu', 'thu-prefire-eu', 'fri-phantom-draft-eu', 'sun-canlander-eu')
        THEN 'Europe/Berlin'
      ELSE 'America/New_York'
    END,
    anchor_weekday = CASE
      WHEN slot_key LIKE '%-apac' THEN weekday
      WHEN slot_key IN ('mon-pauper-eu', 'tue-premodern-eu', 'wed-commander-b3-eu', 'thu-prefire-eu', 'fri-phantom-draft-eu', 'sun-canlander-eu')
        THEN weekday
      WHEN utc_hour < 5 THEN mod(weekday + 6, 7)::smallint -- UTC 01:00..04:00 belongs to previous EST evening!
      ELSE weekday
    END,
    anchor_hour = CASE
      WHEN slot_key LIKE '%-apac' THEN 19 -- 7:00 PM Sydney (AEST/AEDT)
      WHEN slot_key IN ('mon-pauper-eu', 'tue-premodern-eu', 'wed-commander-b3-eu', 'thu-prefire-eu', 'fri-phantom-draft-eu', 'sun-canlander-eu')
        THEN 19 -- 7:00 PM Berlin (CET/CEST)
      ELSE mod(utc_hour + 19, 24)::smallint -- Exact EST wall-clock hour (UTC - 5)
    END
WHERE enabled = true;

-- Update materialize_collection_calendar_horizon to compute starts_at using `AT TIME ZONE anchor_tz`!
CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'America/New_York')::date;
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
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
  wc_days integer[];
  wc_day_pos integer;
  wc_row app.collection_wildcard_pool;
  wc_hours integer[];
  wc_hour integer;
  wc_set_code text;
  wc_ts timestamptz;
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

    SELECT * INTO takeover_rel
    FROM app.automated_release_schedule r
    WHERE r.phase = 'pre_prerelease_live'
      AND target_date = (r.global_release_date - 8)
    ORDER BY r.global_release_date ASC
    LIMIT 1;
    is_release_takeover := FOUND;

    IF is_release_takeover THEN
      DELETE FROM app.collection_scheduled_occurrence o
      WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date = target_date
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
          (target_date::timestamp + interval '19 hours') AT TIME ZONE 'Australia/Sydney',
          'Release Day · APAC', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-sealed-eu:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '19 hours') AT TIME ZONE 'Europe/Berlin',
          'Release Day · Europe', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-draft-mid:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          (target_date::timestamp + interval '16 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        ),
        (
          'release-takeover-sealed-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '20 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Americas', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-2hg-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_two_headed_giant', safe_set_name || ' 2HG Prerelease', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '21 hours') AT TIME ZONE 'America/New_York',
          'Release Day · 2HG', NULL, 600, 0, 250, 32, 'prerelease_pack', 1, 4, 32,
          upper(takeover_rel.set_code) || ' 2HG Release Champion'
        ),
        (
          'release-takeover-draft-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          (target_date::timestamp + interval '22 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Late Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        )
      ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
      CONTINUE;
    END IF;

    -- Regular Weekly Core Slots (DST-aware via anchor_tz / anchor_weekday / anchor_hour)
    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule
      WHERE enabled
        AND coalesce(anchor_weekday, weekday) = iso_dow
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
        eff_set_code := app.pick_weekly_limited_set('current_play', week_idx, target_date);
      ELSIF slot_row.event_kind = 'spotlight_flashback_draft' THEN
        eff_set_code := app.pick_weekly_limited_set('flashback_draft', week_idx, target_date);
      END IF;

      IF slot_row.anchor_hour IS NOT NULL THEN
        event_ts := (target_date::timestamp + make_interval(hours => slot_row.anchor_hour)) AT TIME ZONE slot_row.anchor_tz;
      ELSE
        event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';
      END IF;

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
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

    -- 4 Weekly Random Wildcard Events (DST-aware America/New_York prime open hours: 10 AM, 3 PM, 5 PM, 6 PM)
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
        FROM unnest(ARRAY[10, 15, 17, 18]) AS h;

        wc_set_code := app.pick_weekly_limited_set(wc_row.set_code_mode, week_idx, target_date);

        FOREACH wc_hour IN ARRAY wc_hours LOOP
          wc_ts := (target_date::timestamp + make_interval(hours => wc_hour)) AT TIME ZONE 'America/New_York';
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

    -- Release Calendar: 3-Tier Spoiler Preview Phantom Drafts + >= 75% Weekend Preview Sealed
    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase IN ('spoiler_open_play_only', 'spoiler_phantom_preview')
         AND rel_row.expected_set_size > 0
         AND target_date < (rel_row.global_release_date - 8) THEN
        spoiled_pct := floor((rel_row.spoiled_card_count::numeric * 100.0) / rel_row.expected_set_size::numeric)::integer;

        IF spoiled_pct >= 25 THEN
          SELECT array_agg(code) INTO prev_sets
          FROM (
            SELECT upper(cs.code) AS code
            FROM app.card_set cs
            WHERE cs.set_type = 'expansion'
              AND cs.released_at IS NOT NULL
              AND (cs.released_at - interval '8 days')::date <= target_date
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
            sp_should_run := true;
            sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code)];
            sp_label := 'Spoiler Preview · 3× ' || upper(rel_row.set_code);
          ELSIF spoiled_pct >= 50 THEN
            sp_should_run := (iso_dow IN (0, 1, 3, 5, 6));
            sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), prev_set_1];
            sp_label := 'Spoiler Preview · 2× ' || upper(rel_row.set_code) || ' + ' || prev_set_1;
          ELSE
            sp_should_run := (iso_dow IN (1, 3, 5));
            sp_pack_mix := ARRAY[upper(rel_row.set_code), prev_set_1, prev_set_2];
            sp_label := 'Spoiler Preview · ' || upper(rel_row.set_code) || ' / ' || prev_set_1 || ' / ' || prev_set_2;
          END IF;

          IF sp_should_run THEN
            FOREACH sp_hour IN ARRAY ARRAY[15, 17, 18, 10] LOOP
              event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'America/New_York';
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
                  NULL, 'quarterly_prerelease_draft', safe_set_name || ' Spoiler Preview Draft',
                  'draft', upper(rel_row.set_code), sp_pack_mix, event_ts,
                  left(sp_label, 120), NULL, 400, 0, 150, 64, NULL, 0, 8, 64,
                  upper(rel_row.set_code) || ' Spoiler Preview Trophy'
                ) ON CONFLICT (idempotency_key) DO NOTHING;
                GET DIAGNOSTICS row_added = ROW_COUNT;
                inserted_count := inserted_count + row_added;
                EXIT;
              END IF;
            END LOOP;
          END IF;

          IF spoiled_pct >= 75 AND iso_dow IN (5, 6) THEN
            FOREACH sp_hour IN ARRAY ARRAY[14, 15, 18, 10] LOOP
              event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'America/New_York';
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
                  'spoiler-preview-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
                  NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Spoiler Preview Sealed',
                  'sealed', upper(rel_row.set_code),
                  ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code)],
                  event_ts,
                  left('Spoiler Preview · 6× ' || upper(rel_row.set_code), 120),
                  NULL, 500, 0, 200, 64, NULL, 0, 8, 64,
                  upper(rel_row.set_code) || ' Spoiler Sealed Trophy'
                ) ON CONFLICT (idempotency_key) DO NOTHING;
                GET DIAGNOSTICS row_added = ROW_COUNT;
                inserted_count := inserted_count + row_added;
                EXIT;
              END IF;
            END LOOP;
          END IF;
        END IF;
      END IF;

      -- Prerelease Fri-Sun
      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 7) AND (rel_row.global_release_date - 5) THEN
        FOREACH sp_hour IN ARRAY ARRAY[15, 17, 18, 10] LOOP
          event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'America/New_York';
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
              NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Pre-Prerelease Sealed',
              'sealed', rel_row.set_code, event_ts, 'Prerelease', NULL, 600, 0, 250, 64,
              'prerelease_pack', 1, 8, 64, upper(rel_row.set_code) || ' Prerelease Champion'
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

-- Re-materialize the full 35-day horizon with DST-aware timestamps.
DELETE FROM app.collection_scheduled_occurrence o
WHERE o.starts_at > clock_timestamp()
  AND o.state = 'scheduled'
  AND NOT EXISTS (
    SELECT 1
    FROM app.event e
    JOIN app.event_participant ep ON ep.event_id = e.id
    WHERE e.schedule_occurrence_key = o.idempotency_key
      AND NOT ep.dropped
  );

DELETE FROM app.event e
WHERE e.origin = 'system_scheduled'
  AND e.state = 'scheduled'
  AND e.starts_at > clock_timestamp()
  AND NOT EXISTS (
    SELECT 1 FROM app.event_participant ep WHERE ep.event_id = e.id AND NOT ep.dropped
  );

SELECT app.materialize_collection_calendar_horizon(35);

COMMIT;
