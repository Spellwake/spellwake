-- Per-slot distinct Limited set selection across each ISO week.
--
-- Previously `app.pick_weekly_limited_set` hashed only `(pool_mode, week_idx, code)`,
-- causing all 6 weekly core Fri/Sat Limited events (3x Keeper Draft, 2x Phantom Draft,
-- 1x Keeper Sealed) and any same-pool wildcards in the same week to resolve to the
-- exact same single set.
--
-- Changes:
-- 1. Replace `app.pick_weekly_limited_set` so selection hashes `(pool_mode, week_idx, slot_key, code)`
--    and prioritizes sets not already used in `p_excluded_sets` (gracefully falling back to
--    reusing pool sets only when a tiny test database has fewer sets than weekly slots).
-- 2. Keep `current_play` scoped to the 10 most recent flagship Standard `play_booster`
--    expansions (eligible as of Spellwake Release Thursday, `released_at - 8 days`).
-- 3. Update `app.materialize_collection_calendar_horizon` to iterate slots in deterministic
--    order, pass each slot's `slot_key` / `pool_key`, and exclude every non-Chaos,
--    non-prerelease/spoiler Limited set already stamped in that Mon-Sun week.
-- 4. Re-materialize unjoined future scheduled occurrences so the live calendar updates
--    immediately without disturbing active or player-joined events.

BEGIN;

DROP FUNCTION IF EXISTS app.pick_weekly_limited_set(text, integer, date);

CREATE OR REPLACE FUNCTION app.pick_weekly_limited_set(
  p_pool_mode text,
  p_week_idx integer,
  p_as_of date,
  p_slot_key text,
  p_excluded_sets text[] DEFAULT ARRAY[]::text[]
) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  picked_code text;
  v_excluded text[] := coalesce(p_excluded_sets, ARRAY[]::text[]);
  v_slot_seed text := coalesce(nullif(btrim(p_slot_key), ''), 'default');
BEGIN
  IF p_pool_mode = 'chaos' THEN
    RETURN 'CHAOS';
  ELSIF p_pool_mode = 'current_play' THEN
    -- Distinct set per slot from the 10 most recent flagship Standard play_booster expansions
    -- whose Spellwake Release Thursday (released_at - 8 days) has occurred on or before p_as_of.
    WITH recent_ten AS (
      SELECT upper(cs.code) AS code
      FROM app.card_set cs
      WHERE cs.set_type = 'expansion'
        AND cs.released_at IS NOT NULL
        AND (
          (cs.released_at - interval '8 days')::date <= p_as_of
          OR EXISTS (
            SELECT 1 FROM app.automated_release_schedule r
            WHERE upper(r.set_code) = upper(cs.code)
              AND (r.global_release_date - 8) <= p_as_of
          )
        )
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          WHERE upper(sp.set_code) = upper(cs.code)
            AND sp.active = true
            AND NOT sp.is_container
            AND sp.product_line = 'play_booster'
        )
      ORDER BY cs.released_at DESC
      LIMIT 10
    )
    SELECT code INTO picked_code
    FROM recent_ten
    ORDER BY
      (code = ANY(v_excluded)) ASC,
      md5('pool-play:' || p_week_idx::text || ':' || v_slot_seed || ':' || code)
    LIMIT 1;
    RETURN coalesce(picked_code, 'FDN');
  ELSIF p_pool_mode = 'flashback_draft' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core', 'masters')
      AND cs.released_at IS NOT NULL
      AND cs.released_at < (p_as_of - interval '3 years')
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-flashback:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'KTK');
  ELSIF p_pool_mode = 'historical' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core')
      AND cs.released_at IS NOT NULL
      AND cs.released_at <= date '2005-12-31'
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line = 'draft_booster'
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-historical:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'RAV');
  ELSIF p_pool_mode = 'weird' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE (
      cs.set_type = 'funny'
      OR upper(cs.code) IN ('CNS', 'CN2', 'BBD', 'MB1', 'MB2', 'MBC', 'JMP', 'J22', 'J25', 'LEA', 'LEB', '2ED')
    )
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-weird:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'UNF');
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.pick_weekly_limited_set(text, integer, date, text, text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'America/New_York')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  week_start_date date;
  week_end_date date;
  week_used_sets text[];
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
  slot_idempotency_key text;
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
  wc_idempotency_key text;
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
    week_start_date := target_date - iso_dow;
    week_end_date := week_start_date + 6;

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
      ORDER BY coalesce(anchor_hour, utc_hour), slot_key
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      eff_set_code := NULL;
      slot_idempotency_key := slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD');

      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;

      IF slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge', 'spotlight_flashback_draft') THEN
        SELECT coalesce(array_agg(DISTINCT upper(o.set_code)), ARRAY[]::text[])
        INTO week_used_sets
        FROM app.collection_scheduled_occurrence o
        WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date BETWEEN week_start_date AND week_end_date
          AND o.set_code IS NOT NULL
          AND upper(o.set_code) <> 'CHAOS'
          AND o.idempotency_key NOT LIKE 'release-takeover-%'
          AND o.idempotency_key NOT LIKE 'spoiler-preview-%'
          AND o.idempotency_key NOT LIKE 'prerelease-%'
          AND o.idempotency_key <> slot_idempotency_key;

        IF slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge') THEN
          eff_set_code := app.pick_weekly_limited_set(
            'current_play',
            week_idx,
            target_date,
            slot_row.slot_key,
            week_used_sets
          );
        ELSE
          eff_set_code := app.pick_weekly_limited_set(
            'flashback_draft',
            week_idx,
            target_date,
            slot_row.slot_key,
            week_used_sets
          );
        END IF;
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
        slot_idempotency_key,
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

        wc_idempotency_key := 'wildcard:' || wc_row.pool_key || ':' || to_char(target_date, 'YYYY-MM-DD');

        SELECT coalesce(array_agg(DISTINCT upper(o.set_code)), ARRAY[]::text[])
        INTO week_used_sets
        FROM app.collection_scheduled_occurrence o
        WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date BETWEEN week_start_date AND week_end_date
          AND o.set_code IS NOT NULL
          AND upper(o.set_code) <> 'CHAOS'
          AND o.idempotency_key NOT LIKE 'release-takeover-%'
          AND o.idempotency_key NOT LIKE 'spoiler-preview-%'
          AND o.idempotency_key NOT LIKE 'prerelease-%'
          AND o.idempotency_key <> wc_idempotency_key;

        wc_set_code := app.pick_weekly_limited_set(
          wc_row.set_code_mode,
          week_idx,
          target_date,
          wc_row.pool_key,
          week_used_sets
        );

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
              wc_idempotency_key,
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

-- Re-materialize unjoined future scheduled occurrences with per-slot distinct sets.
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
