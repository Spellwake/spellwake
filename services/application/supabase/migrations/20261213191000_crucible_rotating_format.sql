-- Spellwake Crucible rotating 60-card constructed format:
-- 1. Seed `crucible` (`Crucible`) in `app.format`.
-- 2. Admit `crucible` in 1v1 Constructed Ranked/Open Play policy functions & `import_ai_pool_deck_v2`.
-- 3. Populate Season 1 (`THS`, `BNG`, `JOU`, `LRW`, `MOR`, `SHM`, `EVE`, `M12`; 0 bans) card legality.
-- 4. Schedule 3 weekly Mon / Tue / Fri Crucible Swiss events with zero open-window overlaps.
BEGIN;

-- 1. Register Crucible format.
INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES ('crucible', 'Crucible', 1, 0)
ON CONFLICT (key) DO UPDATE SET name = EXCLUDED.name;

-- 2. Admit `crucible` in native room policy, countdown qualification regexes, and AI pool importer.
DO $patch_crucible_functions$
DECLARE
  fn_src text;
BEGIN
  fn_src := replace(
    pg_get_functiondef('app.native_room_policy_before_commander(jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  IF position('''crucible''' IN fn_src) = 0
     AND position('''pre-fire-modern'',' IN fn_src) > 0 THEN
    fn_src := replace(
      fn_src,
      '''pre-fire-modern'',',
      '''pre-fire-modern'', ''crucible'','
    );
    EXECUTE fn_src;
  END IF;

  fn_src := replace(
    pg_get_functiondef('app.qualify_native_room_before_commander(uuid,uuid,uuid,jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  IF position('|crucible|' IN fn_src) = 0
     AND position('|pre-fire-modern|canadian-highlander|' IN fn_src) > 0 THEN
    fn_src := replace(
      fn_src,
      '|pre-fire-modern|canadian-highlander|',
      '|pre-fire-modern|crucible|canadian-highlander|'
    );
    EXECUTE fn_src;
  END IF;

  fn_src := replace(
    pg_get_functiondef('app.qualify_native_room_command(uuid,uuid,uuid,jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  IF position('|crucible|' IN fn_src) = 0
     AND position('|pre-fire-modern|canadian-highlander|' IN fn_src) > 0 THEN
    fn_src := replace(
      fn_src,
      '|pre-fire-modern|canadian-highlander|',
      '|pre-fire-modern|crucible|canadian-highlander|'
    );
    EXECUTE fn_src;
  END IF;

  fn_src := replace(
    pg_get_functiondef('app.import_ai_pool_deck_v2(jsonb,uuid,uuid)'::regprocedure),
    chr(13),
    ''
  );
  IF position('''crucible''' IN fn_src) = 0
     AND position('''pre-fire-modern'', ''future''' IN fn_src) > 0 THEN
    fn_src := replace(
      fn_src,
      '''pre-fire-modern'', ''future''',
      '''pre-fire-modern'', ''crucible'', ''future'''
    );
    EXECUTE fn_src;
  END IF;
END $patch_crucible_functions$;

-- 3. Populate Season 1 Crucible legality (`THS`, `BNG`, `JOU`, `LRW`, `MOR`, `SHM`, `EVE`, `M12`; 0 bans)
--    respecting `guard_reference_dictionary` immutability on match-referenced revisions.
DO $seed_crucible_legality$
DECLARE
  v_crucible_fmt uuid;
  v_latest_rev uuid;
  v_target_rev uuid;
BEGIN
  SELECT id INTO v_crucible_fmt FROM app.format WHERE key = 'crucible';
  IF v_crucible_fmt IS NULL THEN
    RETURN;
  END IF;

  SELECT lr.id INTO v_latest_rev
  FROM app.legality_revision lr
  WHERE EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id)
  ORDER BY lr.effective_at DESC, lr.imported_at DESC, lr.id DESC
  LIMIT 1;

  IF v_latest_rev IS NULL THEN
    RETURN;
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.card_legality
    WHERE format_id = v_crucible_fmt AND legality_revision_id = v_latest_rev
  ) THEN
    RETURN;
  END IF;

  PERFORM set_config('statement_timeout', '120000', true);

  IF EXISTS (SELECT 1 FROM app.match WHERE legality_revision_id = v_latest_rev) THEN
    INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
    VALUES ('crucible:2027-q1-s1-inaugural', statement_timestamp(), statement_timestamp())
    RETURNING id INTO v_target_rev;

    INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
    SELECT cl.definition_id, cl.format_id, v_target_rev, cl.status
    FROM app.card_legality cl
    WHERE cl.legality_revision_id = v_latest_rev
    ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;

    INSERT INTO app.format_card_points (format_id, legality_revision_id, definition_id, points)
    SELECT fcp.format_id, v_target_rev, fcp.definition_id, fcp.points
    FROM app.format_card_points fcp
    WHERE fcp.legality_revision_id = v_latest_rev
    ON CONFLICT (format_id, legality_revision_id, definition_id) DO NOTHING;
  ELSE
    v_target_rev := v_latest_rev;
  END IF;

  INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
  SELECT DISTINCT
    d.id,
    v_crucible_fmt,
    v_target_rev,
    'legal' AS status
  FROM app.printing p
  JOIN app.card_set cs ON cs.id = p.set_id
  JOIN app.card_definition d ON d.id = p.definition_id
  WHERE upper(coalesce(cs.code, '')) IN ('THS', 'BNG', 'JOU', 'LRW', 'MOR', 'SHM', 'EVE', 'M12')
    AND coalesce(d.type_line, '') NOT IN ('Card', 'Card // Card', '')
    AND coalesce(d.type_line, '') NOT LIKE 'Token %'
    AND coalesce(d.type_line, '') NOT LIKE 'Emblem%'
    AND coalesce(d.type_line, '') NOT LIKE 'Plane — %'
    AND coalesce(d.type_line, '') NOT LIKE 'Phenomenon%'
    AND coalesce(d.type_line, '') NOT LIKE 'Scheme%'
    AND coalesce(d.type_line, '') NOT LIKE 'Vanguard%'
  ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;
END $seed_crucible_legality$;

-- 4. Schedule 3 weekly Mon / Tue / Fri Crucible Swiss events (zero overlap with existing core/wildcard slots).
INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players,
  trophy_title, enabled, anchor_tz, anchor_weekday, anchor_hour
) VALUES
  (
    'mon-crucible-eu', 0, 17, 'Europe Prime', 'weekly_swiss',
    'Crucible', 'crucible',
    500, 0, 150, 64, NULL, 0, 4, 64,
    'Crucible Champion', true, 'Europe/Berlin', 0, 18
  ),
  (
    'tue-crucible-west', 2, 4, 'West Coast & APAC', 'weekly_swiss',
    'Crucible', 'crucible',
    500, 0, 150, 64, NULL, 0, 4, 64,
    'Crucible Champion', true, 'America/New_York', 1, 23
  ),
  (
    'fri-crucible-na', 5, 0, 'Americas Prime', 'weekly_swiss',
    'Crucible', 'crucible',
    500, 0, 150, 64, NULL, 0, 4, 64,
    'Crucible Champion', true, 'America/New_York', 4, 19
  )
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  flight_label = EXCLUDED.flight_label,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  enabled = EXCLUDED.enabled,
  anchor_tz = EXCLUDED.anchor_tz,
  anchor_weekday = EXCLUDED.anchor_weekday,
  anchor_hour = EXCLUDED.anchor_hour;

SELECT app.materialize_collection_calendar_horizon(14);

-- Fail-closed check: verify zero overlapping non-canceled future scheduled occurrences (< 30 min apart).
DO $verify_crucible_calendar_no_overlaps$
DECLARE
  v_overlap_count integer := 0;
BEGIN
  WITH future_slots AS (
    SELECT id, idempotency_key, starts_at
    FROM app.collection_scheduled_occurrence
    WHERE starts_at >= clock_timestamp()
      AND state <> 'canceled'
  )
  SELECT count(*)::integer INTO v_overlap_count
  FROM future_slots a
  JOIN future_slots b
    ON a.id < b.id
   AND abs(extract(epoch FROM (a.starts_at - b.starts_at))) < 1800
   AND a.idempotency_key <> 'open:' || b.idempotency_key
   AND b.idempotency_key <> 'open:' || a.idempotency_key;

  IF v_overlap_count > 0 THEN
    RAISE EXCEPTION USING
      ERRCODE = '23514',
      MESSAGE = format('calendar still has %s overlapping upcoming scheduled event pair(s)', v_overlap_count);
  END IF;
END $verify_crucible_calendar_no_overlaps$;

NOTIFY pgrst, 'reload schema';
COMMIT;
