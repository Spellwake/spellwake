-- Expand the hidden AI system_pool to support all Spellwake constructed formats,
-- partner/background commanders, rich queryable metadata, structured admission
-- diagnostics, a reusable dynamic selector RPC, legality/bracket reconciliation,
-- and non-Commander event launches.
BEGIN;

-- 1. Rich queryable metadata on app.ai_system_pool_entry (all additive).
ALTER TABLE app.ai_system_pool_entry
  ADD COLUMN IF NOT EXISTS commander_names text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS color_identity text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS archetype_tags text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS includes_ub boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS game_changer_count integer NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS points_total integer NOT NULL DEFAULT 0;

DO $constraints$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'app.ai_system_pool_entry'::regclass
      AND conname = 'ai_system_pool_entry_game_changer_count_check'
  ) THEN
    ALTER TABLE app.ai_system_pool_entry
      ADD CONSTRAINT ai_system_pool_entry_game_changer_count_check CHECK (game_changer_count >= 0);
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'app.ai_system_pool_entry'::regclass
      AND conname = 'ai_system_pool_entry_points_total_check'
  ) THEN
    ALTER TABLE app.ai_system_pool_entry
      ADD CONSTRAINT ai_system_pool_entry_points_total_check CHECK (points_total >= 0);
  END IF;
END $constraints$;

UPDATE app.ai_system_pool_entry
SET commander_names = ARRAY[commander_name]
WHERE commander_name IS NOT NULL
  AND length(btrim(commander_name)) > 0
  AND cardinality(commander_names) = 0;

ALTER TABLE app.ai_system_pool_entry
  DROP CONSTRAINT IF EXISTS ai_system_pool_entry_source_provider_check;
ALTER TABLE app.ai_system_pool_entry
  ADD CONSTRAINT ai_system_pool_entry_source_provider_check CHECK (source_provider IN (
    'mtgjson_precon',
    'edhrec_bracket',
    'mtggoldfish',
    'mtgtop8',
    'archidekt',
    'curated_seed'
  ));

CREATE INDEX IF NOT EXISTS ai_system_pool_query_idx
  ON app.ai_system_pool_entry (format_key, legality_revision_id, commander_bracket, tier)
  WHERE active AND stage2_verified;
CREATE INDEX IF NOT EXISTS ai_system_pool_commanders_gin
  ON app.ai_system_pool_entry USING gin (commander_names);
CREATE INDEX IF NOT EXISTS ai_system_pool_colors_gin
  ON app.ai_system_pool_entry USING gin (color_identity);
CREATE INDEX IF NOT EXISTS ai_system_pool_tags_gin
  ON app.ai_system_pool_entry USING gin (archetype_tags);

-- 2. Canonical card-name normalizer (diacritic folding, curly quotes, whitespace
--    collapse, and single-slash split card "Fire/Ice" -> "fire // ice").
CREATE OR REPLACE FUNCTION app.normalize_card_lookup_name(p_raw text) RETURNS text
LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $$
  SELECT regexp_replace(
    CASE
      WHEN strpos(step1, ' // ') = 0 AND step1 ~ '^[^/]+/[^/]+$'
        THEN replace(step1, '/', ' // ')
      ELSE step1
    END,
    '\s+',
    ' ',
    'g'
  )
  FROM (
    SELECT translate(
      lower(btrim(replace(replace(p_raw, chr(8216), ''''), chr(8217), ''''))),
      'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
      'aaaaaaeeeeiiiioooooouuuuyync'
    ) AS step1
  ) s;
$$;
REVOKE ALL ON FUNCTION app.normalize_card_lookup_name(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.normalize_card_lookup_name(text) TO service_role;

CREATE INDEX IF NOT EXISTS card_definition_norm_name_idx
  ON app.card_definition (app.normalize_card_lookup_name(name));
CREATE INDEX IF NOT EXISTS card_definition_norm_front_name_idx
  ON app.card_definition (app.normalize_card_lookup_name(split_part(name, ' // ', 1)))
  WHERE position(' // ' IN name) > 0;

-- 3. Expose canonical Game Changers (including unambiguous DFC front faces),
--    active bracket manifest, normalized CanLander points, and fresh-revision
--    active bucket counts.
CREATE OR REPLACE FUNCTION app.ai_pool_bracket_rules() RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH gc_names AS (
    SELECT DISTINCT app.normalize_card_lookup_name(d.name) AS n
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
      'twoCardCombos', two_card_combos
    ) FROM app.commander_bracket_manifest ORDER BY published_at DESC, id DESC LIMIT 1),
    'canlanderPoints', (SELECT pts FROM canlander_pts),
    'poolInventory', (SELECT buckets FROM inventory)
  )
$$;
REVOKE ALL ON FUNCTION app.ai_pool_bracket_rules()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.ai_pool_bracket_rules() TO service_role;

-- 4. Format-agnostic, cast-safe, CTE-based AI pool admission RPC (zero temp tables).
--    Validates all 18 Spellwake constructed formats, front-face commander & partner
--    eligibility, PDH uncommon-commander / common-99 rules, Oathbreaker PW-contained
--    color identity, TLR MV<=3 (fail-closed on NULL), CanLander Vintage pool + fail-closed
--    10-point budget, Oracle copy-limit exceptions, stage2_playable / release programs,
--    and defense-in-depth bracket floor (Game Changers + synced bracket manifest).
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
      SELECT c.id, c.name, c.type_line, c.mana_value, c.color_identity,
             c.is_game_changer, c.ub_only_oracle, c.stage2_playable
      FROM (
        SELECT
          d.*,
          CASE
            WHEN app.normalize_card_lookup_name(d.name) = r.norm_name THEN 1
            ELSE 2
          END AS match_rank
        FROM app.card_definition d
        WHERE d.type_line IS DISTINCT FROM 'Card // Card'
          AND (
            app.normalize_card_lookup_name(d.name) = r.norm_name
            OR (
              position(' // ' IN d.name) > 0
              AND app.normalize_card_lookup_name(split_part(d.name, ' // ', 1)) = r.norm_name
            )
          )
      ) c
      WHERE c.match_rank = (
        SELECT min(
          CASE
            WHEN app.normalize_card_lookup_name(d2.name) = r.norm_name THEN 1
            ELSE 2
          END
        )
        FROM app.card_definition d2
        WHERE d2.type_line IS DISTINCT FROM 'Card // Card'
          AND (
            app.normalize_card_lookup_name(d2.name) = r.norm_name
            OR (
              position(' // ' IN d2.name) > 0
              AND app.normalize_card_lookup_name(split_part(d2.name, ' // ', 1)) = r.norm_name
            )
          )
      )
      -- Only accept when the best match rank resolves unambiguously to 1 card.
      AND (
        SELECT count(*)
        FROM app.card_definition d3
        WHERE d3.type_line IS DISTINCT FROM 'Card // Card'
          AND (
            (c.match_rank = 1 AND app.normalize_card_lookup_name(d3.name) = r.norm_name)
            OR (
              c.match_rank = 2
              AND position(' // ' IN d3.name) > 0
              AND app.normalize_card_lookup_name(split_part(d3.name, ' // ', 1)) = r.norm_name
            )
          )
      ) = 1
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

-- Backwards-compatible boolean wrapper with exact prior signature.
CREATE OR REPLACE FUNCTION app.import_ai_pool_deck(
  p_candidate jsonb, p_release uuid, p_commander_legality uuid
) RETURNS boolean
LANGUAGE sql SECURITY DEFINER SET search_path = '' AS $$
  SELECT coalesce((app.import_ai_pool_deck_v2(p_candidate, p_release, p_commander_legality)->>'admitted')::boolean, false);
$$;

REVOKE ALL ON FUNCTION app.import_ai_pool_deck(jsonb, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.import_ai_pool_deck(jsonb, uuid, uuid) TO service_role;

-- 5. Reusable server-only dynamic AI pool selector RPC (VOLATILE because of random(),
--    strict cast-safe JSONB parsing, proper colorless [] filter, Collection tier guard).
CREATE OR REPLACE FUNCTION app.select_ai_pool_deck(p_query jsonb) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  uuid_re constant text := '^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$';
  raw_text text;
  req_format_id uuid;
  req_format_key text;
  play_mode text;
  req_legality uuid;
  req_release uuid;
  req_tier text;
  welcome_active boolean := false;
  target_bracket int;
  exact_bracket boolean := false;
  allow_ub boolean := true;
  req_archetype text;
  has_color_filter boolean := false;
  req_colors text[] := ARRAY[]::text[];
  exclude_deck_ids uuid[] := ARRAY[]::uuid[];
  exclude_rev_ids uuid[] := ARRAY[]::uuid[];
  exclude_cmd_defs uuid[] := ARRAY[]::uuid[];
  fmt_id uuid;
  fmt_key text;
  effective_format_id uuid;
  resolved_legality uuid;
  chosen record;
BEGIN
  IF p_query IS NULL OR jsonb_typeof(p_query) <> 'object' THEN
    RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
  END IF;

  -- Safe UUID parsing.
  IF p_query ? 'formatId' AND jsonb_typeof(p_query->'formatId') <> 'null' THEN
    raw_text := btrim(p_query->>'formatId');
    IF jsonb_typeof(p_query->'formatId') <> 'string' OR raw_text !~ uuid_re THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    req_format_id := raw_text::uuid;
  END IF;

  req_format_key := lower(btrim(coalesce(p_query->>'formatKey', '')));
  play_mode := lower(btrim(coalesce(p_query->>'playMode', 'open')));
  IF play_mode NOT IN ('open', 'collection') THEN
    RETURN jsonb_build_object('found', false, 'reason', 'invalid_mode');
  END IF;

  IF p_query ? 'legalityRevisionId' AND jsonb_typeof(p_query->'legalityRevisionId') <> 'null' THEN
    raw_text := btrim(p_query->>'legalityRevisionId');
    IF jsonb_typeof(p_query->'legalityRevisionId') <> 'string' OR raw_text !~ uuid_re THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    req_legality := raw_text::uuid;
  END IF;

  IF p_query ? 'releaseId' AND jsonb_typeof(p_query->'releaseId') <> 'null' THEN
    raw_text := btrim(p_query->>'releaseId');
    IF jsonb_typeof(p_query->'releaseId') <> 'string' OR raw_text !~ uuid_re THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    req_release := raw_text::uuid;
  END IF;

  IF p_query ? 'targetBracket' AND jsonb_typeof(p_query->'targetBracket') <> 'null' THEN
    IF jsonb_typeof(p_query->'targetBracket') <> 'number' OR (p_query->>'targetBracket') !~ '^[1-5]$' THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    target_bracket := (p_query->>'targetBracket')::int;
  END IF;

  IF p_query ? 'exactBracket' AND jsonb_typeof(p_query->'exactBracket') <> 'null' THEN
    IF jsonb_typeof(p_query->'exactBracket') <> 'boolean' THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    exact_bracket := (p_query->>'exactBracket')::boolean;
  END IF;

  IF p_query ? 'allowUniversesBeyond' AND jsonb_typeof(p_query->'allowUniversesBeyond') <> 'null' THEN
    IF jsonb_typeof(p_query->'allowUniversesBeyond') <> 'boolean' THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    allow_ub := (p_query->>'allowUniversesBeyond')::boolean;
  END IF;

  IF p_query ? 'welcomeMilestonesActive' AND jsonb_typeof(p_query->'welcomeMilestonesActive') <> 'null' THEN
    IF jsonb_typeof(p_query->'welcomeMilestonesActive') <> 'boolean' THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    welcome_active := (p_query->>'welcomeMilestonesActive')::boolean;
  END IF;

  req_tier := NULLIF(lower(btrim(coalesce(p_query->>'tier', ''))), '');
  IF req_tier IS NOT NULL AND req_tier NOT IN ('starter', 'competitive') THEN
    RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
  END IF;
  req_archetype := NULLIF(lower(btrim(coalesce(p_query->>'archetypeTag', ''))), '');

  -- Validate & extract UUID arrays safely.
  IF p_query ? 'excludeDeckIds' AND jsonb_typeof(p_query->'excludeDeckIds') <> 'null' THEN
    IF jsonb_typeof(p_query->'excludeDeckIds') <> 'array' OR EXISTS (
      SELECT 1 FROM jsonb_array_elements(p_query->'excludeDeckIds') e
      WHERE jsonb_typeof(e) <> 'string' OR (e #>> '{}') !~ uuid_re
    ) THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    SELECT coalesce(array_agg((e #>> '{}')::uuid), ARRAY[]::uuid[]) INTO exclude_deck_ids
    FROM jsonb_array_elements(p_query->'excludeDeckIds') e;
  END IF;

  IF p_query ? 'excludeRevisionIds' AND jsonb_typeof(p_query->'excludeRevisionIds') <> 'null' THEN
    IF jsonb_typeof(p_query->'excludeRevisionIds') <> 'array' OR EXISTS (
      SELECT 1 FROM jsonb_array_elements(p_query->'excludeRevisionIds') e
      WHERE jsonb_typeof(e) <> 'string' OR (e #>> '{}') !~ uuid_re
    ) THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    SELECT coalesce(array_agg((e #>> '{}')::uuid), ARRAY[]::uuid[]) INTO exclude_rev_ids
    FROM jsonb_array_elements(p_query->'excludeRevisionIds') e;
  END IF;

  IF p_query ? 'excludeCommanderDefinitionIds' AND jsonb_typeof(p_query->'excludeCommanderDefinitionIds') <> 'null' THEN
    IF jsonb_typeof(p_query->'excludeCommanderDefinitionIds') <> 'array' OR EXISTS (
      SELECT 1 FROM jsonb_array_elements(p_query->'excludeCommanderDefinitionIds') e
      WHERE jsonb_typeof(e) <> 'string' OR (e #>> '{}') !~ uuid_re
    ) THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    SELECT coalesce(array_agg((e #>> '{}')::uuid), ARRAY[]::uuid[]) INTO exclude_cmd_defs
    FROM jsonb_array_elements(p_query->'excludeCommanderDefinitionIds') e;
  END IF;

  -- Properly preserve empty array [] as an explicit colorless filter!
  IF p_query ? 'colorIdentity' AND jsonb_typeof(p_query->'colorIdentity') <> 'null' THEN
    IF jsonb_typeof(p_query->'colorIdentity') <> 'array' THEN
      RETURN jsonb_build_object('found', false, 'reason', 'invalid_query');
    END IF;
    has_color_filter := true;
    SELECT coalesce(array_agg(DISTINCT upper(btrim(c)) ORDER BY upper(btrim(c))), ARRAY[]::text[])
    INTO req_colors
    FROM jsonb_array_elements_text(p_query->'colorIdentity') AS c
    WHERE length(btrim(c)) > 0;
  END IF;

  IF req_format_id IS NOT NULL THEN
    SELECT id, key INTO fmt_id, fmt_key FROM app.format WHERE id = req_format_id;
  ELSIF req_format_key <> '' THEN
    SELECT id, key INTO fmt_id, fmt_key FROM app.format WHERE key = req_format_key;
  END IF;
  IF fmt_id IS NULL THEN
    RETURN jsonb_build_object('found', false, 'reason', 'unknown_format');
  END IF;

  -- Collection Play tier invariants (fail-closed):
  -- Welcome Milestones strictly draw starter (<= B2); post-Welcome 60-card strictly draws competitive.
  IF play_mode = 'collection' THEN
    IF welcome_active THEN
      req_tier := 'starter';
    ELSIF req_tier IS NULL AND fmt_key <> 'commander' THEN
      req_tier := 'competitive';
    END IF;
  END IF;

  IF fmt_key = 'canadian-highlander' THEN
    SELECT id INTO effective_format_id FROM app.format WHERE key = 'vintage';
  ELSE
    effective_format_id := fmt_id;
  END IF;

  IF fmt_key = 'commander' AND req_legality IS NOT NULL THEN
    resolved_legality := req_legality;
  ELSIF req_legality IS NOT NULL AND EXISTS (
    SELECT 1 FROM app.card_legality cl
    WHERE cl.legality_revision_id = req_legality AND cl.format_id = effective_format_id
  ) THEN
    resolved_legality := req_legality;
  ELSE
    SELECT lr.id INTO resolved_legality
    FROM app.legality_revision lr
    WHERE lr.effective_at <= statement_timestamp()
      AND EXISTS (
        SELECT 1 FROM app.card_legality cl
        WHERE cl.legality_revision_id = lr.id AND cl.format_id = effective_format_id
      )
    ORDER BY lr.effective_at DESC, lr.id DESC
    LIMIT 1;
  END IF;

  IF resolved_legality IS NULL THEN
    RETURN jsonb_build_object('found', false, 'reason', 'no_legality_revision');
  END IF;

  SELECT
    pool.deck_id,
    r.id AS deck_revision_id,
    pool.format_key,
    pool.tier,
    power.bracket AS resolved_bracket,
    pool.commander_names,
    pool.color_identity,
    pool.includes_ub,
    pool.source_provider
  INTO chosen
  FROM app.ai_system_pool_entry pool
  JOIN app.deck d ON d.id = pool.deck_id AND d.source_kind = 'system_pool'
  JOIN app.format f ON f.id = d.format_id AND f.key = pool.format_key
  JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.sealed_at IS NOT NULL
  LEFT JOIN app.deck_bracket_assessment assessment ON assessment.deck_revision_id = r.id
  CROSS JOIN LATERAL (
    SELECT greatest(pool.commander_bracket, assessment.deterministic_floor, assessment.assessed_bracket) AS bracket
  ) power
  WHERE d.format_id = fmt_id
    AND d.mode = 'open'
    AND pool.active
    AND pool.stage2_verified
    AND pool.legality_revision_id = resolved_legality
    AND (req_tier IS NULL OR pool.tier = req_tier)
    AND (NOT (play_mode = 'collection' AND welcome_active AND fmt_key = 'commander') OR coalesce(power.bracket, 2) <= 2)
    AND (allow_ub OR NOT pool.includes_ub)
    AND (req_archetype IS NULL OR req_archetype = ANY(pool.archetype_tags))
    AND (NOT has_color_filter OR (pool.color_identity <@ req_colors AND req_colors <@ pool.color_identity))
    -- Only enforce exact bracket on Commander where brackets 1..5 are defined.
    AND (NOT exact_bracket OR fmt_key <> 'commander' OR target_bracket IS NULL OR power.bracket = target_bracket)
    AND NOT EXISTS (
      SELECT 1 FROM app.deck_entry de
      JOIN app.card_definition c ON c.id = de.definition_id
      WHERE de.revision_id = r.id
        AND (
          c.stage2_playable IS FALSE
          OR (fmt_key <> 'commander' AND c.stage2_playable IS NOT TRUE)
          OR (
            fmt_key = 'commander' AND req_release IS NOT NULL AND NOT EXISTS (
              SELECT 1 FROM app.card_definition_revision cr
              JOIN app.release_card_program cp
                ON cp.definition_revision_id = cr.id AND cp.release_id = req_release
              WHERE cr.definition_id = de.definition_id
            )
          )
        )
    )
  ORDER BY
    (
      pool.deck_id = ANY(exclude_deck_ids)
      OR r.id = ANY(exclude_rev_ids)
      OR EXISTS (
        SELECT 1 FROM app.deck_entry cmd
        WHERE cmd.revision_id = r.id
          AND cmd.section = 'commander'
          AND cmd.definition_id = ANY(exclude_cmd_defs)
      )
    ),
    CASE WHEN fmt_key = 'commander' AND target_bracket IS NOT NULL AND power.bracket IS NOT NULL
      THEN abs(power.bracket - target_bracket)
      ELSE 0
    END,
    CASE WHEN req_tier IS NOT NULL THEN 0
      WHEN pool.tier = 'competitive' THEN 0
      ELSE 1
    END,
    random()
  LIMIT 1;

  IF NOT FOUND THEN
    RETURN jsonb_build_object('found', false, 'reason', 'empty_pool');
  END IF;

  RETURN jsonb_build_object(
    'found', true,
    'deckId', chosen.deck_id,
    'deckRevisionId', chosen.deck_revision_id,
    'formatKey', chosen.format_key,
    'tier', chosen.tier,
    'commanderBracket', chosen.resolved_bracket,
    'commanderNames', to_jsonb(chosen.commander_names),
    'colorIdentity', to_jsonb(chosen.color_identity),
    'includesUb', chosen.includes_ub,
    'sourceProvider', chosen.source_provider
  );
END $$;

REVOKE ALL ON FUNCTION app.select_ai_pool_deck(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.select_ai_pool_deck(jsonb) TO service_role;

-- 6. Upgrade app.prune_illegal_ai_system_pool_decks so:
--    - CanLander points join on the active CanLander points revision (NOT Vintage's revision!)
--    - Pauper Commander prunes any deck with a 'restricted' (uncommon-only) card in section='main'
--    - Surviving CanLander decks refresh points_total accurately.
CREATE OR REPLACE FUNCTION app.prune_illegal_ai_system_pool_decks(
  p_format_id uuid,
  p_legality_revision_id uuid
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt_key text;
  effective_format_id uuid;
  canlander_points_rev uuid;
  deactivated integer := 0;
BEGIN
  IF p_format_id IS NULL OR p_legality_revision_id IS NULL THEN
    RETURN 0;
  END IF;

  SELECT key INTO fmt_key FROM app.format WHERE id = p_format_id;
  IF fmt_key IS NULL THEN
    RETURN 0;
  END IF;

  IF fmt_key = 'canadian-highlander' THEN
    SELECT id INTO effective_format_id FROM app.format WHERE key = 'vintage';
    SELECT legality_revision_id INTO canlander_points_rev
    FROM app.canlander_points_sync_run
    WHERE status = 'published' AND legality_revision_id IS NOT NULL
    ORDER BY checked_at DESC, id DESC
    LIMIT 1;
    IF canlander_points_rev IS NULL THEN
      SELECT fcp.legality_revision_id INTO canlander_points_rev
      FROM app.format_card_points fcp
      JOIN app.legality_revision lr ON lr.id = fcp.legality_revision_id
      WHERE fcp.format_id = p_format_id
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;
    END IF;
  ELSE
    effective_format_id := p_format_id;
  END IF;

  IF effective_format_id IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.card_legality
    WHERE format_id = effective_format_id
      AND legality_revision_id = p_legality_revision_id
  ) THEN
    RETURN 0;
  END IF;

  UPDATE app.ai_system_pool_entry e
  SET active = false,
      deactivation_reason = 'legality_revision_pruned',
      updated_at = clock_timestamp()
  FROM app.deck d
  WHERE d.id = e.deck_id
    AND d.format_id = p_format_id
    AND e.active
    AND (
      d.current_revision_id IS NULL
      OR NOT EXISTS (
        SELECT 1 FROM app.deck_entry de WHERE de.revision_id = d.current_revision_id
      )
      OR EXISTS (
        SELECT 1
        FROM (
          SELECT de.definition_id, sum(de.quantity) AS total_qty
          FROM app.deck_entry de
          WHERE de.revision_id = d.current_revision_id
          GROUP BY de.definition_id
        ) grouped
        LEFT JOIN app.card_legality cl
          ON cl.definition_id = grouped.definition_id
         AND cl.format_id = effective_format_id
         AND cl.legality_revision_id = p_legality_revision_id
        WHERE coalesce(cl.status, 'not_legal') NOT IN ('legal', 'restricted')
           OR (cl.status = 'restricted' AND grouped.total_qty > 1)
      )
      OR (
        fmt_key IN ('commander', 'predh', 'duel', 'paupercommander', 'oathbreaker', 'tlr')
        AND EXISTS (
          SELECT 1
          FROM app.deck_entry de
          JOIN app.card_legality cl
            ON cl.definition_id = de.definition_id
           AND cl.format_id = effective_format_id
           AND cl.legality_revision_id = p_legality_revision_id
          WHERE de.revision_id = d.current_revision_id
            AND de.section <> 'commander'
            AND cl.status = 'restricted'
        )
      )
      OR (
        fmt_key = 'canadian-highlander'
        AND canlander_points_rev IS NOT NULL
        AND (
          SELECT coalesce(sum(fcp.points * de.quantity), 0)
          FROM app.deck_entry de
          JOIN app.format_card_points fcp
            ON fcp.format_id = p_format_id
           AND fcp.legality_revision_id = canlander_points_rev
           AND fcp.definition_id = de.definition_id
          WHERE de.revision_id = d.current_revision_id
        ) > 10
      )
    );

  GET DIAGNOSTICS deactivated = ROW_COUNT;

  UPDATE app.ai_system_pool_entry e
  SET legality_revision_id = p_legality_revision_id,
      points_total = CASE
        WHEN fmt_key = 'canadian-highlander' AND canlander_points_rev IS NOT NULL THEN (
          SELECT coalesce(sum(fcp.points * de.quantity), 0)::int
          FROM app.deck_entry de
          JOIN app.format_card_points fcp
            ON fcp.format_id = p_format_id
           AND fcp.legality_revision_id = canlander_points_rev
           AND fcp.definition_id = de.definition_id
          WHERE de.revision_id = d.current_revision_id
        )
        ELSE e.points_total
      END,
      updated_at = clock_timestamp()
  FROM app.deck d
  WHERE d.id = e.deck_id
    AND d.format_id = p_format_id
    AND e.active;

  RETURN deactivated;
END $$;

REVOKE ALL ON FUNCTION app.prune_illegal_ai_system_pool_decks(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.prune_illegal_ai_system_pool_decks(uuid, uuid) TO service_role;

-- 7. Update app.provision_event_backing_room:
--    - Only apply Commander release overrides when ev is Commander
--    - Order bots by count of USABLE lent decks (via room_seat_can_use_deck)
--    - Prefer avoiding commander collisions across ALL seated players on multi-deck loans
--    - Delegate pool picks to app.select_ai_pool_deck.
CREATE OR REPLACE FUNCTION app.provision_event_backing_room(
  p_event_id uuid, p_profile_id uuid DEFAULT NULL,
  p_legality uuid DEFAULT NULL, p_release uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  ev_format_key text;
  lobby app.room;
  launched app.match;
  bot app.room_slot;
  selected uuid;
  target_bracket int;
  result jsonb;
  pool_pick jsonb;
  profile uuid;
  effective_legality uuid;
  effective_release uuid;
  used_revs uuid[];
  used_cmds uuid[];
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure <> 'single_match' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;
  SELECT key INTO ev_format_key FROM app.format WHERE id = ev.format_id;

  IF ev_format_key = 'commander' THEN
    profile := coalesce(p_profile_id, ev.table_profile_revision_id);
    effective_legality := p_legality;
    effective_release := p_release;
  ELSE
    profile := ev.table_profile_revision_id;
    effective_legality := NULL;
    effective_release := NULL;
  END IF;

  SELECT * INTO lobby FROM app.room WHERE launch_event_id = ev.id FOR NO KEY UPDATE;
  SELECT * INTO launched FROM app.match WHERE event_id = ev.id OR room_id = lobby.id;
  IF FOUND THEN
    IF launched.state = 'active' AND launched.current_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'active', 'matchId', launched.id, 'gameId', launched.current_game_id));
    ELSIF launched.state = 'ready' AND launched.reserved_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'reserved', 'matchId', launched.id, 'gameId', launched.reserved_game_id));
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'already resolved'));
  END IF;
  IF ev.format_id IS NULL OR profile IS NULL OR ev.play_mode <> 'open' OR ev.is_ranked THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unsupported table'));
  END IF;

  IF lobby.id IS NULL THEN
    INSERT INTO app.room(launch_event_id, host_id, format_id, profile_id, mode, visibility,
      competitive, structure, state, revision, countdown_at, allow_custom_cards, share_host_decks)
    VALUES (ev.id, ev.host_account_id, ev.format_id, profile, ev.play_mode, 'private',
      false, 'bo1', 'countdown', 0, clock_timestamp(), ev.allow_custom_cards, ev.share_host_decks)
    RETURNING * INTO lobby;
    INSERT INTO app.room_slot(room_id, seat_index, account_id, sponsor_id, controller_kind,
      ai_tier, team_ref, deck_revision_id, ready)
    SELECT lobby.id, seat_index, account_id, sponsor_account_id, controller_kind,
      coalesce(ai_tier, 'normal'), team_ref, deck_revision_id, controller_kind = 'human'
    FROM app.event_participant WHERE event_id = ev.id AND NOT dropped ORDER BY seat_index;
  END IF;

  IF lobby.host_id IS DISTINCT FROM ev.host_account_id OR lobby.profile_id <> profile
     OR lobby.format_id <> ev.format_id OR lobby.state NOT IN ('lobby', 'countdown')
     OR EXISTS (
       SELECT 1 FROM (SELECT * FROM app.event_participant WHERE event_id = ev.id AND NOT dropped) p
       FULL JOIN (SELECT * FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL) s
         ON p.seat_index = s.seat_index
       WHERE p.id IS NULL OR s.id IS NULL OR p.controller_kind <> s.controller_kind
          OR p.account_id IS DISTINCT FROM s.account_id OR p.sponsor_account_id IS DISTINCT FROM s.sponsor_id
          OR p.team_ref IS DISTINCT FROM s.team_ref
          OR (s.controller_kind = 'human' AND p.deck_revision_id IS DISTINCT FROM s.deck_revision_id)
          OR (s.controller_kind = 'ai' AND (s.sponsor_id IS DISTINCT FROM lobby.host_id
              OR s.ai_tier IS DISTINCT FROM p.ai_tier))
     ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'roster changed'));
  END IF;

  IF ev_format_key = 'commander' THEN
    SELECT coalesce(ev.commander_bracket, round(avg(greatest(a.deterministic_floor, a.assessed_bracket))), 2)::int
      INTO target_bracket
    FROM app.room_slot s
    JOIN app.deck_bracket_assessment a ON a.deck_revision_id = s.deck_revision_id
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'human';
  ELSE
    target_bracket := NULL;
  END IF;

  -- Resolve bots with the fewest USABLE lent decks first; pool bots resolve last.
  FOR bot IN SELECT s.* FROM app.room_slot s
    JOIN app.event_participant p ON p.event_id = ev.id AND p.seat_index = s.seat_index AND NOT p.dropped
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'ai'
    ORDER BY nullif((
      SELECT count(*) FROM app.event_lent_deck l
      WHERE l.event_id = ev.id AND l.participant_id = p.id
        AND l.host_account_id = lobby.host_id
        AND app.room_seat_can_use_deck(lobby.id, lobby.host_id, l.deck_revision_id, 'ai')
    ), 0) NULLS LAST, s.seat_index
  LOOP
    IF EXISTS (SELECT 1 FROM app.ai_runner_binding WHERE room_slot_id = bot.id AND desired_state = 'running') THEN
      CONTINUE;
    END IF;
    selected := bot.deck_revision_id;
    IF selected IS NULL THEN
      SELECT loan.deck_revision_id INTO selected
      FROM app.event_participant participant
      JOIN app.event_lent_deck loan ON loan.event_id = participant.event_id AND loan.participant_id = participant.id
      WHERE participant.event_id = ev.id AND participant.seat_index = bot.seat_index
        AND loan.host_account_id = lobby.host_id AND NOT participant.dropped
        AND app.room_seat_can_use_deck(lobby.id, lobby.host_id, loan.deck_revision_id, 'ai')
      ORDER BY
        EXISTS (
          SELECT 1 FROM app.room_slot other
          WHERE other.room_id = lobby.id AND other.retired_at IS NULL
            AND other.controller_kind = 'ai'
            AND other.deck_revision_id = loan.deck_revision_id
        ),
        EXISTS (
          SELECT 1 FROM app.room_slot other
          WHERE other.room_id = lobby.id AND other.retired_at IS NULL
            AND (
              other.deck_revision_id = loan.deck_revision_id
              OR EXISTS (
                SELECT 1 FROM app.deck_entry used
                JOIN app.deck_entry cand
                  ON cand.definition_id = used.definition_id
                 AND cand.revision_id = loan.deck_revision_id
                 AND cand.section = 'commander'
                WHERE used.revision_id = other.deck_revision_id
                  AND used.section = 'commander'
              )
            )
        ),
        random()
      LIMIT 1;
    END IF;

    IF selected IS NULL THEN
      SELECT coalesce(array_agg(DISTINCT other.deck_revision_id), ARRAY[]::uuid[])
      INTO used_revs
      FROM app.room_slot other
      WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      SELECT coalesce(array_agg(DISTINCT cmd.definition_id), ARRAY[]::uuid[])
      INTO used_cmds
      FROM app.room_slot other
      JOIN app.deck_entry cmd ON cmd.revision_id = other.deck_revision_id AND cmd.section = 'commander'
      WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      pool_pick := app.select_ai_pool_deck(jsonb_build_object(
        'formatId', ev.format_id,
        'playMode', ev.play_mode,
        'legalityRevisionId', effective_legality,
        'releaseId', effective_release,
        'targetBracket', target_bracket,
        'exactBracket', (ev_format_key = 'commander' AND ev.commander_bracket IS NOT NULL),
        'excludeRevisionIds', to_jsonb(used_revs),
        'excludeCommanderDefinitionIds', to_jsonb(used_cmds)
      ));
      IF coalesce((pool_pick->>'found')::boolean, false) THEN
        selected := (pool_pick->>'deckRevisionId')::uuid;
      END IF;
    END IF;

    IF selected IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('botDeck', 'unavailable'));
    END IF;
    result := app.bootstrap_ai_slot(lobby.host_id, bot.id, lobby.revision, selected, gen_random_uuid());
    IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
    SELECT * INTO lobby FROM app.room WHERE id = lobby.id;
  END LOOP;

  IF EXISTS (SELECT 1 FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL
    AND controller_kind = 'ai' AND NOT app.ai_slot_ready(id)) THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'preparing'));
  END IF;

  IF lobby.state = 'lobby' THEN
    UPDATE app.room_slot SET ready = true WHERE room_id = lobby.id AND retired_at IS NULL AND controller_kind = 'human';
    UPDATE app.room SET state = 'countdown', countdown_at = clock_timestamp(), revision = revision + 1
    WHERE id = lobby.id RETURNING * INTO lobby;
  END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'phase', 'ready', 'roomId', lobby.id, 'revision', lobby.revision::text));
END $$;

REVOKE ALL ON FUNCTION app.provision_event_backing_room(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.provision_event_backing_room(uuid, uuid, uuid, uuid) TO service_role;

-- 8. Expose formatKey in start_event response (fail loudly if expected markers are missing).
DO $start_event_format$
DECLARE
  body text := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker text := '''singleMatch'', ev.tournament_structure = ''single_match'',';
  resume_marker text := '''singleMatch'', true, ''hostFeeCreditedCoins'', ''0''';
BEGIN
  IF position('''formatKey''' IN body) = 0 THEN
    IF position(marker IN body) = 0 OR position(resume_marker IN body) = 0 THEN
      RAISE EXCEPTION 'Unrecognized start_event definition when adding formatKey';
    END IF;
    body := replace(
      body,
      marker,
      marker || ' ''formatKey'', (SELECT key FROM app.format WHERE id = ev.format_id),'
    );
    body := replace(
      body,
      resume_marker,
      resume_marker || ', ''formatKey'', (SELECT key FROM app.format WHERE id = ev.format_id)'
    );
    EXECUTE body;
  END IF;
END $start_event_format$;

-- 9. Reconcile active AI pool decks against legality revisions, Stage 2 playability,
--    and Game Changer updates. Respects an optional pinned Commander legality revision
--    so active CommanderRelease manifests are never stranded.
DROP FUNCTION IF EXISTS app.reconcile_ai_system_pool_legality();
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

  -- Refresh Game Changer counts and clamp Commander brackets/tiers upward if needed.
  WITH gc_recalc AS (
    SELECT
      e.deck_id,
      coalesce(sum(de.quantity) FILTER (WHERE c.is_game_changer), 0)::int AS new_gc
    FROM app.ai_system_pool_entry e
    JOIN app.deck d ON d.id = e.deck_id
    JOIN app.deck_entry de ON de.revision_id = d.current_revision_id
    JOIN app.card_definition c ON c.id = de.definition_id
    WHERE e.active AND e.commander_bracket IS NOT NULL
    GROUP BY e.deck_id
  )
  UPDATE app.ai_system_pool_entry e
  SET game_changer_count = g.new_gc,
      commander_bracket = CASE
        WHEN g.new_gc >= 4 THEN greatest(e.commander_bracket, 4)
        WHEN g.new_gc >= 1 THEN greatest(e.commander_bracket, 3)
        ELSE e.commander_bracket
      END,
      tier = CASE
        WHEN greatest(
          e.commander_bracket,
          CASE WHEN g.new_gc >= 4 THEN 4 WHEN g.new_gc >= 1 THEN 3 ELSE 1 END
        ) >= 3 THEN 'competitive'
        ELSE e.tier
      END,
      updated_at = clock_timestamp()
  FROM gc_recalc g
  WHERE e.deck_id = g.deck_id
    AND (
      e.game_changer_count IS DISTINCT FROM g.new_gc
      OR (g.new_gc >= 4 AND e.commander_bracket < 4)
      OR (g.new_gc >= 1 AND e.commander_bracket < 3)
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

-- 10. Run AI system_pool sync daily so new sets, precons, and post-ban meta decks
--     populate automatically instead of waiting a full week.
DO $schedule_ai_pool_daily$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-ai-pool-daily',
      '0 6 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['ai_system_pool']);$cmd$
    );
  END IF;
END $schedule_ai_pool_daily$;

NOTIFY pgrst, 'reload schema';
COMMIT;
