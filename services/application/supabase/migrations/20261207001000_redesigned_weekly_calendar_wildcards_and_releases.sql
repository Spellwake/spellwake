-- Redesigned Weekly League Calendar, 4 Weekly Random Wildcards,
-- >= 50% Spoiler Preview Drafts, and Release Thursday Takeover.
--
-- 1. Consistent Mixed-Format Core Schedule (no 4-week rotating Saturday Major):
--    - Mon (2+2+1): 2x Standard, 2x Pauper, 1x Oathbreaker (9 PM ET)
--    - Tue (2+2+1): 2x Pioneer, 2x Premodern, 1x Pauper Commander (9 PM ET)
--    - Wed (2+2+1): 2x Modern, 2x Legacy, 1x PreDH (9 PM ET)
--    - Thu (2+2+1): 2x Pauper, 2x Pre-FIRE Modern, 1x Penny Dreadful (9 PM ET)
--    - Fri: 3x Keeper Draft (APAC, Americas Prime, West Coast)
--           + 2x Phantom Draft (Europe Prime, Americas Late)
--           + 1x Commander Bracket 3 (9 PM ET)
--    - Sat: Commander B3 (11 AM ET), Flashback Draft (1 PM ET), Standard (4 PM ET),
--           Modern (8 PM ET), Flashback Draft (10 PM ET), Vintage (11 PM ET)
--    - Sun: Vintage (11 AM ET), Keeper Sealed (12 PM ET), CanLander (1 PM ET),
--           Commander B4 (2 PM ET), cEDH B5 (5 PM ET), Commander B3 (8 PM ET),
--           Commander B4 (10 PM ET), cEDH B5 (11 PM ET)
--
-- 2. 4 Weekly Random Wildcard Events (`app.collection_wildcard_pool`):
--    - Picks 4 distinct events per ISO week (no duplicates in the same week).
--    - Places them on 4 distinct days (max 1 per day) in an open, non-overlapping time slot.
--
-- 3. Spoiler Threshold (>= 50% spoiled):
--    - When an upcoming set in `app.automated_release_schedule` reaches
--      `spoiled_card_count * 2 >= expected_set_size`, automatically schedules
--      Spoiler Preview Draft (phantom) flights until Release Thursday.
--
-- 4. Release Thursday Takeover (`global_release_date - 8 days`):
--    - Clears normal recurring events & wildcards on Release Thursday and fills
--      the day exclusively with New Set Limited flights across global time zones.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Curated Weekly Wildcard Pool table
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.collection_wildcard_pool (
  pool_key text PRIMARY KEY CHECK (pool_key ~ '^[a-z0-9-]{3,64}$'),
  event_kind text NOT NULL CHECK (event_kind = ANY (ARRAY[
    'weekly_swiss'::text,
    'spotlight_flashback_draft'::text,
    'friday_night_draft'::text,
    'weekend_major_swiss'::text,
    'commander_bracket_showcase'::text,
    'sealed_challenge'::text,
    'quarterly_prerelease_two_headed_giant'::text
  ])),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  format_key text NOT NULL CHECK (length(btrim(format_key)) BETWEEN 1 AND 64),
  commander_bracket smallint CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5),
  set_code_mode text NOT NULL DEFAULT 'none' CHECK (set_code_mode IN ('none', 'chaos', 'current_play', 'flashback_draft')),
  entry_coins numeric(78,0) NOT NULL DEFAULT 500 CHECK (entry_coins >= 0 AND scale(entry_coins) = 0),
  burn_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (burn_coins >= 0 AND burn_coins <= entry_coins AND scale(burn_coins) = 0),
  house_bonus_coins numeric(78,0) NOT NULL DEFAULT 150 CHECK (house_bonus_coins >= 0 AND scale(house_bonus_coins) = 0),
  house_bonus_max_players smallint NOT NULL DEFAULT 64 CHECK (house_bonus_max_players BETWEEN 0 AND 256),
  required_product_kind text,
  required_product_qty smallint NOT NULL DEFAULT 0 CHECK (required_product_qty >= 0),
  min_players smallint NOT NULL DEFAULT 8 CHECK (min_players >= 2),
  max_players smallint NOT NULL DEFAULT 64 CHECK (max_players >= min_players),
  trophy_title text NOT NULL CHECK (length(btrim(trophy_title)) BETWEEN 1 AND 128),
  enabled boolean NOT NULL DEFAULT true
);

ALTER TABLE app.collection_wildcard_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.collection_wildcard_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.collection_wildcard_pool FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.collection_wildcard_pool TO authenticated, service_role;

DROP POLICY IF EXISTS authenticated_wildcard_pool_read ON app.collection_wildcard_pool;
CREATE POLICY authenticated_wildcard_pool_read ON app.collection_wildcard_pool
  FOR SELECT TO authenticated
  USING (true);

INSERT INTO app.collection_wildcard_pool (
  pool_key, event_kind, title, format_key, commander_bracket, set_code_mode,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players, trophy_title, enabled
) VALUES
  ('wildcard-chaos-draft',           'spotlight_flashback_draft',             'Chaos Draft',                   'draft',     NULL, 'chaos',           600, 0, 200, 64, 'play_booster',  3, 8, 64, 'Chaos Draft Champion',          true),
  ('wildcard-chaos-sealed',          'sealed_challenge',                      'Chaos Sealed',                  'sealed',    NULL, 'chaos',           600, 0, 250, 64, 'play_booster',  6, 8, 64, 'Chaos Sealed Champion',         true),
  ('wildcard-flashback-draft',       'spotlight_flashback_draft',             'Flashback Draft',               'draft',     NULL, 'flashback_draft', 600, 0, 200, 64, 'draft_booster', 3, 8, 64, 'Flashback Draft Champion',      true),
  ('wildcard-flashback-sealed',      'sealed_challenge',                      'Flashback Sealed',              'sealed',    NULL, 'flashback_draft', 600, 0, 250, 64, 'draft_booster', 6, 8, 64, 'Flashback Sealed Champion',     true),
  ('wildcard-2hg-sealed',            'quarterly_prerelease_two_headed_giant', 'Two-Headed Giant Sealed',       'sealed',    NULL, 'current_play',    600, 0, 250, 32, 'play_booster',  6, 4, 32, '2HG Sealed Champion',           true),
  ('wildcard-2hg-commander',         'commander_bracket_showcase',            'Two-Headed Giant Commander',    'commander',    3, 'none',            500, 0, 150, 64, NULL,            0, 4, 64, '2HG Commander Champion',        true),
  ('wildcard-planechase-commander',  'commander_bracket_showcase',            'Planechase Commander',          'commander',    3, 'none',            500, 0, 150, 64, NULL,            0, 8, 64, 'Planechase Champion',           true),
  ('wildcard-emperor-commander',     'commander_bracket_showcase',            'Emperor Commander',             'commander',    3, 'none',            500, 0, 150, 60, NULL,            0, 6, 60, 'Emperor Commander Champion',    true),
  ('wildcard-kingdoms-commander',    'commander_bracket_showcase',            'Kingdoms Commander',            'commander',    3, 'none',            500, 0, 150, 60, NULL,            0, 5, 60, 'Kingdoms Commander Champion',   true),
  ('wildcard-planechase-kingdoms',   'commander_bracket_showcase',            'Planechase Kingdoms Commander', 'commander',    3, 'none',            500, 0, 150, 60, NULL,            0, 5, 60, 'Planechase Kingdoms Champion',  true),
  ('wildcard-duel-commander',        'weekly_swiss',                          'Duel Commander',                'duel',      NULL, 'none',            500, 0, 150, 64, NULL,            0, 8, 64, 'Duel Commander Champion',       true),
  ('wildcard-old-school',            'weekly_swiss',                          'Old School 93/94',              'oldschool', NULL, 'none',            500, 0, 150, 64, NULL,            0, 8, 64, 'Old School 93/94 Champion',     true)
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
-- 2. Replace Weekly Core Schedule (`app.collection_event_schedule`)
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule SET enabled = false;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- =========================================================================
  -- MONDAY (2 + 2 + 1): 2x Standard, 2x Pauper, 1x Oathbreaker (9 PM ET)
  -- =========================================================================
  ('mon-standard-apac',      0,  9, 'APAC Prime',       'weekly_swiss', 'Standard Weekly Swiss', 'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',    true),
  ('mon-pauper-eu',          0, 18, 'Europe Prime',     'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',      NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',      true),
  ('mon-standard-na',        1,  1, 'Americas Prime',   'weekly_swiss', 'Standard Weekly Swiss', 'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',    true),
  ('mon-oathbreaker-na',     1,  2, 'Weekly Spotlight', 'weekly_swiss', 'Oathbreaker',           'oathbreaker', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Oathbreaker Champion', true),
  ('mon-pauper-na-late',     1,  3, 'Americas Late',    'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',      NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',      true),

  -- =========================================================================
  -- TUESDAY (2 + 2 + 1): 2x Pioneer, 2x Premodern, 1x Pauper Commander (9 PM ET)
  -- =========================================================================
  ('tue-pioneer-apac',       1,  9, 'APAC Prime',       'weekly_swiss', 'Pioneer Weekly Swiss',   'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-premodern-eu',       1, 18, 'Europe Prime',     'weekly_swiss', 'Premodern Weekly Swiss', 'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),
  ('tue-pioneer-na',         2,  1, 'Americas Prime',   'weekly_swiss', 'Pioneer Weekly Swiss',   'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-pauper-edh-na',      2,  2, 'Weekly Spotlight', 'weekly_swiss', 'Pauper Commander',       'paupercommander', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Commander Champion', true),
  ('tue-premodern-na-late',  2,  3, 'Americas Late',    'weekly_swiss', 'Premodern Weekly Swiss', 'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),

  -- =========================================================================
  -- WEDNESDAY (2 + 2 + 1): 2x Modern, 2x Legacy, 1x PreDH (9 PM ET)
  -- =========================================================================
  ('wed-modern-apac',        2,  9, 'APAC Prime',       'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion', true),
  ('wed-legacy-eu',          2, 18, 'Europe Prime',     'weekly_swiss', 'Legacy Weekly Swiss', 'legacy', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion', true),
  ('wed-modern-na',          3,  1, 'Americas Prime',   'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion', true),
  ('wed-predh-na',           3,  2, 'Weekly Spotlight', 'weekly_swiss', 'PreDH',               'predh',  NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'PreDH Champion',  true),
  ('wed-legacy-na-late',     3,  3, 'Americas Late',    'weekly_swiss', 'Legacy Weekly Swiss', 'legacy', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion', true),

  -- =========================================================================
  -- THURSDAY (2 + 2 + 1): 2x Pauper, 2x Pre-FIRE Modern, 1x Penny Dreadful (9 PM ET)
  -- =========================================================================
  ('thu-pauper-apac',        3,  9, 'APAC Prime',       'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',          true),
  ('thu-prefire-eu',         3, 18, 'Europe Prime',     'weekly_swiss', 'Pre-FIRE Modern',       'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),
  ('thu-pauper-na',          4,  1, 'Americas Prime',   'weekly_swiss', 'Pauper Weekly Swiss',   'pauper',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',          true),
  ('thu-penny-na',           4,  2, 'Weekly Spotlight', 'weekly_swiss', 'Penny Dreadful',        'penny',           NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Penny Dreadful Champion',  true),
  ('thu-prefire-na-late',    4,  3, 'Americas Late',    'weekly_swiss', 'Pre-FIRE Modern',       'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),

  -- =========================================================================
  -- FRIDAY: 3x Keeper Draft, 2x Phantom Draft, 1x Commander Bracket 3 (9 PM ET)
  -- =========================================================================
  ('fri-draft-apac',         4,  9, 'APAC Prime',         'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),
  ('fri-phantom-draft-eu',   4, 18, 'Europe Prime',       'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-na',           5,  1, 'Americas Prime',     'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),
  ('fri-commander-b3-na',    5,  2, 'Bracket 3 · Friday', 'commander_bracket_showcase', 'Commander Bracket 3', 'commander',    3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('fri-phantom-draft-late', 5,  3, 'Americas Late',      'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-west',         5,  4, 'West Coast Night',   'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy',         true),

  -- =========================================================================
  -- SATURDAY: Commander B3, Flashback Draft (x2), Standard, Modern, Vintage
  -- =========================================================================
  ('sat-commander-b3-eu',    5, 16, 'Bracket 3 · EU/Morning', 'commander_bracket_showcase', 'Commander Bracket 3',       'commander', 3,    NULL, NULL, 500, 0, 150, 64, NULL,            0, 8,  64, 'Commander Bracket 3 Champion', true),
  ('sat-flashback-draft',    5, 18, 'Weekend Prime',          'spotlight_flashback_draft',  'Spotlight Flashback Draft', 'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'draft_booster', 3, 8,  64, 'Flashback Draft 3-0 Trophy',   true),
  ('sat-standard-weekend',   5, 21, 'Weekend Americas',       'weekend_major_swiss',        'Standard Weekend Swiss',    'standard',  NULL, NULL, NULL, 500, 0, 250, 64, NULL,            0, 8, 128, 'Standard Weekend Champion',    true),
  ('sat-modern-na',          6,  1, 'Americas Prime',         'weekend_major_swiss',        'Modern Weekend Swiss',      'modern',    NULL, NULL, NULL, 500, 0, 250, 64, NULL,            0, 8, 128, 'Modern Weekend Champion',      true),
  ('sat-flashback-na-late',  6,  3, 'Americas Late',          'spotlight_flashback_draft',  'Spotlight Flashback Draft', 'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'draft_booster', 3, 8,  64, 'Flashback Draft 3-0 Trophy',   true),
  ('sat-vintage-west',       6,  4, 'West Coast Night',       'weekend_major_swiss',        'Vintage Weekend Swiss',     'vintage',   NULL, NULL, NULL, 500, 0, 250, 64, NULL,            0, 8, 128, 'Vintage Champion',             true),

  -- =========================================================================
  -- SUNDAY: Vintage (EU/Morning), Keeper Sealed, CanLander, Commander B3/B4/B5
  -- =========================================================================
  ('sun-vintage-eu',         6, 16, 'Weekend Early',          'weekend_major_swiss',        'Vintage Weekend Swiss',      'vintage',             NULL, NULL, NULL, 500, 0, 250, 64, NULL,           0, 8, 128, 'Vintage Champion',             true),
  ('sun-sealed-challenge',   6, 17, 'Weekend Prime',          'sealed_challenge',           'Keeper Sealed Challenge',    'sealed',              NULL, NULL, NULL, 600, 0, 250, 64, 'play_booster', 6, 8,  64, 'Sealed Champion',              true),
  ('sun-canlander-eu',       6, 18, 'Europe Prime',           'weekly_swiss',               'Canadian Highlander Weekly', 'canadian-highlander', NULL, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Canadian Highlander Champion', true),
  ('sun-commander-b4',       6, 19, 'Bracket 4 · Afternoon',  'commander_bracket_showcase', 'Commander Bracket 4',        'commander',              4, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5',       6, 22, 'Bracket 5 · cEDH',       'commander_bracket_showcase', 'cEDH (Bracket 5)',           'commander',              5, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'cEDH Bracket 5 Champion',      true),
  ('sun-commander-b3-na',    0,  1, 'Bracket 3 · Americas',   'commander_bracket_showcase', 'Commander Bracket 3',        'commander',              3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 3 Champion', true),
  ('sun-commander-b4-late',  0,  3, 'Bracket 4 · Late',       'commander_bracket_showcase', 'Commander Bracket 4',        'commander',              4, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5-west',  0,  4, 'Bracket 5 · West Coast', 'commander_bracket_showcase', 'cEDH (Bracket 5)',           'commander',              5, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'cEDH Bracket 5 Champion',      true)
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
-- 3. Update materialize_collection_calendar_horizon:
--    - Release Thursday Takeover (clears normal schedule on global_release_date - 8)
--    - >= 50% Spoiler Preview Draft trigger
--    - 4 Weekly Random Wildcards (4 distinct days, 4 distinct events, open non-overlapping slot)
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
  wc_placed boolean;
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
      -- Clear any unstarted regular occurrences on Release Thursday so the new set owns the day.
      DELETE FROM app.collection_scheduled_occurrence o
      WHERE (o.starts_at AT TIME ZONE 'UTC')::date = target_date
        AND o.state = 'scheduled'
        AND o.event_kind NOT IN (
          'quarterly_prerelease_sealed',
          'quarterly_prerelease_draft',
          'quarterly_prerelease_two_headed_giant'
        );

      safe_set_name := left(takeover_rel.set_name, 120);

      -- All-day Release Thursday Limited Takeover across APAC, Europe, and Americas!
      -- APAC Prerelease Sealed (09:00 UTC)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-sealed-apac:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
        (target_date::timestamp + interval '9 hours') AT TIME ZONE 'UTC',
        'Release Day · APAC', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
        upper(takeover_rel.set_code) || ' Release Champion'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;

      -- Europe Prerelease Sealed (18:00 UTC)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-sealed-eu:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
        (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC',
        'Release Day · Europe', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
        upper(takeover_rel.set_code) || ' Release Champion'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;

      -- Europe/Americas Launch Keeper Draft (21:00 UTC)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-draft-mid:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
        (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC',
        'Release Day · Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
        upper(takeover_rel.set_code) || ' Launch Draft Trophy'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;

      -- Americas Prime Prerelease Sealed (next day 01:00 UTC = Thu 8 PM ET)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-sealed-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
        ((target_date + 1)::timestamp + interval '1 hour') AT TIME ZONE 'UTC',
        'Release Day · Americas', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
        upper(takeover_rel.set_code) || ' Release Champion'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;

      -- Americas 2HG Prerelease (next day 02:00 UTC = Thu 9 PM ET)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-2hg-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_two_headed_giant', safe_set_name || ' 2HG Prerelease', 'sealed', takeover_rel.set_code,
        ((target_date + 1)::timestamp + interval '2 hours') AT TIME ZONE 'UTC',
        'Release Day · 2HG', NULL, 600, 0, 250, 32, 'prerelease_pack', 1, 4, 32,
        upper(takeover_rel.set_code) || ' 2HG Release Champion'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;

      -- Americas Late Launch Draft (next day 03:00 UTC = Thu 10 PM ET)
      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        'release-takeover-draft-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
        NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
        ((target_date + 1)::timestamp + interval '3 hours') AT TIME ZONE 'UTC',
        'Release Day · Late Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
        upper(takeover_rel.set_code) || ' Launch Draft Trophy'
      ) ON CONFLICT (idempotency_key) DO NOTHING;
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
        -- Candidate prime UTC hours that stay on the same UTC & EST calendar day (10 AM, 3 PM, 5 PM, 6 PM ET).
        SELECT array_agg(h ORDER BY md5('wc-hour:' || week_idx::text || ':' || iso_dow::text || ':' || h::text))
        INTO wc_hours
        FROM unnest(ARRAY[15, 20, 22, 23]) AS h;

        wc_set_code := CASE wc_row.set_code_mode
          WHEN 'chaos' THEN 'CHAOS'
          WHEN 'current_play' THEN play_sets[mod(abs(week_idx), cardinality(play_sets)) + 1]
          WHEN 'flashback_draft' THEN flashback_sets[mod(abs(week_idx), cardinality(flashback_sets)) + 1]
          ELSE NULL
        END;

        wc_placed := false;
        FOREACH wc_hour IN ARRAY wc_hours LOOP
          wc_ts := (target_date::timestamp + make_interval(hours => wc_hour)) AT TIME ZONE 'UTC';
          -- Guarantee zero overlap with any scheduled event's 30-minute window.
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
            wc_placed := true;
            EXIT;
          END IF;
        END LOOP;
      END IF;
    END IF;

    -- -----------------------------------------------------------------------
    -- Release Calendar: >= 50% Spoiler Preview Drafts & Prerelease Fri-Sun
    -- -----------------------------------------------------------------------
    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      -- Kick off Spoiler Preview Draft once >= 50% of the set is spoiled!
      IF rel_row.phase = 'spoiler_phantom_preview'
         AND rel_row.expected_set_size > 0
         AND (rel_row.spoiled_card_count * 2) >= rel_row.expected_set_size
         AND target_date < (rel_row.global_release_date - 8)
         AND iso_dow IN (3, 5, 6) THEN
        event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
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
            'spoiler-preview-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
            NULL,
            'quarterly_prerelease_draft',
            safe_set_name || ' Spoiler Preview Draft',
            'draft',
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
            upper(rel_row.set_code) || ' Spoiler Preview Trophy'
          ) ON CONFLICT (idempotency_key) DO NOTHING;
          GET DIAGNOSTICS row_added = ROW_COUNT;
          inserted_count := inserted_count + row_added;
        END IF;
      END IF;

      -- Prerelease Fri-Sun (days global_release_date - 7 through -5; Release Thu is handled above).
      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 7) AND (rel_row.global_release_date - 5) THEN
        event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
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
        END IF;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

-- ---------------------------------------------------------------------------
-- 4. Purge future unstarted occurrences & re-materialize the full 35-day horizon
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
