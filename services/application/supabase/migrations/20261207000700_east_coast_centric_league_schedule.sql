-- Fix UTC off-by-one weekday bug on Americas evening/night League flights and
-- align the weekly calendar to an East Coast-centric cadence that cleanly serves
-- Europe (midday ET / evening CET), US East (evening ET), and US West (late ET /
-- evening PST) on the exact same calendar day with zero cross-day bleed-over.
--
-- Schedule anchor (EST = UTC-5, PST = UTC-8, CET = UTC+1, AEST = UTC+10):
--   Monday    = Pauper Weekly Swiss        (APAC 09:00 / EU 18:00 Mon UTC; US 01:00 / 03:00 / 04:00 Tue UTC)
--   Tuesday   = Standard Weekly Swiss      (APAC 09:00 / EU 18:00 Tue UTC; US 01:00 / 03:00 / 04:00 Wed UTC)
--   Wednesday = Premodern Weekly Swiss     (APAC 09:00 / EU 18:00 Wed UTC; US 01:00 / 03:00 / 04:00 Thu UTC)
--   Thursday  = Modern Weekly Swiss        (APAC 09:00 / EU 18:00 Thu UTC; US 01:00 / 03:00 / 04:00 Fri UTC)
--   Friday    = FNM Keeper Draft & B3 EDH  (APAC 09:00 / EU 18:00 Fri UTC; US 01:00 / 02:00 B3 / 03:00 / 04:00 Sat UTC)
--   Saturday  = Weekend Major & Flashback  (16/18/21 Sat UTC; US 01:00 / 03:00 / 04:00 Sun UTC)
--   Sunday    = Commander Day & Sealed     (16/17/18/19/22 Sun UTC; US 01:00 / 03:00 / 04:00 Mon UTC)

BEGIN;

-- Disable all legacy schedule rows first so obsolete/misaligned slot_keys cannot linger.
UPDATE app.collection_event_schedule SET enabled = false;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- =========================================================================
  -- MONDAY: Pauper Weekly Swiss
  -- =========================================================================
  ('mon-pauper-apac',    0,  9, 'APAC Prime',       'weekly_swiss', 'Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),
  ('mon-pauper-eu',      0, 18, 'Europe Prime',     'weekly_swiss', 'Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),
  ('mon-pauper-na',      1,  1, 'Americas Prime',   'weekly_swiss', 'Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),
  ('mon-pauper-na-late', 1,  3, 'Americas Late',    'weekly_swiss', 'Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),
  ('mon-pauper-west',    1,  4, 'West Coast Night', 'weekly_swiss', 'Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),

  -- =========================================================================
  -- TUESDAY: Standard Weekly Swiss
  -- =========================================================================
  ('tue-standard-apac',    1,  9, 'APAC Prime',       'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),
  ('tue-standard-eu',      1, 18, 'Europe Prime',     'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),
  ('tue-standard-na',      2,  1, 'Americas Prime',   'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),
  ('tue-standard-na-late', 2,  3, 'Americas Late',    'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),
  ('tue-standard-west',    2,  4, 'West Coast Night', 'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),

  -- =========================================================================
  -- WEDNESDAY: Premodern Weekly Swiss
  -- =========================================================================
  ('wed-premodern-apac',    2,  9, 'APAC Prime',       'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),
  ('wed-premodern-eu',      2, 18, 'Europe Prime',     'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),
  ('wed-premodern-na',      3,  1, 'Americas Prime',   'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),
  ('wed-premodern-na-late', 3,  3, 'Americas Late',    'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),
  ('wed-premodern-west',    3,  4, 'West Coast Night', 'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),

  -- =========================================================================
  -- THURSDAY: Modern Weekly Swiss
  -- =========================================================================
  ('thu-modern-apac',    3,  9, 'APAC Prime',       'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),
  ('thu-modern-eu',      3, 18, 'Europe Prime',     'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),
  ('thu-modern-na',      4,  1, 'Americas Prime',   'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),
  ('thu-modern-na-late', 4,  3, 'Americas Late',    'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),
  ('thu-modern-west',    4,  4, 'West Coast Night', 'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),

  -- =========================================================================
  -- FRIDAY: FNM Keeper Draft
  -- =========================================================================
  ('fri-draft-apac',    4,  9, 'APAC Prime',       'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-eu',        4, 18, 'Europe Prime',          'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-na',        5,  1, 'Americas Prime',        'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-commander-b3-na', 5,  2, 'Bracket 3 · Friday',    'commander_bracket_showcase', 'Commander Bracket 3', 'commander',    3, NULL, NULL, 500,  75, NULL,           0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('fri-draft-na-late',   5,  3, 'Americas Late',         'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-west',      5,  4, 'West Coast Night',      'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),

  -- =========================================================================
  -- SATURDAY: Weekend Major Swiss & Spotlight Flashback Draft
  -- =========================================================================
  (
    'sat-major-early', 5, 16, 'Weekend Early', 'weekend_major_swiss', 'Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Legacy Major', 'Pioneer Major', 'Premodern Major', 'Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),
  (
    'sat-flashback-draft', 5, 18, 'Weekend Prime', 'spotlight_flashback_draft', 'Spotlight Flashback Draft', 'draft', NULL,
    NULL, NULL, 600, 200, 'draft_booster', 3, 8, 64, 'Flashback Draft 3-0 Trophy', true
  ),
  (
    'sat-major-late', 5, 21, 'Weekend Americas', 'weekend_major_swiss', 'Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Legacy Major', 'Pioneer Major', 'Premodern Major', 'Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),
  (
    'sat-major-na', 6, 1, 'Americas Prime', 'weekend_major_swiss', 'Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Legacy Major', 'Pioneer Major', 'Premodern Major', 'Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),
  (
    'sat-flashback-na-late', 6, 3, 'Americas Late', 'spotlight_flashback_draft', 'Spotlight Flashback Draft', 'draft', NULL,
    NULL, NULL, 600, 200, 'draft_booster', 3, 8, 64, 'Flashback Draft 3-0 Trophy', true
  ),
  (
    'sat-major-west', 6, 4, 'West Coast Night', 'weekend_major_swiss', 'Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Legacy Major', 'Pioneer Major', 'Premodern Major', 'Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),

  -- =========================================================================
  -- SUNDAY: Commander Day (Brackets 3, 4, 5), Keeper Sealed & CanLander
  -- =========================================================================
  ('sun-commander-b3',      6, 16, 'Bracket 3 · EU/Morning', 'commander_bracket_showcase', 'Commander Bracket 3',        'commander',           3, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('sun-sealed-challenge',  6, 17, 'Weekend Prime',          'sealed_challenge',           'Keeper Sealed Challenge',    'sealed',           NULL, NULL, NULL, 600, 200, 'play_booster', 6, 8, 64, 'Sealed Champion', true),
  ('sun-canlander-eu',      6, 18, 'Europe Prime',           'weekly_swiss',               'Canadian Highlander Weekly', 'canadian-highlander', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Canadian Highlander Champion', true),
  ('sun-commander-b4',      6, 19, 'Bracket 4 · Afternoon',  'commander_bracket_showcase', 'Commander Bracket 4',        'commander',           4, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5',      6, 22, 'Bracket 5 · cEDH',       'commander_bracket_showcase', 'cEDH (Bracket 5)',           'commander',           5, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'cEDH Bracket 5 Champion', true),
  ('sun-commander-b3-na',   0,  1, 'Bracket 3 · Americas',   'commander_bracket_showcase', 'Commander Bracket 3',        'commander',           3, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('sun-commander-b4-late', 0,  3, 'Bracket 4 · Late',       'commander_bracket_showcase', 'Commander Bracket 4',        'commander',           4, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5-west', 0,  4, 'Bracket 5 · West Coast', 'commander_bracket_showcase', 'cEDH (Bracket 5)',           'commander',           5, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'cEDH Bracket 5 Champion', true)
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
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- Purge future unstarted scheduled occurrences (with no signups) so the calendar
-- cleanly reflects the corrected East Coast-centric schedule immediately.
DELETE FROM app.collection_scheduled_occurrence o
WHERE o.starts_at > clock_timestamp()
  AND o.schedule_id IS NOT NULL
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
