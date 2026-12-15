-- Dynamic DB-Driven Set Pools, Historical & Weird Wildcards, >= 75% Preview Sealed,
-- and Cleaned-Up Saturday / Sunday Core Schedule.
--
-- Changes:
-- 1. Swap Wed PreDH <-> Thu Penny Dreadful.
-- 2. Clean up Saturday & Sunday:
--    - Remove duplicate Spotlight Flashback Draft from Saturday core (lives in Wildcard Pool).
--    - Rename weekend 128-player majors cleanly ("Standard Challenge", "Modern Challenge", "Vintage Challenge").
--    - Move Commander B4 (9 PM ET) & cEDH B5 (11 PM ET) onto Saturday evening.
--    - Place Vintage on Sunday morning (11 AM ET / EU) & Sunday evening (8 PM ET / Americas Prime).
-- 3. Add Historical Draft (<= 2005), Weird Draft, and Weird Sealed to `app.collection_wildcard_pool` (15 wildcards).
-- 4. Replace hardcoded set arrays in `materialize_collection_calendar_horizon` with dynamic DB queries:
--    - Standard / Regular Limited: random set/week from the last 10 released flagship `play_booster` expansions.
--    - Flashback: random set/week from all non-Standard `expansion`/`core`/`masters` booster sets.
--    - Historical: random set/week from all `<= 2005-12-31` classic booster sets.
--    - Weird: random set/week from all `funny` & `draft_innovation` booster sets (Un-sets, Mystery, Conspiracy, etc.).
--    - Chaos: `CHAOS` (mix across all active booster sets).
-- 5. Add Weekend Spoiler Preview Phantom Sealed when a set reaches >= 75% spoiled.
-- 6. Return `setName` (joined from `app.card_set`) in `app.read_collection_event_calendar`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Expand wildcard pool set_code_mode to support historical & weird pools
-- ---------------------------------------------------------------------------
ALTER TABLE app.collection_wildcard_pool
  DROP CONSTRAINT IF EXISTS collection_wildcard_pool_set_code_mode_check;

ALTER TABLE app.collection_wildcard_pool
  ADD CONSTRAINT collection_wildcard_pool_set_code_mode_check
  CHECK (set_code_mode IN ('none', 'chaos', 'current_play', 'flashback_draft', 'historical', 'weird'));

INSERT INTO app.collection_wildcard_pool (
  pool_key, event_kind, title, format_key, commander_bracket, set_code_mode,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players, trophy_title, enabled
) VALUES
  ('wildcard-historical-draft', 'spotlight_flashback_draft', 'Historical Draft', 'draft',  NULL, 'historical', 600, 0, 200, 64, 'draft_booster', 3, 8, 64, 'Historical Draft Champion', true),
  ('wildcard-weird-draft',      'spotlight_flashback_draft', 'Weird Draft',      'draft',  NULL, 'weird',      600, 0, 200, 64, 'draft_booster', 3, 8, 64, 'Weird Draft Champion',      true),
  ('wildcard-weird-sealed',     'sealed_challenge',          'Weird Sealed',     'sealed', NULL, 'weird',      600, 0, 250, 64, 'draft_booster', 6, 8, 64, 'Weird Sealed Champion',     true)
ON CONFLICT (pool_key) DO UPDATE SET
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  commander_bracket = EXCLUDED.commander_bracket,
  set_code_mode = EXCLUDED.set_code_mode,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  house_bonus_coins = EXCLUDED.house_bonus_coins,
  house_bonus_max_players = EXCLUDED.house_bonus_max_players,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- ---------------------------------------------------------------------------
-- 2. Update Weekly Core Schedule (Wed/Thu swap + cleaned-up Sat/Sun)
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule SET enabled = false;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- MONDAY (2 + 2 + 1): 2x Standard, 2x Pauper, 1x Oathbreaker
  ('mon-standard-apac',      0,  9, 'APAC Prime',       'weekly_swiss', 'Standard Weekly Swiss', 'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',    true),
  ('mon-pauper-eu',          0, 18, 'Europe Prime',     'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',      NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',      true),
  ('mon-standard-na',        1,  1, 'Americas Prime',   'weekly_swiss', 'Standard Weekly Swiss', 'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',    true),
  ('mon-oathbreaker-na',     1,  2, 'Weekly Spotlight', 'weekly_swiss', 'Oathbreaker',           'oathbreaker', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Oathbreaker Champion', true),
  ('mon-pauper-na-late',     1,  3, 'Americas Late',    'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',      NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',      true),

  -- TUESDAY (2 + 2 + 1): 2x Pioneer, 2x Premodern, 1x Pauper Commander
  ('tue-pioneer-apac',       1,  9, 'APAC Prime',       'weekly_swiss', 'Pioneer Weekly Swiss',   'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-premodern-eu',       1, 18, 'Europe Prime',     'weekly_swiss', 'Premodern Weekly Swiss', 'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),
  ('tue-pioneer-na',         2,  1, 'Americas Prime',   'weekly_swiss', 'Pioneer Weekly Swiss',   'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-pauper-edh-na',      2,  2, 'Weekly Spotlight', 'weekly_swiss', 'Pauper Commander',       'paupercommander', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Commander Champion', true),
  ('tue-premodern-na-late',  2,  3, 'Americas Late',    'weekly_swiss', 'Premodern Weekly Swiss', 'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),

  -- WEDNESDAY (2 + 2 + 1): 2x Modern, 2x Legacy, 1x Penny Dreadful
  ('wed-modern-apac',        2,  9, 'APAC Prime',       'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion',         true),
  ('wed-legacy-eu',          2, 18, 'Europe Prime',     'weekly_swiss', 'Legacy Weekly Swiss', 'legacy', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion',         true),
  ('wed-modern-na',          3,  1, 'Americas Prime',   'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion',         true),
  ('wed-penny-na',           3,  2, 'Weekly Spotlight', 'weekly_swiss', 'Penny Dreadful',      'penny',  NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Penny Dreadful Champion', true),
  ('wed-legacy-na-late',     3,  3, 'Americas Late',    'weekly_swiss', 'Legacy Weekly Swiss', 'legacy', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion',         true),

  -- THURSDAY (2 + 2 + 1): 2x Pauper, 2x Pre-FIRE Modern, 1x PreDH
  ('thu-pauper-apac',        3,  9, 'APAC Prime',       'weekly_swiss', 'Pauper Weekly Swiss', 'pauper',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',          true),
  ('thu-prefire-eu',         3, 18, 'Europe Prime',     'weekly_swiss', 'Pre-FIRE Modern',     'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),
  ('thu-pauper-na',          4,  1, 'Americas Prime',   'weekly_swiss', 'Pauper Weekly Swiss', 'pauper',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',          true),
  ('thu-predh-na',           4,  2, 'Weekly Spotlight', 'weekly_swiss', 'PreDH',               'predh',           NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'PreDH Champion',           true),
  ('thu-prefire-na-late',    4,  3, 'Americas Late',    'weekly_swiss', 'Pre-FIRE Modern',     'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),

  -- FRIDAY: 3x Keeper Draft, 2x Phantom Draft, 1x Commander Bracket 3
  ('fri-draft-apac',         4,  9, 'APAC Prime',         'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),
  ('fri-phantom-draft-eu',   4, 18, 'Europe Prime',       'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-na',           5,  1, 'Americas Prime',     'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),
  ('fri-commander-b3-na',    5,  2, 'Bracket 3 · Friday', 'commander_bracket_showcase', 'Commander Bracket 3', 'commander',    3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('fri-phantom-draft-late', 5,  3, 'Americas Late',      'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-west',         5,  4, 'West Coast Night',   'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),

  -- SATURDAY: Commander B3 (11 AM ET), Standard Challenge (4 PM ET), Modern Challenge (8 PM ET),
  --           Commander B4 (9 PM ET), cEDH B5 (11 PM ET)
  ('sat-commander-b3-eu',    5, 16, 'Bracket 3 · EU/Morning', 'commander_bracket_showcase', 'Commander Bracket 3', 'commander', 3,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'Commander Bracket 3 Champion', true),
  ('sat-standard-weekend',   5, 21, 'Weekend Challenge',      'weekend_major_swiss',        'Standard Challenge',  'standard',  NULL, NULL, NULL, 500, 0, 250, 64, NULL, 0, 8, 128, 'Standard Challenge Champion',  true),
  ('sat-modern-na',          6,  1, 'Weekend Challenge',      'weekend_major_swiss',        'Modern Challenge',    'modern',    NULL, NULL, NULL, 500, 0, 250, 64, NULL, 0, 8, 128, 'Modern Challenge Champion',    true),
  ('sat-commander-b4-na',    6,  2, 'Bracket 4 · Saturday',   'commander_bracket_showcase', 'Commander Bracket 4', 'commander', 4,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sat-commander-b5-west',  6,  4, 'Bracket 5 · cEDH',       'commander_bracket_showcase', 'cEDH (Bracket 5)',    'commander', 5,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'cEDH Bracket 5 Champion',      true),

  -- SUNDAY: Vintage Challenge (11 AM ET / EU), Keeper Sealed (12 PM ET), CanLander (1 PM ET),
  --         Commander B4 (2 PM ET), cEDH B5 (5 PM ET), Vintage Challenge (8 PM ET / Americas),
  --         Commander B3 (10 PM ET)
  ('sun-vintage-eu',         6, 16, 'Weekend Challenge · EU', 'weekend_major_swiss',        'Vintage Challenge',          'vintage',             NULL, NULL, NULL, 500, 0, 250, 64, NULL,           0, 8, 128, 'Vintage Champion',             true),
  ('sun-sealed-challenge',   6, 17, 'Weekend Prime',          'sealed_challenge',           'Keeper Sealed Challenge',    'sealed',              NULL, NULL, NULL, 600, 0, 250, 64, 'play_booster', 6, 8,  64, 'Sealed Champion',              true),
  ('sun-canlander-eu',       6, 18, 'Europe Prime',           'weekly_swiss',               'Canadian Highlander Weekly', 'canadian-highlander', NULL, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Canadian Highlander Champion', true),
  ('sun-commander-b4',       6, 19, 'Bracket 4 · Afternoon',  'commander_bracket_showcase', 'Commander Bracket 4',        'commander',              4, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5',       6, 22, 'Bracket 5 · cEDH',       'commander_bracket_showcase', 'cEDH (Bracket 5)',           'commander',              5, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'cEDH Bracket 5 Champion',      true),
  ('sun-vintage-na',         0,  1, 'Weekend Challenge · US', 'weekend_major_swiss',        'Vintage Challenge',          'vintage',             NULL, NULL, NULL, 500, 0, 250, 64, NULL,           0, 8, 128, 'Vintage Champion',             true),
  ('sun-commander-b3-na',    0,  3, 'Bracket 3 · Americas',   'commander_bracket_showcase', 'Commander Bracket 3',        'commander',              3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 3 Champion', true)
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  flight_label = EXCLUDED.flight_label,
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  commander_bracket = EXCLUDED.commander_bracket,
  rotation_formats = EXCLUDED.rotation_formats,
  rotation_titles = EXCLUDED.rotation_titles,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  house_bonus_coins = EXCLUDED.house_bonus_coins,
  house_bonus_max_players = EXCLUDED.house_bonus_max_players,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- ---------------------------------------------------------------------------
-- 3. Dynamic DB-driven set picker helper (no hardcoded set arrays!)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.pick_weekly_limited_set(
  p_pool_mode text,
  p_week_idx integer,
  p_as_of date
) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  picked_code text;
BEGIN
  IF p_pool_mode = 'chaos' THEN
    RETURN 'CHAOS';
  ELSIF p_pool_mode = 'current_play' THEN
    -- Random set from the 10 most recently released flagship Standard play_booster expansions.
    SELECT code INTO picked_code
    FROM (
      SELECT upper(cs.code) AS code
      FROM app.card_set cs
      WHERE cs.set_type = 'expansion'
        AND cs.released_at IS NOT NULL
        AND cs.released_at <= p_as_of
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          WHERE upper(sp.set_code) = upper(cs.code)
            AND sp.active = true
            AND NOT sp.is_container
            AND sp.product_line = 'play_booster'
        )
      ORDER BY cs.released_at DESC
      LIMIT 10
    ) recent_ten
    ORDER BY md5('pool-play:' || p_week_idx::text || ':' || code)
    LIMIT 1;
    RETURN coalesce(picked_code, 'FDN');
  ELSIF p_pool_mode = 'flashback_draft' THEN
    -- Random non-Standard expansion/core/masters booster set (older than 3 years).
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
    ORDER BY md5('pool-flashback:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'KTK');
  ELSIF p_pool_mode = 'historical' THEN
    -- Random classic booster set released in 2005 or earlier (1993-2005).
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
    ORDER BY md5('pool-historical:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'RAV');
  ELSIF p_pool_mode = 'weird' THEN
    -- Random Un-set or weird/novelty booster set (funny / draft_innovation).
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('funny', 'draft_innovation')
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY md5('pool-weird:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'UNF');
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.pick_weekly_limited_set(text, integer, date)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Update materialize_collection_calendar_horizon with dynamic pools + >= 75% Preview Sealed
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

    -- Regular Weekly Core Slots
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
        eff_set_code := app.pick_weekly_limited_set('current_play', week_idx, target_date);
      ELSIF slot_row.event_kind = 'spotlight_flashback_draft' THEN
        eff_set_code := app.pick_weekly_limited_set('flashback_draft', week_idx, target_date);
      END IF;

      event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';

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

    -- 4 Weekly Random Wildcard Events (4 distinct days, 4 distinct events, open non-overlapping slot)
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

        wc_set_code := app.pick_weekly_limited_set(wc_row.set_code_mode, week_idx, target_date);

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

          -- At >= 75% spoiled, also run weekend Spoiler Preview Phantom Sealed (Sat & Sun, 6 packs of NEW).
          IF spoiled_pct >= 75 AND iso_dow IN (5, 6) THEN
            FOREACH sp_hour IN ARRAY ARRAY[19, 20, 23, 15] LOOP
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

-- ---------------------------------------------------------------------------
-- 5. Return `setName` (joined from app.card_set) in read_collection_event_calendar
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
    'setName', CASE
      WHEN upper(coalesce(o.set_code, '')) = 'CHAOS' THEN 'Chaos Mix'
      ELSE cs.name
    END,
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
  LEFT JOIN app.card_set cs ON upper(cs.code) = upper(o.set_code)
  WHERE o.starts_at >= window_from
    AND o.starts_at <= window_until;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 6. Purge future unstarted occurrences & re-materialize the 35-day horizon
-- ---------------------------------------------------------------------------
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
