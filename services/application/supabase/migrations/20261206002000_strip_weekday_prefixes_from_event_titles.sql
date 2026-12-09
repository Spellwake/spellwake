-- Remove redundant weekday prefixes (Monday..Sunday, Friday Night) from scheduled
-- Collection Play event titles, rotation titles, trophy titles, and already-materialized
-- calendar occurrences / unified system-scheduled events.

BEGIN;

-- 1. Clean canonical schedule definitions in app.collection_event_schedule.
UPDATE app.collection_event_schedule
SET
  title = CASE
    WHEN slot_key LIKE 'mon-pauper%' THEN 'Pauper Weekly Swiss'
    WHEN slot_key LIKE 'tue-standard%' THEN 'Standard Weekly Swiss'
    WHEN slot_key LIKE 'wed-premodern%' THEN 'Premodern Weekly Swiss'
    WHEN slot_key = 'wed-flashback-draft' THEN 'Spotlight Flashback Draft'
    WHEN slot_key LIKE 'thu-modern%' THEN 'Modern Weekly Swiss'
    WHEN slot_key LIKE 'fri-draft%' OR slot_key = 'fri-fnm-draft' THEN 'Keeper Draft'
    WHEN slot_key LIKE 'sat-major%' OR slot_key = 'sat-weekend-major' THEN 'Weekend Major Swiss'
    WHEN slot_key = 'sat-flashback-draft' THEN 'Spotlight Flashback Draft'
    WHEN slot_key = 'sun-commander-b3' THEN 'Commander Bracket 3'
    WHEN slot_key = 'sun-sealed-challenge' THEN 'Keeper Sealed Challenge'
    WHEN slot_key = 'sun-canlander-eu' THEN 'Canadian Highlander Weekly'
    WHEN slot_key = 'sun-commander-b4' THEN 'Commander Bracket 4'
    WHEN slot_key = 'sun-commander-b5' THEN 'cEDH (Bracket 5)'
    ELSE regexp_replace(
      title,
      '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
      '',
      'i'
    )
  END,
  rotation_titles = CASE
    WHEN rotation_titles IS NOT NULL THEN ARRAY(
      SELECT regexp_replace(
        t,
        '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
        '',
        'i'
      )
      FROM unnest(rotation_titles) AS t
    )
    ELSE NULL
  END,
  trophy_title = CASE
    WHEN slot_key LIKE 'mon-pauper%' THEN 'Pauper Champion'
    WHEN slot_key LIKE 'tue-standard%' THEN 'Standard Champion'
    WHEN slot_key LIKE 'wed-premodern%' THEN 'Premodern Champion'
    WHEN slot_key LIKE 'thu-modern%' THEN 'Modern Champion'
    WHEN slot_key = 'sun-sealed-challenge' THEN 'Sealed Champion'
    ELSE regexp_replace(
      trophy_title,
      '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
      '',
      'i'
    )
  END;

-- 2. Clean already-materialized scheduled occurrences.
UPDATE app.collection_scheduled_occurrence
SET
  title = regexp_replace(
    regexp_replace(
      title,
      '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
      '',
      'i'
    ),
    '^(Commander Bracket [0-9]|cEDH \(Bracket 5\))\s+Tournament$',
    '\1',
    'i'
  ),
  trophy_title = regexp_replace(
    trophy_title,
    '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
    '',
    'i'
  )
WHERE title ~* '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+'
   OR title ~* '^(Commander Bracket [0-9]|cEDH \(Bracket 5\))\s+Tournament$'
   OR trophy_title ~* '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+';

-- 3. Clean linked unified system_scheduled lobbies/events so header/lobby titles match immediately.
UPDATE app.event
SET
  title = regexp_replace(
    regexp_replace(
      title,
      '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
      '',
      'i'
    ),
    '^(Commander Bracket [0-9]|cEDH \(Bracket 5\))\s+Tournament$',
    '\1',
    'i'
  ),
  trophy_title = CASE
    WHEN trophy_title IS NOT NULL THEN regexp_replace(
      trophy_title,
      '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+',
      '',
      'i'
    )
    ELSE NULL
  END
WHERE origin = 'system_scheduled'
  AND (
    title ~* '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+'
    OR title ~* '^(Commander Bracket [0-9]|cEDH \(Bracket 5\))\s+Tournament$'
    OR (
      trophy_title IS NOT NULL
      AND trophy_title ~* '^(Monday|Tuesday|Wednesday|Thursday|Friday Night|Friday|Saturday|Sunday)\s+'
    )
  );

COMMIT;
