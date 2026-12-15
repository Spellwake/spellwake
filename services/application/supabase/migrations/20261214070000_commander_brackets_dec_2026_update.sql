-- Commander Brackets Beta Update (December 14, 2026):
-- 1. Add `permanent_fast_mana_card_names` to `app.commander_bracket_manifest`
--    (12 canonical WotC Permanent Fast Mana Game Changers; Sol Ring excluded) and
--    expose it in `read_active_commander_bracket_manifest`, `publish_commander_bracket_manifest`,
--    and `ai_pool_bracket_rules`.
-- 2. Align `import_ai_pool_deck_v2` and `reconcile_ai_system_pool_legality` with WotC's
--    Dec 14, 2026 deterministic floors:
--      - Bracket 5 (Unlimited): MLD >= 1, Game Changers >= 7, or Permanent Fast Mana >= 4
--      - Bracket 4 (High-Power): Game Changers 4..=6, Permanent Fast Mana 1..=3,
--        Extra Turns >= 2, or ANY 2-card combo (early/late carve-out removed)
--      - Bracket 3 (Clash): Game Changers 1..=3 (0 Permanent Fast Mana)
--      - Remove non-WotC nonland-tutor count floor escalation.
-- 3. Update Bracket 5 scheduled event titles (`Unlimited (Bracket 5)`).
-- 4. Run `commander_brackets` automation sync daily (05:00 UTC) so future Scryfall/WotC
--    updates propagate within 24 hours instead of weekly on Mondays.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Extend app.commander_bracket_manifest with Permanent Fast Mana list
-- ---------------------------------------------------------------------------
ALTER TABLE app.commander_bracket_manifest
  ADD COLUMN IF NOT EXISTS permanent_fast_mana_card_names text[] NOT NULL DEFAULT ARRAY[
    'ancient tomb',
    'chrome mox',
    'gaea''s cradle',
    'gemstone caverns',
    'grim monolith',
    'lion''s eye diamond',
    'mana vault',
    'mishra''s workshop',
    'mox amber',
    'mox diamond',
    'mox opal',
    'serra''s sanctum'
  ]::text[];

GRANT SELECT (permanent_fast_mana_card_names)
  ON app.commander_bracket_manifest TO authenticated;

CREATE OR REPLACE FUNCTION app.read_active_commander_bracket_manifest() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  row_data app.commander_bracket_manifest;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO row_data
  FROM app.commander_bracket_manifest
  ORDER BY published_at DESC, id DESC
  LIMIT 1;

  IF row_data.id IS NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('manifest', NULL));
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'manifest', jsonb_build_object(
        'id', row_data.id,
        'sourceDigest', row_data.source_digest,
        'mldCardNames', to_jsonb(row_data.mld_card_names),
        'extraTurnCardNames', to_jsonb(row_data.extra_turn_card_names),
        'nonlandTutorCardNames', to_jsonb(row_data.nonland_tutor_card_names),
        'permanentFastManaCardNames', to_jsonb(row_data.permanent_fast_mana_card_names),
        'twoCardCombos', row_data.two_card_combos,
        'gameChangerCount', row_data.game_changer_count,
        'publishedAt', to_char(row_data.published_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      )
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_active_commander_bracket_manifest()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_active_commander_bracket_manifest() TO authenticated;

DROP FUNCTION IF EXISTS app.publish_commander_bracket_manifest(
  text, text[], text[], text[], jsonb, integer, timestamptz, timestamptz
);

CREATE FUNCTION app.publish_commander_bracket_manifest(
  p_source_digest text,
  p_mld text[],
  p_extra_turns text[],
  p_tutors text[],
  p_two_card_combos jsonb,
  p_game_changer_count integer,
  p_scryfall_updated_at timestamptz,
  p_spellbook_updated_at timestamptz,
  p_permanent_fast_mana text[] DEFAULT ARRAY[
    'ancient tomb',
    'chrome mox',
    'gaea''s cradle',
    'gemstone caverns',
    'grim monolith',
    'lion''s eye diamond',
    'mana vault',
    'mishra''s workshop',
    'mox amber',
    'mox diamond',
    'mox opal',
    'serra''s sanctum'
  ]::text[]
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  manifest_id uuid;
BEGIN
  INSERT INTO app.commander_bracket_manifest (
    source_digest, mld_card_names, extra_turn_card_names, nonland_tutor_card_names,
    permanent_fast_mana_card_names, two_card_combos, game_changer_count,
    scryfall_tags_updated_at, spellbook_updated_at
  ) VALUES (
    p_source_digest,
    coalesce(p_mld, ARRAY[]::text[]),
    coalesce(p_extra_turns, ARRAY[]::text[]),
    coalesce(p_tutors, ARRAY[]::text[]),
    coalesce(
      p_permanent_fast_mana,
      ARRAY[
        'ancient tomb',
        'chrome mox',
        'gaea''s cradle',
        'gemstone caverns',
        'grim monolith',
        'lion''s eye diamond',
        'mana vault',
        'mishra''s workshop',
        'mox amber',
        'mox diamond',
        'mox opal',
        'serra''s sanctum'
      ]::text[]
    ),
    coalesce(p_two_card_combos, '[]'::jsonb),
    coalesce(p_game_changer_count, 0),
    p_scryfall_updated_at,
    p_spellbook_updated_at
  )
  ON CONFLICT (source_digest) DO NOTHING
  RETURNING id INTO manifest_id;

  IF manifest_id IS NULL THEN
    SELECT id INTO STRICT manifest_id
    FROM app.commander_bracket_manifest
    WHERE source_digest = p_source_digest;
  END IF;
  RETURN manifest_id;
END $$;

REVOKE ALL ON FUNCTION app.publish_commander_bracket_manifest(
  text, text[], text[], text[], jsonb, integer, timestamptz, timestamptz, text[]
) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.publish_commander_bracket_manifest(
  text, text[], text[], text[], jsonb, integer, timestamptz, timestamptz, text[]
) TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Expose permanentFastManaCardNames in app.ai_pool_bracket_rules()
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.ai_pool_bracket_rules() RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH gc_names AS (
    SELECT app.normalize_card_lookup_name(d.name) AS n
    FROM app.card_definition d
    WHERE d.is_game_changer
    UNION
    SELECT app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) AS n
    FROM app.card_definition d
    WHERE d.is_game_changer AND position(' // ' IN d.name) > 0
      AND (
        SELECT count(*) FROM app.card_definition d2
        WHERE d2.type_line IS DISTINCT FROM 'Card // Card'
          AND app.normalize_card_lookup_name(split_part(d2.name, ' // ', 1))
            = app.normalize_card_lookup_name(split_part(d.name, ' // ', 1))
      ) = 1
  ),
  canlander_rev AS (
    SELECT legality_revision_id
    FROM app.canlander_points_sync_run
    WHERE status = 'published' AND legality_revision_id IS NOT NULL
    ORDER BY checked_at DESC, id DESC
    LIMIT 1
  ),
  canlander_pts AS (
    SELECT coalesce(jsonb_object_agg(n, pts), '{}'::jsonb) AS pts
    FROM (
      SELECT app.normalize_card_lookup_name(d.name) AS n, max(fcp.points) AS pts
      FROM app.format_card_points fcp
      JOIN app.format f ON f.id = fcp.format_id AND f.key = 'canadian-highlander'
      JOIN app.card_definition d ON d.id = fcp.definition_id
      JOIN canlander_rev r ON r.legality_revision_id = fcp.legality_revision_id
      GROUP BY 1
      UNION
      SELECT app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) AS n, max(fcp.points) AS pts
      FROM app.format_card_points fcp
      JOIN app.format f ON f.id = fcp.format_id AND f.key = 'canadian-highlander'
      JOIN app.card_definition d ON d.id = fcp.definition_id
      JOIN canlander_rev r ON r.legality_revision_id = fcp.legality_revision_id
      WHERE position(' // ' IN d.name) > 0
      GROUP BY 1
    ) expanded
  ),
  latest_revs AS (
    SELECT
      f.key AS format_key,
      (
        SELECT lr.id
        FROM app.legality_revision lr
        WHERE lr.effective_at <= statement_timestamp()
          AND EXISTS (
            SELECT 1 FROM app.card_legality cl
            WHERE cl.legality_revision_id = lr.id
              AND cl.format_id = CASE
                WHEN f.key = 'canadian-highlander'
                  THEN (SELECT id FROM app.format WHERE key = 'vintage')
                ELSE f.id
              END
          )
        ORDER BY lr.effective_at DESC, lr.id DESC
        LIMIT 1
      ) AS latest_legality_id
    FROM app.format f
  ),
  inventory AS (
    SELECT coalesce(jsonb_agg(jsonb_build_object(
      'formatKey', format_key,
      'tier', tier,
      'commanderBracket', commander_bracket,
      'activeCount', cnt
    ) ORDER BY format_key, commander_bracket NULLS FIRST, tier), '[]'::jsonb) AS buckets
    FROM (
      SELECT e.format_key, e.tier, e.commander_bracket, count(*)::int AS cnt
      FROM app.ai_system_pool_entry e
      JOIN latest_revs lr ON lr.format_key = e.format_key
      WHERE e.active
        AND e.stage2_verified
        AND (lr.latest_legality_id IS NULL OR e.legality_revision_id = lr.latest_legality_id)
      GROUP BY e.format_key, e.tier, e.commander_bracket
    ) grouped
  )
  SELECT jsonb_build_object(
    'gameChangers', coalesce((SELECT jsonb_agg(n ORDER BY n) FROM gc_names), '[]'::jsonb),
    'manifest', (SELECT jsonb_build_object(
      'sourceDigest', source_digest,
      'mldCardNames', mld_card_names,
      'extraTurnCardNames', extra_turn_card_names,
      'nonlandTutorCardNames', nonland_tutor_card_names,
      'permanentFastManaCardNames', permanent_fast_mana_card_names,
      'twoCardCombos', two_card_combos
    ) FROM app.commander_bracket_manifest ORDER BY published_at DESC, id DESC LIMIT 1),
    'canlanderPoints', (SELECT pts FROM canlander_pts),
    'poolInventory', (SELECT buckets FROM inventory)
  )
$$;

REVOKE ALL ON FUNCTION app.ai_pool_bracket_rules()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.ai_pool_bracket_rules() TO service_role;

-- ---------------------------------------------------------------------------
-- 3. Update app.import_ai_pool_deck_v2 to enforce Dec 14, 2026 bracket floors
--    while preserving the live function body (including Crucible admission).
-- ---------------------------------------------------------------------------
DO $patch_import_ai_pool_deck_v2_brackets$
DECLARE
  fn_src text;
  old_block text;
  new_block text;
BEGIN
  fn_src := replace(
    pg_get_functiondef('app.import_ai_pool_deck_v2(jsonb,uuid,uuid)'::regprocedure),
    chr(13),
    ''
  );

  old_block := $old$  bracket := raw_bracket;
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
  END IF;$old$;

  new_block := $new$  bracket := raw_bracket;
  IF is_commander_family AND bracket IS NOT NULL THEN
    IF gc_count >= 7 THEN
      bracket := greatest(bracket, 5);
    ELSIF gc_count >= 4 THEN
      bracket := greatest(bracket, 4);
    ELSIF gc_count >= 1 THEN
      bracket := greatest(bracket, 3);
    END IF;

    SELECT * INTO manifest_row
    FROM app.commander_bracket_manifest
    ORDER BY published_at DESC, id DESC
    LIMIT 1;

    -- Count Permanent Fast Mana Game Changers (Dec 14, 2026 rules; Sol Ring excluded),
    -- falling back to the canonical 12-card list if no manifest has been published yet.
    WITH norm_cards AS (
      SELECT
        app.normalize_card_lookup_name(elem->>'canonicalName') AS full_norm,
        app.normalize_card_lookup_name(split_part(elem->>'canonicalName', ' // ', 1)) AS front_norm,
        (elem->>'quantity')::int AS qty
      FROM jsonb_array_elements(resolved_rows) elem
    ),
    fast_mana_set AS (
      SELECT ARRAY(
        SELECT app.normalize_card_lookup_name(x)
        FROM unnest(
          CASE
            WHEN manifest_row.id IS NOT NULL THEN manifest_row.permanent_fast_mana_card_names
            ELSE ARRAY[
              'ancient tomb', 'chrome mox', 'gaea''s cradle', 'gemstone caverns',
              'grim monolith', 'lion''s eye diamond', 'mana vault', 'mishra''s workshop',
              'mox amber', 'mox diamond', 'mox opal', 'serra''s sanctum'
            ]::text[]
          END
        ) x
      ) AS fast_mana
    )
    SELECT coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(fm.fast_mana) OR c.front_norm = ANY(fm.fast_mana)), 0)::int
    INTO tutor_count
    FROM norm_cards c CROSS JOIN fast_mana_set fm;

    IF tutor_count >= 4 THEN
      bracket := greatest(bracket, 5);
    ELSIF tutor_count >= 1 THEN
      bracket := greatest(bracket, 4);
    END IF;

    IF manifest_row.id IS NOT NULL THEN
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
          ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.extra_turn_card_names) x) AS extra_turns
      )
      SELECT
        coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(ms.mld) OR c.front_norm = ANY(ms.mld)), 0)::int,
        coalesce(sum(c.qty) FILTER (WHERE c.full_norm = ANY(ms.extra_turns) OR c.front_norm = ANY(ms.extra_turns)), 0)::int
      INTO mld_count, extra_turn_count
      FROM norm_cards c CROSS JOIN manifest_sets ms;

      WITH deck_names AS (
        SELECT DISTINCT n FROM (
          SELECT app.normalize_card_lookup_name(elem->>'canonicalName') AS n FROM jsonb_array_elements(resolved_rows) elem
          UNION ALL
          SELECT app.normalize_card_lookup_name(split_part(elem->>'canonicalName', ' // ', 1)) AS n FROM jsonb_array_elements(resolved_rows) elem
        ) s
      )
      SELECT count(*)::int, 0
      INTO early_combo_count, late_combo_count
      FROM jsonb_array_elements(manifest_row.two_card_combos) combo
      WHERE app.normalize_card_lookup_name(coalesce(combo->>'cardA', '')) IN (SELECT n FROM deck_names)
        AND app.normalize_card_lookup_name(coalesce(combo->>'cardB', '')) IN (SELECT n FROM deck_names);

      IF mld_count > 0 THEN
        bracket := greatest(bracket, 5);
      ELSIF extra_turn_count >= 2 OR early_combo_count > 0 THEN
        bracket := greatest(bracket, 4);
      END IF;
    END IF;
  END IF;$new$;

  IF position(old_block IN fn_src) = 0 THEN
    RAISE EXCEPTION 'expected bracket evaluation block not found in app.import_ai_pool_deck_v2';
  END IF;

  fn_src := replace(fn_src, old_block, new_block);
  EXECUTE fn_src;
END $patch_import_ai_pool_deck_v2_brackets$;

-- ---------------------------------------------------------------------------
-- 4. Upgrade app.reconcile_ai_system_pool_legality to enforce full Dec 14, 2026
--    Commander bracket floors (GCs, Permanent Fast Mana, MLD, Extra Turns, Combos).
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.reconcile_ai_system_pool_legality(
  p_commander_legality uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt record;
  effective_format_id uuid;
  latest_rev uuid;
  pruned_unsupported int := 0;
  pruned_legality int := 0;
  rebracketed int := 0;
  manifest_row app.commander_bracket_manifest;
  mld_list text[];
  extra_turn_list text[];
  fast_mana_list text[];
  combos_json jsonb;
BEGIN
  -- Deactivate decks with disabled or unverified Stage 2 cards and clear stage2_verified.
  UPDATE app.ai_system_pool_entry e
  SET active = false,
      stage2_verified = false,
      deactivation_reason = 'stage2_card_disabled',
      updated_at = clock_timestamp()
  FROM app.deck d
  WHERE d.id = e.deck_id
    AND e.active
    AND (
      d.current_revision_id IS NULL
      OR EXISTS (
        SELECT 1 FROM app.deck_entry de
        JOIN app.card_definition c ON c.id = de.definition_id
        WHERE de.revision_id = d.current_revision_id
          AND (
            c.stage2_playable IS FALSE
            OR (e.format_key <> 'commander' AND c.stage2_playable IS NOT TRUE)
          )
      )
    );
  GET DIAGNOSTICS pruned_unsupported = ROW_COUNT;

  SELECT * INTO manifest_row
  FROM app.commander_bracket_manifest
  ORDER BY published_at DESC, id DESC
  LIMIT 1;

  mld_list := CASE
    WHEN manifest_row.id IS NOT NULL
      THEN ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.mld_card_names) x)
    ELSE ARRAY[]::text[]
  END;
  extra_turn_list := CASE
    WHEN manifest_row.id IS NOT NULL
      THEN ARRAY(SELECT app.normalize_card_lookup_name(x) FROM unnest(manifest_row.extra_turn_card_names) x)
    ELSE ARRAY[]::text[]
  END;
  fast_mana_list := ARRAY(
    SELECT app.normalize_card_lookup_name(x)
    FROM unnest(
      CASE
        WHEN manifest_row.id IS NOT NULL THEN manifest_row.permanent_fast_mana_card_names
        ELSE ARRAY[
          'ancient tomb', 'chrome mox', 'gaea''s cradle', 'gemstone caverns',
          'grim monolith', 'lion''s eye diamond', 'mana vault', 'mishra''s workshop',
          'mox amber', 'mox diamond', 'mox opal', 'serra''s sanctum'
        ]::text[]
      END
    ) x
  );
  combos_json := coalesce(manifest_row.two_card_combos, '[]'::jsonb);

  -- Refresh Game Changer counts and clamp Commander brackets/tiers upward using Dec 14, 2026 rules.
  WITH deck_cards AS (
    SELECT
      e.deck_id,
      de.quantity,
      c.is_game_changer,
      app.normalize_card_lookup_name(c.name) AS full_norm,
      app.normalize_card_lookup_name(split_part(c.name, ' // ', 1)) AS front_norm
    FROM app.ai_system_pool_entry e
    JOIN app.deck d ON d.id = e.deck_id
    JOIN app.deck_entry de ON de.revision_id = d.current_revision_id
    JOIN app.card_definition c ON c.id = de.definition_id
    WHERE e.active AND e.commander_bracket IS NOT NULL
  ),
  deck_counts AS (
    SELECT
      dc.deck_id,
      coalesce(sum(dc.quantity) FILTER (WHERE dc.is_game_changer), 0)::int AS new_gc,
      coalesce(sum(dc.quantity) FILTER (WHERE dc.full_norm = ANY(fast_mana_list) OR dc.front_norm = ANY(fast_mana_list)), 0)::int AS fm_count,
      coalesce(sum(dc.quantity) FILTER (WHERE dc.full_norm = ANY(mld_list) OR dc.front_norm = ANY(mld_list)), 0)::int AS mld_count,
      coalesce(sum(dc.quantity) FILTER (WHERE dc.full_norm = ANY(extra_turn_list) OR dc.front_norm = ANY(extra_turn_list)), 0)::int AS et_count,
      array_agg(DISTINCT dc.full_norm) || array_agg(DISTINCT dc.front_norm) AS all_names
    FROM deck_cards dc
    GROUP BY dc.deck_id
  ),
  deck_floors AS (
    SELECT
      dc.deck_id,
      dc.new_gc,
      GREATEST(
        CASE
          WHEN dc.new_gc >= 7 OR dc.fm_count >= 4 OR dc.mld_count > 0 THEN 5
          WHEN dc.new_gc >= 4 OR dc.fm_count >= 1 OR dc.et_count >= 2 THEN 4
          WHEN dc.new_gc >= 1 THEN 3
          ELSE 1
        END,
        CASE
          WHEN EXISTS (
            SELECT 1
            FROM jsonb_array_elements(combos_json) combo
            WHERE app.normalize_card_lookup_name(coalesce(combo->>'cardA', '')) = ANY(dc.all_names)
              AND app.normalize_card_lookup_name(coalesce(combo->>'cardB', '')) = ANY(dc.all_names)
          ) THEN 4
          ELSE 1
        END
      )::int AS required_floor
    FROM deck_counts dc
  )
  UPDATE app.ai_system_pool_entry e
  SET game_changer_count = f.new_gc,
      commander_bracket = greatest(e.commander_bracket, f.required_floor),
      tier = CASE
        WHEN greatest(e.commander_bracket, f.required_floor) >= 3 THEN 'competitive'
        ELSE e.tier
      END,
      updated_at = clock_timestamp()
  FROM deck_floors f
  WHERE e.deck_id = f.deck_id
    AND (
      e.game_changer_count IS DISTINCT FROM f.new_gc
      OR e.commander_bracket < f.required_floor
    );
  GET DIAGNOSTICS rebracketed = ROW_COUNT;

  FOR fmt IN
    SELECT DISTINCT f.id, f.key
    FROM app.ai_system_pool_entry e
    JOIN app.deck d ON d.id = e.deck_id
    JOIN app.format f ON f.id = d.format_id
    WHERE e.active
  LOOP
    IF fmt.key = 'commander' AND p_commander_legality IS NOT NULL THEN
      latest_rev := p_commander_legality;
    ELSE
      IF fmt.key = 'canadian-highlander' THEN
        SELECT id INTO effective_format_id FROM app.format WHERE key = 'vintage';
      ELSE
        effective_format_id := fmt.id;
      END IF;
      IF effective_format_id IS NULL THEN
        CONTINUE;
      END IF;

      SELECT lr.id INTO latest_rev
      FROM app.legality_revision lr
      WHERE lr.effective_at <= statement_timestamp()
        AND EXISTS (
          SELECT 1 FROM app.card_legality cl
          WHERE cl.legality_revision_id = lr.id AND cl.format_id = effective_format_id
        )
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;
    END IF;

    IF latest_rev IS NOT NULL THEN
      pruned_legality := pruned_legality + app.prune_illegal_ai_system_pool_decks(fmt.id, latest_rev);
    END IF;
  END LOOP;

  RETURN jsonb_build_object(
    'prunedLegality', pruned_legality,
    'prunedUnsupported', pruned_unsupported,
    'rebracketed', rebracketed
  );
END $$;

REVOKE ALL ON FUNCTION app.reconcile_ai_system_pool_legality(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reconcile_ai_system_pool_legality(uuid) TO service_role;

-- ---------------------------------------------------------------------------
-- 5. Update Bracket 5 scheduled event titles (`Unlimited (Bracket 5)`)
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule
SET title = 'Unlimited (Bracket 5)',
    trophy_title = 'Unlimited Bracket 5 Champion'
WHERE slot_key IN ('sat-commander-b5-west', 'sun-commander-b5')
   OR (commander_bracket = 5 AND title = 'cEDH (Bracket 5)');

-- ---------------------------------------------------------------------------
-- 6. Move commander_brackets automation sync from weekly Monday to daily 05:00 UTC
-- ---------------------------------------------------------------------------
DO $schedule_daily_commander_brackets$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-weekly-community-rules',
      '0 5 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['commander_brackets']);$cmd$
    );
  END IF;
END $schedule_daily_commander_brackets$;

COMMIT;
