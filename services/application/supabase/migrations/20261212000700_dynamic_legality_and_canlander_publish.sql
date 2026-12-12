-- Atomic all-format dynamic card legality publishing (called by `scryfall_catalog` sync)
-- and full Canadian Highlander points publishing into `app.format_card_points`
-- (called by `canlander_points` sync).

BEGIN;

CREATE OR REPLACE FUNCTION app.publish_dynamic_card_legalities_chunk(
  p_legality_revision_id uuid,
  p_source_ref text,
  p_format_keys text[],
  p_entries jsonb,
  p_finalize boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_source_ref text := btrim(coalesce(p_source_ref, ''));
  v_rev_id uuid := p_legality_revision_id;
  v_inserted int := 0;
  v_points_carried int := 0;
  v_prev_points_rev uuid;
  v_prev_canlander_run app.canlander_points_sync_run;
BEGIN
  IF p_format_keys IS NULL OR coalesce(array_length(p_format_keys, 1), 0) = 0
     OR p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid dynamic legality payload';
  END IF;

  IF v_rev_id IS NULL THEN
    IF v_source_ref = '' THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'missing dynamic legality source_ref';
    END IF;
    INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
    VALUES (v_source_ref, statement_timestamp(), statement_timestamp())
    RETURNING id INTO v_rev_id;
  END IF;

  WITH fmt_slots AS (
    SELECT
      slot_idx::int AS slot_idx,
      f.id AS format_id
    FROM unnest(p_format_keys) WITH ORDINALITY AS u(fmt_key, slot_idx)
    JOIN app.format f ON f.key = u.fmt_key
  ),
  card_rows AS (
    SELECT
      d.id AS definition_id,
      elem->>'s' AS statuses
    FROM jsonb_array_elements(p_entries) AS elem
    JOIN app.card_definition d ON d.oracle_ref = elem->>'o'
    WHERE jsonb_typeof(elem) = 'object'
      AND jsonb_typeof(elem->'o') = 'string'
      AND jsonb_typeof(elem->'s') = 'string'
  ),
  expanded AS (
    SELECT
      c.definition_id,
      fs.format_id,
      CASE substr(c.statuses, fs.slot_idx, 1)
        WHEN 'L' THEN 'legal'
        WHEN 'R' THEN 'restricted'
        WHEN 'B' THEN 'banned'
        ELSE NULL
      END AS status
    FROM card_rows c
    CROSS JOIN fmt_slots fs
    WHERE substr(c.statuses, fs.slot_idx, 1) IN ('L', 'R', 'B')
  )
  INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
  SELECT definition_id, format_id, v_rev_id, status
  FROM expanded
  ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;

  GET DIAGNOSTICS v_inserted = ROW_COUNT;

  IF coalesce(p_finalize, false) THEN
    -- Carry forward the latest Canadian Highlander points manifest onto the new revision
    -- so match admission and AI deck validation always see complete legality + points together.
    SELECT * INTO v_prev_canlander_run
    FROM app.canlander_points_sync_run
    WHERE status = 'published' AND legality_revision_id IS NOT NULL
    ORDER BY checked_at DESC, id DESC
    LIMIT 1;

    IF FOUND THEN
      v_prev_points_rev := v_prev_canlander_run.legality_revision_id;
    ELSE
      SELECT fcp.legality_revision_id INTO v_prev_points_rev
      FROM app.format_card_points fcp
      JOIN app.legality_revision lr ON lr.id = fcp.legality_revision_id
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;
    END IF;

    IF v_prev_points_rev IS NOT NULL AND v_prev_points_rev <> v_rev_id THEN
      INSERT INTO app.format_card_points (format_id, legality_revision_id, definition_id, points)
      SELECT fcp.format_id, v_rev_id, fcp.definition_id, fcp.points
      FROM app.format_card_points fcp
      WHERE fcp.legality_revision_id = v_prev_points_rev
      ON CONFLICT (format_id, legality_revision_id, definition_id) DO NOTHING;

      GET DIAGNOSTICS v_points_carried = ROW_COUNT;

      IF v_points_carried >= 20 AND v_prev_canlander_run.id IS NOT NULL THEN
        INSERT INTO app.canlander_points_sync_run (
          source_url, content_digest, entry_count, status, legality_revision_id
        ) VALUES (
          v_prev_canlander_run.source_url,
          v_prev_canlander_run.content_digest,
          v_prev_canlander_run.entry_count,
          'published',
          v_rev_id
        );
      END IF;
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'legalityRevisionId', v_rev_id,
    'insertedRows', v_inserted,
    'carriedCanlanderPoints', v_points_carried
  );
END $$;

CREATE OR REPLACE FUNCTION app.publish_canlander_points_manifest(
  p_source_url text,
  p_content_digest text,
  p_entries jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_canlander_format_id uuid;
  v_latest_published app.canlander_points_sync_run;
  v_latest_legality_rev uuid;
  v_target_rev uuid;
  v_resolved_count int := 0;
  v_total_entries int := 0;
  v_inserted_points int := 0;
  v_copied_legality int := 0;
  v_status text := 'published';
BEGIN
  IF btrim(coalesce(p_source_url, '')) = ''
     OR coalesce(p_content_digest, '') !~ '^sha256:[0-9a-f]{64}$'
     OR p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid canlander points manifest payload';
  END IF;

  SELECT id INTO v_canlander_format_id FROM app.format WHERE key = 'canadian-highlander';
  IF v_canlander_format_id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'canadian-highlander format missing';
  END IF;

  v_total_entries := jsonb_array_length(p_entries);
  IF v_total_entries < 20 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'canlander manifest below minimum entry count';
  END IF;

  -- Check if an identical digest is already published with populated format_card_points.
  SELECT * INTO v_latest_published
  FROM app.canlander_points_sync_run
  WHERE status = 'published' AND legality_revision_id IS NOT NULL
  ORDER BY checked_at DESC, id DESC
  LIMIT 1;

  IF FOUND
     AND v_latest_published.content_digest = p_content_digest
     AND EXISTS (
       SELECT 1 FROM app.format_card_points fcp
       WHERE fcp.format_id = v_canlander_format_id
         AND fcp.legality_revision_id = v_latest_published.legality_revision_id
     ) THEN
    SELECT count(*)::int INTO v_inserted_points
    FROM app.format_card_points fcp
    WHERE fcp.format_id = v_canlander_format_id
      AND fcp.legality_revision_id = v_latest_published.legality_revision_id;

    INSERT INTO app.canlander_points_sync_run (
      source_url, content_digest, entry_count, status, legality_revision_id
    ) VALUES (
      btrim(p_source_url),
      p_content_digest,
      v_total_entries,
      'unchanged',
      v_latest_published.legality_revision_id
    );

    RETURN jsonb_build_object(
      'status', 'unchanged',
      'legalityRevisionId', v_latest_published.legality_revision_id,
      'publishedCount', v_inserted_points,
      'totalEntries', v_total_entries
    );
  END IF;

  -- Allow up to 120s in case a new legality_revision needs card_legality carried forward.
  PERFORM set_config('statement_timeout', '120000', true);

  -- Resolve submitted pointed cards against app.card_definition before creating any revision.
  WITH raw_entries AS (
    SELECT
      app.normalize_card_lookup_name(elem->>'cardName') AS norm_name,
      (elem->>'points')::int AS points
    FROM jsonb_array_elements(p_entries) AS elem
    WHERE jsonb_typeof(elem) = 'object'
      AND jsonb_typeof(elem->'cardName') = 'string'
      AND (elem->>'points') ~ '^[1-9][0-9]?$'
      AND (elem->>'points')::int BETWEEN 1 AND 10
  ),
  matched AS (
    SELECT DISTINCT ON (def.id)
      def.id AS definition_id,
      r.points
    FROM raw_entries r
    JOIN LATERAL (
      SELECT d.id
      FROM app.card_definition d
      WHERE coalesce(d.type_line, '') NOT IN ('Card', 'Card // Card', '') AND coalesce(d.type_line, '') NOT LIKE 'Token %' AND coalesce(d.type_line, '') NOT LIKE 'Emblem%'
        AND (
          app.normalize_card_lookup_name(d.name) = r.norm_name
          OR (
            position(' // ' IN d.name) > 0
            AND app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) = r.norm_name
          )
        )
      ORDER BY (app.normalize_card_lookup_name(d.name) = r.norm_name) DESC, d.id
      LIMIT 1
    ) def ON true
    ORDER BY def.id, r.points DESC
  )
  SELECT count(*)::int INTO v_resolved_count FROM matched;

  IF v_resolved_count < 20 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'too few canlander cards resolved in catalogue';
  END IF;

  -- Reuse the latest card_legality revision if it is unreferenced by any match and has
  -- no CanLander points yet (clean bootstrap without duplicating card_legality rows).
  SELECT lr.id INTO v_latest_legality_rev
  FROM app.legality_revision lr
  WHERE EXISTS (
    SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id
  )
  ORDER BY lr.effective_at DESC, lr.imported_at DESC, lr.id DESC
  LIMIT 1;

  IF v_latest_legality_rev IS NOT NULL
     AND NOT EXISTS (SELECT 1 FROM app.match m WHERE m.legality_revision_id = v_latest_legality_rev)
     AND NOT EXISTS (
       SELECT 1 FROM app.format_card_points fcp
       WHERE fcp.format_id = v_canlander_format_id
         AND fcp.legality_revision_id = v_latest_legality_rev
     ) THEN
    v_target_rev := v_latest_legality_rev;
  ELSE
    INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
    VALUES ('canlander:' || p_content_digest, statement_timestamp(), statement_timestamp())
    RETURNING id INTO v_target_rev;

    IF v_latest_legality_rev IS NOT NULL THEN
      INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
      SELECT cl.definition_id, cl.format_id, v_target_rev, cl.status
      FROM app.card_legality cl
      WHERE cl.legality_revision_id = v_latest_legality_rev
      ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;

      GET DIAGNOSTICS v_copied_legality = ROW_COUNT;
    END IF;
  END IF;

  WITH raw_entries AS (
    SELECT
      app.normalize_card_lookup_name(elem->>'cardName') AS norm_name,
      (elem->>'points')::int AS points
    FROM jsonb_array_elements(p_entries) AS elem
    WHERE jsonb_typeof(elem) = 'object'
      AND jsonb_typeof(elem->'cardName') = 'string'
      AND (elem->>'points') ~ '^[1-9][0-9]?$'
      AND (elem->>'points')::int BETWEEN 1 AND 10
  ),
  matched AS (
    SELECT DISTINCT ON (def.id)
      def.id AS definition_id,
      r.points
    FROM raw_entries r
    JOIN LATERAL (
      SELECT d.id
      FROM app.card_definition d
      WHERE coalesce(d.type_line, '') NOT IN ('Card', 'Card // Card', '') AND coalesce(d.type_line, '') NOT LIKE 'Token %' AND coalesce(d.type_line, '') NOT LIKE 'Emblem%'
        AND (
          app.normalize_card_lookup_name(d.name) = r.norm_name
          OR (
            position(' // ' IN d.name) > 0
            AND app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) = r.norm_name
          )
        )
      ORDER BY (app.normalize_card_lookup_name(d.name) = r.norm_name) DESC, d.id
      LIMIT 1
    ) def ON true
    ORDER BY def.id, r.points DESC
  )
  INSERT INTO app.format_card_points (format_id, legality_revision_id, definition_id, points)
  SELECT v_canlander_format_id, v_target_rev, m.definition_id, m.points
  FROM matched m
  ON CONFLICT (format_id, legality_revision_id, definition_id) DO NOTHING;

  GET DIAGNOSTICS v_inserted_points = ROW_COUNT;

  INSERT INTO app.canlander_points_sync_run (
    source_url, content_digest, entry_count, status, legality_revision_id
  ) VALUES (
    btrim(p_source_url),
    p_content_digest,
    v_total_entries,
    v_status,
    v_target_rev
  );

  RETURN jsonb_build_object(
    'status', v_status,
    'legalityRevisionId', v_target_rev,
    'publishedCount', v_inserted_points,
    'totalEntries', v_total_entries,
    'copiedLegalityRows', v_copied_legality
  );
END $$;

REVOKE ALL ON FUNCTION
  app.publish_dynamic_card_legalities_chunk(uuid, text, text[], jsonb, boolean),
  app.publish_canlander_points_manifest(text, text, jsonb)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.publish_dynamic_card_legalities_chunk(uuid, text, text[], jsonb, boolean),
  app.publish_canlander_points_manifest(text, text, jsonb)
TO service_role;

-- Fix import_ai_pool_deck_v2 card resolution: ignore non-game Token/Art/Plane rows and prefer format-legal exact matches over playtest duplicates.
CREATE OR REPLACE FUNCTION app.import_ai_pool_deck_v2(
  p_candidate jsonb, p_release uuid DEFAULT NULL, p_commander_legality uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt text;
  provider text;
  ref text;
  title text;
  raw_bracket_text text;
  raw_bracket int;
  bracket int;
  explicit_tier text;
  resolved_tier text;
  archetype_tags_ text[] := ARRAY[]::text[];
  format_id_ uuid;
  effective_format_id_ uuid;
  legality uuid;
  resolved_rows jsonb;
  resolved jsonb;
  digest text;
  library uuid;
  revision uuid;
  cm_qty int := 0;
  cm_distinct int := 0;
  main_qty int := 0;
  side_qty int := 0;
  total_lines int := 0;
  resolved_lines int := 0;
  unresolved_names text[];
  illegal_names text[];
  unsupported_names text[];
  copy_violations text[];
  color_violations text[];
  invalid_commanders text[];
  tlr_violations text[];
  commander_names_ text[] := ARRAY[]::text[];
  commander_label text;
  deck_colors text[] := ARRAY[]::text[];
  includes_ub_ boolean := false;
  gc_count int := 0;
  manifest_row app.commander_bracket_manifest;
  mld_count int := 0;
  extra_turn_count int := 0;
  tutor_count int := 0;
  early_combo_count int := 0;
  late_combo_count int := 0;
  points_sum int := 0;
  is_commander_family boolean;
  is_singleton_format boolean;
  canlander_points_rev uuid;
  bg_count int := 0;
BEGIN
  IF p_candidate IS NULL OR jsonb_typeof(p_candidate) <> 'object' THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  fmt := lower(btrim(coalesce(p_candidate->>'formatKey', '')));
  provider := btrim(coalesce(p_candidate->>'sourceProvider', ''));
  ref := btrim(coalesce(p_candidate->>'sourceDeckRef', ''));
  title := btrim(coalesce(p_candidate->>'name', ''));
  explicit_tier := lower(btrim(coalesce(p_candidate->>'tier', '')));

  IF fmt = '' OR provider NOT IN ('mtgjson_precon','edhrec_bracket','mtggoldfish','mtgtop8','archidekt','curated_seed')
     OR length(title) NOT BETWEEN 1 AND 120
     OR length(ref) NOT BETWEEN 1 AND 256
     OR jsonb_typeof(p_candidate->'cards') IS DISTINCT FROM 'array' THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  -- Safe bracket parsing (never throws 22P02 / 22003 on malformed values).
  IF p_candidate ? 'commanderBracket' AND jsonb_typeof(p_candidate->'commanderBracket') <> 'null' THEN
    IF jsonb_typeof(p_candidate->'commanderBracket') <> 'number' THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
    END IF;
    raw_bracket_text := p_candidate->>'commanderBracket';
    IF raw_bracket_text !~ '^[1-5]$' THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
    END IF;
    raw_bracket := raw_bracket_text::int;
  ELSE
    raw_bracket := NULL;
  END IF;

  total_lines := jsonb_array_length(p_candidate->'cards');
  IF total_lines NOT BETWEEN 1 AND 250 THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  IF fmt NOT IN (
    'commander', 'predh', 'duel', 'paupercommander', 'oathbreaker', 'tlr',
    'canadian-highlander', 'standard', 'pioneer', 'modern', 'legacy',
    'vintage', 'pauper', 'premodern', 'oldschool', 'penny', 'pre-fire-modern', 'future'
  ) THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'unsupported_format', 'offendingCards', '[]'::jsonb);
  END IF;

  is_commander_family := fmt IN ('commander', 'predh', 'duel', 'paupercommander', 'oathbreaker', 'tlr');
  is_singleton_format := is_commander_family OR fmt = 'canadian-highlander';

  IF raw_bracket IS NOT NULL AND NOT is_commander_family THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;
  IF fmt = 'commander' AND raw_bracket IS NULL THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  -- Validate every line element structure before any cast.
  IF EXISTS (
    SELECT 1
    FROM jsonb_array_elements(p_candidate->'cards') AS elem
    WHERE jsonb_typeof(elem) <> 'object'
       OR jsonb_typeof(elem->'name') <> 'string'
       OR length(btrim(elem->>'name')) NOT BETWEEN 1 AND 256
       OR jsonb_typeof(elem->'section') <> 'string'
       OR lower(btrim(elem->>'section')) NOT IN ('main', 'sideboard', 'commander')
       OR jsonb_typeof(elem->'quantity') <> 'number'
       OR (elem->>'quantity') !~ '^[1-9][0-9]{0,2}$'
       OR (elem->>'quantity')::int NOT BETWEEN 1 AND 100
  ) THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  IF jsonb_typeof(p_candidate->'archetypeTags') = 'array' THEN
    SELECT coalesce(array_agg(DISTINCT lower(btrim(tag)) ORDER BY lower(btrim(tag))), ARRAY[]::text[])
    INTO archetype_tags_
    FROM jsonb_array_elements_text(p_candidate->'archetypeTags') AS tag
    WHERE length(btrim(tag)) BETWEEN 1 AND 48;
  END IF;

  SELECT id INTO format_id_ FROM app.format WHERE key = fmt;
  IF format_id_ IS NULL THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'unknown_format', 'offendingCards', '[]'::jsonb);
  END IF;

  IF fmt = 'canadian-highlander' THEN
    SELECT id INTO effective_format_id_ FROM app.format WHERE key = 'vintage';
  ELSE
    effective_format_id_ := format_id_;
  END IF;
  IF effective_format_id_ IS NULL THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'unknown_format', 'offendingCards', '[]'::jsonb);
  END IF;

  IF fmt = 'commander' AND p_commander_legality IS NOT NULL THEN
    legality := p_commander_legality;
  ELSE
    SELECT lr.id INTO legality FROM app.legality_revision lr
    WHERE lr.effective_at <= statement_timestamp() AND EXISTS (
      SELECT 1 FROM app.card_legality cl
      WHERE cl.legality_revision_id = lr.id AND cl.format_id = effective_format_id_
    )
    ORDER BY lr.effective_at DESC, lr.id DESC
    LIMIT 1;
  END IF;
  IF legality IS NULL THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'no_legality_revision', 'offendingCards', '[]'::jsonb);
  END IF;

  -- Resolve all submitted lines in one pure CTE (zero temp tables).
  -- Exact normalized full-name matches strictly take priority over front-face DFC matches.
  WITH raw_lines AS (
    SELECT
      ord::int AS line_ord,
      btrim(elem->>'name') AS raw_name,
      app.normalize_card_lookup_name(elem->>'name') AS norm_name,
      (elem->>'quantity')::int AS quantity,
      lower(btrim(elem->>'section')) AS section
    FROM jsonb_array_elements(p_candidate->'cards') WITH ORDINALITY AS t(elem, ord)
  ),
  matched AS (
    SELECT
      r.line_ord,
      r.raw_name,
      r.norm_name,
      r.quantity,
      r.section,
      def.id AS def_id,
      def.name AS canonical_name,
      def.type_line,
      split_part(coalesce(def.type_line, ''), ' // ', 1) AS front_type_line,
      def.mana_value,
      coalesce(def.color_identity, ARRAY[]::text[]) AS color_identity,
      coalesce(def.is_game_changer, false) AS is_game_changer,
      coalesce(def.ub_only_oracle, false) AS ub_only_oracle,
      def.stage2_playable,
      CASE
        WHEN def.id IS NULL THEN false
        WHEN fmt <> 'commander' OR p_release IS NULL THEN def.stage2_playable IS TRUE
        ELSE EXISTS (
          SELECT 1 FROM app.card_definition_revision cr
          JOIN app.release_card_program cp ON cp.definition_revision_id = cr.id
          WHERE cr.definition_id = def.id AND cp.release_id = p_release
        )
      END AS has_release_program,
      pr.printing_id,
      cl.status AS legality_status,
      EXISTS (
        SELECT 1 FROM app.printing up
        WHERE up.definition_id = def.id AND lower(coalesce(up.rarity, '')) = 'uncommon'
      ) AS has_uncommon_printing
    FROM raw_lines r
    LEFT JOIN LATERAL (
      WITH candidates AS (
        SELECT
          d.id, d.name, d.type_line, d.mana_value, d.color_identity,
          d.is_game_changer, d.ub_only_oracle, d.stage2_playable,
          CASE
            WHEN app.normalize_card_lookup_name(d.name) = r.norm_name THEN
              CASE
                WHEN EXISTS (
                  SELECT 1 FROM app.card_legality cl2
                  WHERE cl2.definition_id = d.id
                    AND cl2.format_id = effective_format_id_
                    AND cl2.legality_revision_id = legality
                    AND cl2.status IN ('legal', 'restricted')
                ) THEN 1
                WHEN d.stage2_playable IS NOT NULL THEN 2
                ELSE 3
              END
            ELSE
              CASE
                WHEN EXISTS (
                  SELECT 1 FROM app.card_legality cl2
                  WHERE cl2.definition_id = d.id
                    AND cl2.format_id = effective_format_id_
                    AND cl2.legality_revision_id = legality
                    AND cl2.status IN ('legal', 'restricted')
                ) THEN 4
                WHEN d.stage2_playable IS NOT NULL THEN 5
                ELSE 6
              END
          END AS match_rank
        FROM app.card_definition d
        WHERE coalesce(d.type_line, '') NOT IN ('Card', 'Card // Card', '')
          AND coalesce(d.type_line, '') NOT LIKE 'Token %'
          AND coalesce(d.type_line, '') NOT LIKE 'Emblem%'
          AND coalesce(d.type_line, '') NOT LIKE 'Plane — %'
          AND coalesce(d.type_line, '') NOT LIKE 'Phenomenon%'
          AND coalesce(d.type_line, '') NOT LIKE 'Scheme%'
          AND coalesce(d.type_line, '') NOT LIKE 'Vanguard%'
          AND coalesce(d.type_line, '') NOT LIKE 'Card // %'
          AND coalesce(d.type_line, '') NOT LIKE '% // Token %'
          AND (
            app.normalize_card_lookup_name(d.name) = r.norm_name
            OR (
              position(' // ' IN d.name) > 0
              AND app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) = r.norm_name
            )
          )
      ),
      best AS (
        SELECT * FROM candidates
        WHERE match_rank = (SELECT min(match_rank) FROM candidates)
      )
      SELECT id, name, type_line, mana_value, color_identity,
             is_game_changer, ub_only_oracle, stage2_playable
      FROM best
      WHERE (SELECT count(*) FROM best) = 1
    ) def ON true
    LEFT JOIN LATERAL (
      SELECT p.id AS printing_id
      FROM app.printing p
      LEFT JOIN app.card_set cs ON cs.id = p.set_id
      WHERE p.definition_id = def.id
      ORDER BY
        app.catalogue_source_visible(p.catalogue_receipt_id) DESC,
        (NOT app.is_excluded_non_product_set(cs.code, cs.name)) DESC,
        (p.language = 'en') DESC,
        p.id
      LIMIT 1
    ) pr ON def.id IS NOT NULL
    LEFT JOIN app.card_legality cl
      ON cl.definition_id = def.id
     AND cl.format_id = effective_format_id_
     AND cl.legality_revision_id = legality
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'rawName', raw_name,
    'normName', norm_name,
    'quantity', quantity,
    'section', section,
    'defId', def_id,
    'canonicalName', canonical_name,
    'typeLine', type_line,
    'frontTypeLine', front_type_line,
    'manaValue', mana_value,
    'colorIdentity', to_jsonb(color_identity),
    'isGameChanger', is_game_changer,
    'ubOnlyOracle', ub_only_oracle,
    'stage2Playable', stage2_playable,
    'hasReleaseProgram', has_release_program,
    'printingId', printing_id,
    'legalityStatus', legality_status,
    'hasUncommonPrinting', has_uncommon_printing
  ) ORDER BY line_ord), '[]'::jsonb)
  INTO resolved_rows
  FROM matched;

  -- Check unresolved cards / missing printings.
  SELECT array_agg(DISTINCT elem->>'rawName' ORDER BY elem->>'rawName') INTO unresolved_names
  FROM jsonb_array_elements(resolved_rows) elem
  WHERE (elem->>'defId') IS NULL OR (elem->>'printingId') IS NULL;
  IF coalesce(cardinality(unresolved_names), 0) > 0 THEN
    RETURN jsonb_build_object(
      'admitted', false, 'reason', 'unresolved_cards',
      'offendingCards', to_jsonb(unresolved_names[1:15])
    );
  END IF;

  -- Check format legality (in Commander-family formats such as paupercommander,
  -- status='restricted' is commander-only and rejected in main/sideboard).
  SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO illegal_names
  FROM jsonb_array_elements(resolved_rows) elem
  WHERE coalesce(elem->>'legalityStatus', 'not_legal') NOT IN ('legal', 'restricted')
     OR (is_commander_family AND elem->>'section' <> 'commander' AND elem->>'legalityStatus' = 'restricted');
  IF coalesce(cardinality(illegal_names), 0) > 0 THEN
    RETURN jsonb_build_object(
      'admitted', false, 'reason', 'illegal_cards',
      'offendingCards', to_jsonb(illegal_names[1:15])
    );
  END IF;

  -- Check Stage 2 playability / Commander release program eligibility.
  SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO unsupported_names
  FROM jsonb_array_elements(resolved_rows) elem
  WHERE (elem->>'stage2Playable')::boolean IS FALSE
     OR NOT coalesce((elem->>'hasReleaseProgram')::boolean, false);
  IF coalesce(cardinality(unsupported_names), 0) > 0 THEN
    RETURN jsonb_build_object(
      'admitted', false, 'reason', 'unsupported_engine_cards',
      'offendingCards', to_jsonb(unsupported_names[1:15])
    );
  END IF;

  -- Validate copy limits across all sections (including Oracle copy-limit exceptions).
  WITH lines AS (
    SELECT
      (elem->>'defId')::uuid AS def_id,
      elem->>'canonicalName' AS card_name,
      app.normalize_card_lookup_name(elem->>'canonicalName') AS norm_card,
      coalesce(elem->>'frontTypeLine', '') AS front_type_line,
      elem->>'legalityStatus' AS legality_status,
      (elem->>'quantity')::int AS quantity
    FROM jsonb_array_elements(resolved_rows) elem
  ),
  totals AS (
    SELECT
      def_id,
      min(card_name) AS card_name,
      min(norm_card) AS norm_card,
      min(front_type_line) AS front_type_line,
      min(legality_status) AS legality_status,
      sum(quantity)::int AS copies
    FROM lines
    GROUP BY def_id
  )
  SELECT array_agg(card_name ORDER BY card_name) INTO copy_violations
  FROM totals
  WHERE (legality_status = 'restricted' AND copies > 1)
     OR (
       NOT (front_type_line LIKE 'Basic %' AND front_type_line LIKE '%Land%')
       AND norm_card NOT IN (
         'relentless rats', 'shadowborn apostle', 'rat colony', 'persistent petitioners',
         'dragon''s approach', 'slime against humanity', 'hare apparent',
         'tempest hawk', 'templar knight', 'cid, timeless artificer'
       )
       AND (
         (norm_card = 'seven dwarves' AND copies > 7)
         OR (norm_card = 'nazgul' AND copies > 9)
         OR (
           norm_card NOT IN ('seven dwarves', 'nazgul')
           AND copies > CASE WHEN is_singleton_format THEN 1 ELSE 4 END
         )
       )
     );
  IF coalesce(cardinality(copy_violations), 0) > 0 THEN
    RETURN jsonb_build_object(
      'admitted', false, 'reason', 'copy_limit_violation',
      'offendingCards', to_jsonb(copy_violations[1:15])
    );
  END IF;

  SELECT
    coalesce(sum((elem->>'quantity')::int) FILTER (WHERE elem->>'section' = 'commander'), 0)::int,
    count(DISTINCT (elem->>'defId')::uuid) FILTER (WHERE elem->>'section' = 'commander')::int,
    coalesce(sum((elem->>'quantity')::int) FILTER (WHERE elem->>'section' = 'main'), 0)::int,
    coalesce(sum((elem->>'quantity')::int) FILTER (WHERE elem->>'section' = 'sideboard'), 0)::int
  INTO cm_qty, cm_distinct, main_qty, side_qty
  FROM jsonb_array_elements(resolved_rows) elem;

  -- Every command-zone card must have quantity 1 and distinct definition_id (blocks 2x Cid in command zone).
  IF is_commander_family AND cm_qty <> cm_distinct THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_commander', 'offendingCards', '[]'::jsonb);
  END IF;

  -- Format-specific deck size, command-zone eligibility, MV, and points checks.
  IF fmt IN ('commander', 'predh', 'duel', 'tlr') THEN
    IF fmt = 'tlr' THEN
      IF cm_qty NOT BETWEEN 1 AND 2 OR (cm_qty + main_qty) <> 50 OR side_qty > 10 THEN
        RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
      END IF;
    ELSE
      IF cm_qty NOT BETWEEN 1 AND 2 OR (cm_qty + main_qty) <> 100 OR side_qty <> 0 THEN
        RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
      END IF;
    END IF;

    -- Count Backgrounds in command zone (solo Background or double Background is illegal).
    SELECT count(*)::int INTO bg_count
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE elem->>'section' = 'commander'
      AND coalesce(elem->>'frontTypeLine', '') LIKE '%Legendary%'
      AND coalesce(elem->>'frontTypeLine', '') LIKE '%Background%';
    IF (cm_qty = 1 AND bg_count > 0) OR (cm_qty = 2 AND bg_count = 2) THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_commander', 'offendingCards', '[]'::jsonb);
    END IF;

    -- Check front-face commander eligibility (never back face; blocks non-commander Planeswalkers).
    SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO invalid_commanders
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE elem->>'section' = 'commander'
      AND NOT (
        (
          coalesce(elem->>'frontTypeLine', '') LIKE '%Legendary%'
          AND (
            coalesce(elem->>'frontTypeLine', '') LIKE '%Creature%'
            OR coalesce(elem->>'frontTypeLine', '') LIKE '%Vehicle%'
            OR coalesce(elem->>'frontTypeLine', '') LIKE '%Spacecraft%'
            OR (cm_qty = 2 AND coalesce(elem->>'frontTypeLine', '') LIKE '%Background%')
          )
        )
        OR app.normalize_card_lookup_name(elem->>'canonicalName') IN (
          'aminatou, the fateshifter',
          'commodore guff',
          'daretti, scrap savant',
          'dihada, binder of wills',
          'elminster',
          'estrid, the masked',
          'freyalise, llanowar''s fury',
          'grist, the hunger tide',
          'jared carthalion',
          'jeska, thrice reborn',
          'lord windgrace',
          'minsc & boo, timeless heroes',
          'nahiri, the lithomancer',
          'ob nixilis of the black oath',
          'rowan kenrith',
          'saheeli, the gifted',
          'sivitri, dragon master',
          'tasha, the witch queen',
          'teferi, temporal archmage',
          'tevesh szat, doom of fools',
          'will kenrith'
        )
      );
    IF coalesce(cardinality(invalid_commanders), 0) > 0 THEN
      RETURN jsonb_build_object(
        'admitted', false, 'reason', 'invalid_commander',
        'offendingCards', to_jsonb(invalid_commanders[1:15])
      );
    END IF;

    -- Tiny Leaders Reborn: every card (including commanders and sideboard) must have MV <= 3 (fail-closed on NULL).
    IF fmt = 'tlr' THEN
      SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO tlr_violations
      FROM jsonb_array_elements(resolved_rows) elem
      WHERE (elem->>'manaValue') IS NULL OR (elem->>'manaValue')::numeric > 3;
      IF coalesce(cardinality(tlr_violations), 0) > 0 THEN
        RETURN jsonb_build_object(
          'admitted', false, 'reason', 'tlr_mana_value_exceeded',
          'offendingCards', to_jsonb(tlr_violations[1:15])
        );
      END IF;
    END IF;

  ELSIF fmt = 'paupercommander' THEN
    IF cm_qty NOT BETWEEN 1 AND 2 OR (cm_qty + main_qty) <> 100 OR side_qty <> 0 THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
    END IF;
    SELECT count(*)::int INTO bg_count
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE elem->>'section' = 'commander'
      AND coalesce(elem->>'frontTypeLine', '') LIKE '%Background%';
    IF (cm_qty = 1 AND bg_count > 0) OR (cm_qty = 2 AND bg_count = 2) THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_commander', 'offendingCards', '[]'::jsonb);
    END IF;
    -- PDH commanders must have an uncommon printing and be a front-face Creature (or Background pair).
    SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO invalid_commanders
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE elem->>'section' = 'commander'
      AND (
        NOT coalesce((elem->>'hasUncommonPrinting')::boolean, false)
        OR NOT (
          coalesce(elem->>'frontTypeLine', '') LIKE '%Creature%'
          OR (cm_qty = 2 AND coalesce(elem->>'frontTypeLine', '') LIKE '%Background%')
        )
      );
    IF coalesce(cardinality(invalid_commanders), 0) > 0 THEN
      RETURN jsonb_build_object(
        'admitted', false, 'reason', 'invalid_commander',
        'offendingCards', to_jsonb(invalid_commanders[1:15])
      );
    END IF;

  ELSIF fmt = 'oathbreaker' THEN
    IF cm_qty <> 2 OR (cm_qty + main_qty) <> 60 OR side_qty <> 0 THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
    END IF;
    -- Must be 1 front-face Planeswalker + 1 distinct front-face Instant/Sorcery.
    IF (
      SELECT count(*) FROM jsonb_array_elements(resolved_rows) elem
      WHERE elem->>'section' = 'commander'
        AND coalesce(elem->>'frontTypeLine', '') LIKE '%Planeswalker%'
    ) <> 1 OR (
      SELECT count(*) FROM jsonb_array_elements(resolved_rows) elem
      WHERE elem->>'section' = 'commander'
        AND coalesce(elem->>'frontTypeLine', '') NOT LIKE '%Planeswalker%'
        AND (
          coalesce(elem->>'frontTypeLine', '') LIKE '%Instant%'
          OR coalesce(elem->>'frontTypeLine', '') LIKE '%Sorcery%'
        )
    ) <> 1 THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_commander', 'offendingCards', '[]'::jsonb);
    END IF;

  ELSIF fmt = 'canadian-highlander' THEN
    IF cm_qty <> 0 OR main_qty < 100 OR side_qty <> 0 THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
    END IF;
    -- Fail closed if no published CanLander points manifest exists.
    SELECT legality_revision_id INTO canlander_points_rev
    FROM app.canlander_points_sync_run
    WHERE status = 'published' AND legality_revision_id IS NOT NULL
    ORDER BY checked_at DESC, id DESC
    LIMIT 1;
    IF canlander_points_rev IS NULL THEN
      SELECT fcp.legality_revision_id INTO canlander_points_rev
      FROM app.format_card_points fcp
      JOIN app.legality_revision lr ON lr.id = fcp.legality_revision_id
      WHERE fcp.format_id = format_id_
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;
    END IF;
    IF canlander_points_rev IS NULL THEN
      RETURN jsonb_build_object(
        'admitted', false, 'reason', 'no_canlander_points_manifest',
        'offendingCards', '[]'::jsonb
      );
    END IF;
    SELECT coalesce(sum(fcp.points * (elem->>'quantity')::int), 0)::int INTO points_sum
    FROM jsonb_array_elements(resolved_rows) elem
    JOIN app.format_card_points fcp
      ON fcp.format_id = format_id_
     AND fcp.legality_revision_id = canlander_points_rev
     AND fcp.definition_id = (elem->>'defId')::uuid;
    IF points_sum > 10 THEN
      RETURN jsonb_build_object(
        'admitted', false, 'reason', 'canlander_points_exceeded',
        'pointsTotal', points_sum, 'offendingCards', '[]'::jsonb
      );
    END IF;

  ELSE
    IF cm_qty <> 0 OR main_qty < 60 OR side_qty > 15 THEN
      RETURN jsonb_build_object('admitted', false, 'reason', 'deck_size_violation', 'offendingCards', '[]'::jsonb);
    END IF;
  END IF;

  -- Command-zone color identity check.
  -- Oathbreaker: color identity comes ONLY from the Planeswalker (signature spell must fit inside it).
  -- Other commander formats: union across 1 or 2 commanders.
  IF is_commander_family THEN
    IF fmt = 'oathbreaker' THEN
      SELECT coalesce(array_agg(DISTINCT c ORDER BY c), ARRAY[]::text[]) INTO deck_colors
      FROM jsonb_array_elements(resolved_rows) elem,
           LATERAL jsonb_array_elements_text(elem->'colorIdentity') AS c
      WHERE elem->>'section' = 'commander'
        AND coalesce(elem->>'frontTypeLine', '') LIKE '%Planeswalker%';
    ELSE
      SELECT coalesce(array_agg(DISTINCT c ORDER BY c), ARRAY[]::text[]) INTO deck_colors
      FROM jsonb_array_elements(resolved_rows) elem,
           LATERAL jsonb_array_elements_text(elem->'colorIdentity') AS c
      WHERE elem->>'section' = 'commander';
    END IF;

    SELECT array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName') INTO color_violations
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE NOT (
      coalesce(ARRAY(SELECT jsonb_array_elements_text(elem->'colorIdentity')), ARRAY[]::text[]) <@ deck_colors
    );
    IF coalesce(cardinality(color_violations), 0) > 0 THEN
      RETURN jsonb_build_object(
        'admitted', false, 'reason', 'color_identity_violation',
        'offendingCards', to_jsonb(color_violations[1:15])
      );
    END IF;

    SELECT coalesce(array_agg(DISTINCT elem->>'canonicalName' ORDER BY elem->>'canonicalName'), ARRAY[]::text[])
    INTO commander_names_
    FROM jsonb_array_elements(resolved_rows) elem
    WHERE elem->>'section' = 'commander';
    commander_label := array_to_string(commander_names_, ' // ');
  ELSE
    SELECT coalesce(array_agg(DISTINCT c ORDER BY c), ARRAY[]::text[]) INTO deck_colors
    FROM jsonb_array_elements(resolved_rows) elem,
         LATERAL jsonb_array_elements_text(elem->'colorIdentity') AS c;
    commander_names_ := ARRAY[]::text[];
    commander_label := NULL;
  END IF;

  -- Compute canonical metadata & defense-in-depth bracket floor (Game Changers + manifest rules).
  SELECT
    coalesce(sum((elem->>'quantity')::int) FILTER (WHERE coalesce((elem->>'isGameChanger')::boolean, false)), 0)::int,
    coalesce(bool_or(coalesce((elem->>'ubOnlyOracle')::boolean, false)), false)
  INTO gc_count, includes_ub_
  FROM jsonb_array_elements(resolved_rows) elem;

  bracket := raw_bracket;
  IF is_commander_family AND bracket IS NOT NULL THEN
    IF gc_count >= 4 THEN
      bracket := greatest(bracket, 4);
    ELSIF gc_count >= 1 THEN
      bracket := greatest(bracket, 3);
    END IF;

    SELECT * INTO manifest_row
    FROM app.commander_bracket_manifest
    ORDER BY published_at DESC, id DESC
    LIMIT 1;
    IF FOUND THEN
      WITH norm_cards AS (
        SELECT
          app.normalize_card_lookup_name(elem->>'canonicalName') AS full_norm,
          app.normalize_card_lookup_name(split_part(elem->>'canonicalName', ' // ', 1)) AS front_norm,
          (elem->>'quantity')::int AS qty
        FROM jsonb_array_elements(resolved_rows) elem
      ),
      manifest_sets AS (
        SELECT
          ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.mld_card_names) x) AS mld,
          ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.extra_turn_card_names) x) AS extra_turns,
          ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.nonland_tutor_card_names) x) AS tutors
      )
      SELECT
        coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(ms.mld) OR c.front_norm = ANY(ms.mld)), 0)::int,
        coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(ms.extra_turns) OR c.front_norm = ANY(ms.extra_turns)), 0)::int,
        coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(ms.tutors) OR c.front_norm = ANY(ms.tutors)), 0)::int
      INTO mld_count, extra_turn_count, tutor_count
      FROM norm_cards c CROSS JOIN manifest_sets ms;

      WITH deck_names AS (
        SELECT DISTINCT n FROM (
          SELECT app.normalize_card_lookup_name(elem->>'canonicalName') AS n FROM jsonb_array_elements(resolved_rows) elem
          UNION ALL
          SELECT app.normalize_card_lookup_name(split_part(elem->>'canonicalName', ' // ', 1)) AS n FROM jsonb_array_elements(resolved_rows) elem
        ) s
      )
      SELECT
        count(*) FILTER (WHERE coalesce((combo->>'earlyGame')::boolean, false))::int,
        count(*) FILTER (WHERE NOT coalesce((combo->>'earlyGame')::boolean, false))::int
      INTO early_combo_count, late_combo_count
      FROM jsonb_array_elements(manifest_row.two_card_combos) combo
      WHERE app.normalize_card_lookup_name(coalesce(combo->>'cardA', '')) IN (SELECT n FROM deck_names)
        AND app.normalize_card_lookup_name(coalesce(combo->>'cardB', '')) IN (SELECT n FROM deck_names);

      IF mld_count > 0 OR extra_turn_count >= 3 OR early_combo_count > 0 OR tutor_count >= 6 THEN
        bracket := greatest(bracket, 4);
      ELSIF late_combo_count > 0 OR tutor_count >= 3 THEN
        bracket := greatest(bracket, 3);
      END IF;
    END IF;
  END IF;

  -- Never tag a Bracket 3+ Commander deck as 'starter' (even if from a WotC precon).
  IF is_commander_family AND bracket IS NOT NULL AND bracket >= 3 THEN
    resolved_tier := 'competitive';
  ELSIF explicit_tier IN ('starter', 'competitive') THEN
    resolved_tier := explicit_tier;
  ELSIF provider = 'mtgjson_precon' OR (bracket IS NOT NULL AND bracket <= 2) THEN
    resolved_tier := 'starter';
  ELSE
    resolved_tier := 'competitive';
  END IF;

  SELECT jsonb_agg(
    jsonb_build_object('id', def_id, 'printing', printing_id, 'section', section, 'quantity', qty)
    ORDER BY def_id, section
  ), count(*)::int
  INTO resolved, resolved_lines
  FROM (
    SELECT
      (elem->>'defId')::uuid AS def_id,
      (elem->>'printingId')::uuid AS printing_id,
      elem->>'section' AS section,
      sum((elem->>'quantity')::int)::int AS qty
    FROM jsonb_array_elements(resolved_rows) elem
    GROUP BY 1, 2, 3
  ) grouped;

  IF resolved IS NULL OR resolved_lines = 0 THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'invalid_payload', 'offendingCards', '[]'::jsonb);
  END IF;

  digest := 'sha256:' || encode(sha256(convert_to(resolved::text, 'UTF8')), 'hex');
  PERFORM pg_advisory_xact_lock(hashtextextended(provider || ':' || fmt || ':' || ref, 0));

  SELECT d.id INTO library
  FROM app.ai_system_pool_entry pool
  JOIN app.deck d ON d.id = pool.deck_id
  WHERE pool.source_provider = provider
    AND pool.format_key = fmt
    AND pool.source_deck_ref = ref
    AND d.source_kind = 'system_pool'
    AND d.mode = 'open'
    AND d.format_id = format_id_
    AND d.source_manifest_ref = digest;

  -- Never repurpose a collection-mode or account-owned deck.
  IF EXISTS (
    SELECT 1 FROM app.ai_system_pool_entry p JOIN app.deck d ON p.deck_id = d.id
    WHERE p.source_provider = provider AND p.format_key = fmt AND p.source_deck_ref = ref
      AND (d.mode <> 'open' OR d.format_id <> format_id_ OR d.source_kind <> 'system_pool')
  ) THEN
    RETURN jsonb_build_object('admitted', false, 'reason', 'ownership_conflict', 'offendingCards', '[]'::jsonb);
  END IF;

  IF library IS NULL THEN
    INSERT INTO app.deck(source_kind, system_pool_ref, source_manifest_ref, mode, format_id, name, back_id, sleeve_id, dice_id)
    VALUES (
      'system_pool', ref, digest, 'open', format_id_, title,
      (SELECT id FROM app.cosmetic WHERE kind = 'back' AND is_free AND state = 'active' ORDER BY id LIMIT 1),
      (SELECT id FROM app.cosmetic WHERE kind = 'sleeve' AND is_free AND state = 'active' ORDER BY id LIMIT 1),
      (SELECT id FROM app.cosmetic WHERE kind = 'dice' AND is_free AND state = 'active' ORDER BY id LIMIT 1)
    )
    RETURNING id INTO library;
    INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
      VALUES (library, 1, now()) RETURNING id INTO revision;
    INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
    SELECT revision, c.id, c.printing, c.section, c.quantity
    FROM jsonb_to_recordset(resolved) AS c(id uuid, printing uuid, section text, quantity integer);
    UPDATE app.deck_revision SET sealed_at = now() WHERE id = revision;
    UPDATE app.deck SET current_revision_id = revision WHERE id = library;
  ELSE
    UPDATE app.deck SET name = title WHERE id = library AND name IS DISTINCT FROM title;
  END IF;

  INSERT INTO app.ai_system_pool_entry(
    deck_id, format_key, source_provider, source_deck_ref, tier,
    commander_bracket, commander_name, commander_names, color_identity,
    archetype_tags, includes_ub, game_changer_count, points_total,
    stage2_verified, active, legality_revision_id
  )
  VALUES (
    library, fmt, provider, ref, resolved_tier,
    bracket, commander_label, commander_names_, deck_colors,
    archetype_tags_, includes_ub_, gc_count, points_sum,
    true, true, legality
  )
  ON CONFLICT (source_provider, format_key, source_deck_ref) DO UPDATE SET
    deck_id = excluded.deck_id,
    tier = excluded.tier,
    commander_bracket = excluded.commander_bracket,
    commander_name = excluded.commander_name,
    commander_names = excluded.commander_names,
    color_identity = excluded.color_identity,
    archetype_tags = excluded.archetype_tags,
    includes_ub = excluded.includes_ub,
    game_changer_count = excluded.game_changer_count,
    points_total = excluded.points_total,
    stage2_verified = true,
    active = true,
    deactivation_reason = NULL,
    legality_revision_id = excluded.legality_revision_id,
    synced_at = clock_timestamp(),
    updated_at = clock_timestamp();

  RETURN jsonb_build_object(
    'admitted', true,
    'deckId', library,
    'deckRevisionId', coalesce(revision, (SELECT current_revision_id FROM app.deck WHERE id = library)),
    'formatKey', fmt,
    'tier', resolved_tier,
    'commanderBracket', bracket,
    'commanderNames', to_jsonb(commander_names_),
    'colorIdentity', to_jsonb(deck_colors),
    'gameChangerCount', gc_count,
    'pointsTotal', points_sum
  );
END $$;

REVOKE ALL ON FUNCTION app.import_ai_pool_deck_v2(jsonb, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.import_ai_pool_deck_v2(jsonb, uuid, uuid) TO service_role;

COMMIT;
