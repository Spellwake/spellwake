-- Add Tiny Leaders Reborn (`tlr`) to the weekly Collection Play schedule at
-- Sunday 4:00 PM ET (`America/New_York` 16:00 — 1:00 PM PT / 9:00 PM UK / 10:00 PM CET;
-- 21:00 UTC EST / 20:00 UTC EDT) and re-materialize the 35-day event calendar horizon.

BEGIN;

INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES ('tlr', 'Tiny Leaders Reborn', 1, 0)
ON CONFLICT (key) DO NOTHING;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, anchor_tz, anchor_weekday, anchor_hour,
  flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES (
  'sun-tlr-pm', 6, 21, 'America/New_York', 6, 16,
  'Weekend Prime', 'weekly_swiss', 'Tiny Leaders Reborn', 'tlr',
  NULL, NULL, NULL,
  500, 0, 150, 64,
  NULL, 0,
  8, 64, 'Tiny Leaders Reborn Champion', true
)
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  anchor_tz = EXCLUDED.anchor_tz,
  anchor_weekday = EXCLUDED.anchor_weekday,
  anchor_hour = EXCLUDED.anchor_hour,
  flight_label = EXCLUDED.flight_label,
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  commander_bracket = EXCLUDED.commander_bracket,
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

-- Reset unjoined future system-scheduled events and re-materialize the full 35-day horizon.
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
