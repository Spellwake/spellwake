-- Clean Uniform Event Titles, Mon-Thu Pauper/Legacy/Commander Swap,
-- Tightened Weird Set Pool, Wildcard Commander Flags, and 2HG Odd-Player Launch.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Update Weekly Core Schedule:
--    - Mon-Thu swap (Pauper 2x: Mon EU + Thu US; Legacy 2x: Wed US + Thu APAC;
--      Commander B3 added on Mon 10 PM ET + Wed 1 PM ET)
--    - Clean, uniform plain titles (no confusing "Challenge" / "Weekly Swiss" jargon)
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule SET enabled = false;

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- MONDAY: 2x Standard, 1x Pauper, 1x Oathbreaker, 1x Commander B3
  ('mon-standard-apac',      0,  9, 'APAC Prime',       'weekly_swiss',               'Standard',            'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',            true),
  ('mon-pauper-eu',          0, 18, 'Europe Prime',     'weekly_swiss',               'Pauper',              'pauper',      NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',              true),
  ('mon-standard-na',        1,  1, 'Americas Prime',   'weekly_swiss',               'Standard',            'standard',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Standard Champion',            true),
  ('mon-oathbreaker-na',     1,  2, 'Weekly Spotlight', 'weekly_swiss',               'Oathbreaker',         'oathbreaker', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Oathbreaker Champion',         true),
  ('mon-commander-b3-late',  1,  3, 'Americas Late',    'commander_bracket_showcase', 'Commander Bracket 3', 'commander',      3, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Commander Bracket 3 Champion', true),

  -- TUESDAY: 2x Pioneer, 2x Premodern, 1x Pauper Commander
  ('tue-pioneer-apac',       1,  9, 'APAC Prime',       'weekly_swiss', 'Pioneer',          'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-premodern-eu',       1, 18, 'Europe Prime',     'weekly_swiss', 'Premodern',        'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),
  ('tue-pioneer-na',         2,  1, 'Americas Prime',   'weekly_swiss', 'Pioneer',          'pioneer',         NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pioneer Champion',          true),
  ('tue-pauper-edh-na',      2,  2, 'Weekly Spotlight', 'weekly_swiss', 'Pauper Commander', 'paupercommander', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Commander Champion', true),
  ('tue-premodern-na-late',  2,  3, 'Americas Late',    'weekly_swiss', 'Premodern',        'premodern',       NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Premodern Champion',        true),

  -- WEDNESDAY: 2x Modern, 1x Commander B3, 1x Penny Dreadful, 1x Legacy
  ('wed-modern-apac',        2,  9, 'APAC Prime',       'weekly_swiss',               'Modern',              'modern',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion',              true),
  ('wed-commander-b3-eu',    2, 18, 'Europe Prime',     'commander_bracket_showcase', 'Commander Bracket 3', 'commander',    3, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('wed-modern-na',          3,  1, 'Americas Prime',   'weekly_swiss',               'Modern',              'modern',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Modern Champion',              true),
  ('wed-penny-na',           3,  2, 'Weekly Spotlight', 'weekly_swiss',               'Penny Dreadful',      'penny',     NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Penny Dreadful Champion',      true),
  ('wed-legacy-na-late',     3,  3, 'Americas Late',    'weekly_swiss',               'Legacy',              'legacy',    NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion',              true),

  -- THURSDAY: 1x Legacy, 2x Pre-FIRE Modern, 1x Pauper, 1x PreDH
  ('thu-legacy-apac',        3,  9, 'APAC Prime',       'weekly_swiss', 'Legacy',          'legacy',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Legacy Champion',          true),
  ('thu-prefire-eu',         3, 18, 'Europe Prime',     'weekly_swiss', 'Pre-FIRE Modern', 'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),
  ('thu-pauper-na',          4,  1, 'Americas Prime',   'weekly_swiss', 'Pauper',          'pauper',          NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pauper Champion',          true),
  ('thu-predh-na',           4,  2, 'Weekly Spotlight', 'weekly_swiss', 'PreDH',           'predh',           NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'PreDH Champion',           true),
  ('thu-prefire-na-late',    4,  3, 'Americas Late',    'weekly_swiss', 'Pre-FIRE Modern', 'pre-fire-modern', NULL, NULL, NULL, 500, 0, 150, 64, NULL, 0, 8, 64, 'Pre-FIRE Modern Champion', true),

  -- FRIDAY: 3x Keeper Draft, 2x Phantom Draft, 1x Commander Bracket 3
  ('fri-draft-apac',         4,  9, 'APAC Prime',       'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'Keeper Draft 3-0 Trophy',      true),
  ('fri-phantom-draft-eu',   4, 18, 'Europe Prime',     'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-na',           5,  1, 'Americas Prime',   'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'Keeper Draft 3-0 Trophy',      true),
  ('fri-commander-b3-na',    5,  2, 'Americas Prime',   'commander_bracket_showcase', 'Commander Bracket 3', 'commander',    3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('fri-phantom-draft-late', 5,  3, 'Americas Late',    'friday_night_draft',         'Phantom Draft',       'draft',     NULL, NULL, NULL, 600, 0, 200, 64, NULL,           0, 8, 64, 'Phantom Draft 3-0 Trophy',     true),
  ('fri-draft-west',         5,  4, 'West Coast Night', 'friday_night_draft',         'Keeper Draft',        'draft',     NULL, NULL, NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64, 'Keeper Draft 3-0 Trophy',      true),

  -- SATURDAY: Commander B3, Standard, Modern, Commander B4, cEDH B5
  ('sat-commander-b3-eu',    5, 16, 'Europe Prime',     'commander_bracket_showcase', 'Commander Bracket 3', 'commander', 3,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'Commander Bracket 3 Champion', true),
  ('sat-standard-weekend',   5, 21, 'Weekend Prime',    'weekend_major_swiss',        'Standard',            'standard',  NULL, NULL, NULL, 500, 0, 250, 64, NULL, 0, 8, 128, 'Standard Champion',            true),
  ('sat-modern-na',          6,  1, 'Americas Prime',   'weekend_major_swiss',        'Modern',              'modern',    NULL, NULL, NULL, 500, 0, 250, 64, NULL, 0, 8, 128, 'Modern Champion',              true),
  ('sat-commander-b4-na',    6,  2, 'Americas Prime',   'commander_bracket_showcase', 'Commander Bracket 4', 'commander', 4,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sat-commander-b5-west',  6,  4, 'West Coast Night', 'commander_bracket_showcase', 'cEDH (Bracket 5)',    'commander', 5,    NULL, NULL, 500, 0, 150, 64, NULL, 0, 8,  64, 'cEDH Bracket 5 Champion',      true),

  -- SUNDAY: Vintage (EU), Keeper Sealed, Canadian Highlander, Commander B4, cEDH B5, Vintage (US), Commander B3
  ('sun-vintage-eu',         6, 16, 'Europe Prime',     'weekend_major_swiss',        'Vintage',             'vintage',             NULL, NULL, NULL, 500, 0, 250, 64, NULL,           0, 8, 128, 'Vintage Champion',             true),
  ('sun-sealed-challenge',   6, 17, 'Weekend Prime',    'sealed_challenge',           'Keeper Sealed',       'sealed',              NULL, NULL, NULL, 600, 0, 250, 64, 'play_booster', 6, 8,  64, 'Keeper Sealed Champion',       true),
  ('sun-canlander-eu',       6, 18, 'Europe Prime',     'weekly_swiss',               'Canadian Highlander', 'canadian-highlander', NULL, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Canadian Highlander Champion', true),
  ('sun-commander-b4',       6, 19, 'Weekend Prime',    'commander_bracket_showcase', 'Commander Bracket 4', 'commander',              4, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5',       6, 22, 'Weekend Prime',    'commander_bracket_showcase', 'cEDH (Bracket 5)',    'commander',              5, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'cEDH Bracket 5 Champion',      true),
  ('sun-vintage-na',         0,  1, 'Americas Prime',   'weekend_major_swiss',        'Vintage',             'vintage',             NULL, NULL, NULL, 500, 0, 250, 64, NULL,           0, 8, 128, 'Vintage Champion',             true),
  ('sun-commander-b3-na',    0,  3, 'Americas Late',    'commander_bracket_showcase', 'Commander Bracket 3', 'commander',              3, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8,  64, 'Commander Bracket 3 Champion', true)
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
-- 2. Tighten `weird` set pool in app.pick_weekly_limited_set (no MH2/LTR!)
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
    -- Strictly weird/novelty sets: Un-sets (funny), Conspiracy, Battlebond, Mystery Booster, Jumpstart.
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE (
      cs.set_type = 'funny'
      OR upper(cs.code) IN ('CNS', 'CN2', 'BBD', 'MB1', 'MB2', 'MBC', 'JMP', 'J22', 'J25')
    )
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
-- 3. Propagate planechase_enabled & is_two_headed_giant on Wildcard Commander
--    events automatically via BEFORE INSERT trigger on app.event
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trg_apply_wildcard_event_flags() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.origin = 'system_scheduled' AND NEW.schedule_occurrence_key IS NOT NULL THEN
    IF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-planechase-%' THEN
      NEW.planechase_enabled := true;
    END IF;
    IF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-2hg-%' THEN
      NEW.is_two_headed_giant := true;
    END IF;
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS event_apply_wildcard_flags ON app.event;
CREATE TRIGGER event_apply_wildcard_flags
  BEFORE INSERT ON app.event
  FOR EACH ROW
  EXECUTE FUNCTION app.trg_apply_wildcard_event_flags();

-- ---------------------------------------------------------------------------
-- 4. Purge future unstarted occurrences & re-materialize the 35-day horizon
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
