-- Add Americas evening (03:00 UTC = 10 PM EST / 7 PM PST) and West Coast late-night
-- (06:00 UTC = 1 AM EST / 10 PM PST) League event flights across weekdays and weekends,
-- including Friday-night Americas FNM Keeper Drafts and Saturday-night Weekend Majors.
BEGIN;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- Monday: Pauper late-evening + West Coast night flights
  ('mon-pauper-na-late', 0, 3, 'Americas Late',    'weekly_swiss', 'Pauper Weekly Swiss',    'pauper',    NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),
  ('mon-pauper-west',    0, 6, 'West Coast Night', 'weekly_swiss', 'Pauper Weekly Swiss',    'pauper',    NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Pauper Champion', true),

  -- Tuesday: Standard late-evening + West Coast night flights
  ('tue-standard-na-late', 1, 3, 'Americas Late',    'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),
  ('tue-standard-west',    1, 6, 'West Coast Night', 'weekly_swiss', 'Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Standard Champion', true),

  -- Wednesday: Premodern late-evening + West Coast night flights
  ('wed-premodern-na-late', 2, 3, 'Americas Late',    'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),
  ('wed-premodern-west',    2, 6, 'West Coast Night', 'weekly_swiss', 'Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Premodern Champion', true),

  -- Thursday: Modern late-evening + West Coast night flights
  ('thu-modern-na-late', 3, 3, 'Americas Late',    'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),
  ('thu-modern-west',    3, 6, 'West Coast Night', 'weekly_swiss', 'Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Modern Champion', true),

  -- Friday: Keeper Draft late-evening + West Coast night flights
  ('fri-draft-na-late', 4, 3, 'Americas Late',    'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-west',    4, 6, 'West Coast Night', 'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),

  -- Saturday early UTC = Friday night Americas FNM Keeper Drafts (8 PM EST, 10 PM EST, 10 PM PST)
  ('sat-fnm-na',      5, 1, 'Americas Prime',   'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('sat-fnm-na-late', 5, 3, 'Americas Late',    'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('sat-fnm-west',    5, 6, 'West Coast Night', 'friday_night_draft', 'Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),

  -- Sunday early UTC = Saturday night Americas Weekend Major (10 PM EST) + West Coast Flashback Draft (10 PM PST)
  (
    'sun-major-night', 6, 3, 'Americas Late', 'weekend_major_swiss', 'Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Legacy Major', 'Pioneer Major', 'Premodern Major', 'Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),
  (
    'sun-flashback-west', 6, 6, 'West Coast Night', 'spotlight_flashback_draft', 'Spotlight Flashback Draft', 'draft', NULL,
    NULL, NULL,
    600, 200, 'draft_booster', 3, 8, 64, 'Flashback Draft 3-0 Trophy', true
  )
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

SELECT app.materialize_collection_calendar_horizon(14);

COMMIT;
