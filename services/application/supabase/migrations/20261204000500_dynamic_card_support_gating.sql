-- Dynamic Scryfall card support gating & autonomous catalogue ingestion:
-- 1. Track Stage 1 (Oracle parser) + Stage 2 (rules engine lowering & validation)
--    support status directly on `app.card_definition`.
-- 2. Silently omit unsupported cards (`stage2_playable = false`) from both
--    grouped card search (`app.read_my_cards`) and per-printing browse/search
--    (`app.search_cards_rich`), while leaving `NULL` (unclassified synthetic test
--    fixtures) unaffected until evaluated by the sync runner.
-- 3. Upgrade `app.upsert_card_sets_metadata` to insert newly announced/spoiled sets
--    and add `app.upsert_dynamic_catalogue_cards` for autonomous Scryfall sync.

ALTER TABLE app.card_definition
  ADD COLUMN IF NOT EXISTS stage1_parsed boolean,
  ADD COLUMN IF NOT EXISTS stage2_playable boolean,
  ADD COLUMN IF NOT EXISTS compiler_revision text
    CHECK (compiler_revision IS NULL OR length(btrim(compiler_revision)) BETWEEN 1 AND 128),
  ADD COLUMN IF NOT EXISTS support_checked_at timestamptz;

CREATE INDEX IF NOT EXISTS card_definition_playable_idx
  ON app.card_definition (id)
  WHERE stage2_playable IS DISTINCT FROM false;

-- Upgrade set metadata upsert so newly announced/spoiled Scryfall sets are inserted automatically.
CREATE OR REPLACE FUNCTION app.upsert_card_sets_metadata(p_sets jsonb) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item jsonb;
  affected_count integer := 0;
  v_ext_ref text;
  v_code text;
  v_name text;
  v_set_type text;
  v_released date;
  v_key_art text;
  v_icon text;
  v_card_count integer;
BEGIN
  IF jsonb_typeof(p_sets) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'sets array required';
  END IF;
  FOR item IN SELECT * FROM jsonb_array_elements(p_sets) LOOP
    v_ext_ref := nullif(btrim(item->>'externalSetRef'), '');
    v_code := nullif(btrim(item->>'code'), '');
    v_name := nullif(btrim(item->>'name'), '');
    v_set_type := nullif(btrim(item->>'setType'), '');
    v_released := (nullif(btrim(item->>'releasedAt'), ''))::date;
    v_key_art := nullif(btrim(item->>'keyArtUrl'), '');
    v_icon := nullif(btrim(item->>'iconSvgUrl'), '');
    v_card_count := (nullif(btrim(item->>'cardCount'), ''))::integer;

    IF v_ext_ref IS NULL THEN
      CONTINUE;
    END IF;

    UPDATE app.card_set
    SET code = coalesce(v_code, code),
        name = coalesce(v_name, name),
        set_type = coalesce(v_set_type, set_type),
        released_at = coalesce(v_released, released_at),
        key_art_url = coalesce(v_key_art, key_art_url),
        icon_svg_url = coalesce(v_icon, icon_svg_url),
        card_count = coalesce(v_card_count, card_count)
    WHERE external_set_ref = v_ext_ref
       OR (v_code IS NOT NULL AND lower(code) = lower(v_code));

    IF FOUND THEN
      affected_count := affected_count + 1;
    ELSIF v_code IS NOT NULL AND v_name IS NOT NULL THEN
      INSERT INTO app.card_set (
        external_set_ref, name, code, set_type, released_at, key_art_url, icon_svg_url, card_count
      ) VALUES (
        v_ext_ref, v_name, v_code, v_set_type, v_released, v_key_art, v_icon, v_card_count
      )
      ON CONFLICT DO NOTHING;
      IF FOUND THEN
        affected_count := affected_count + 1;
      END IF;
    END IF;
  END LOOP;
  RETURN affected_count;
END $$;

-- Upsert dynamically evaluated card definitions and printings from Scryfall sync.
CREATE OR REPLACE FUNCTION app.upsert_dynamic_catalogue_cards(
  p_definitions jsonb,
  p_printings jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item jsonb;
  defs_upserted integer := 0;
  printings_upserted integer := 0;
  v_oracle_ref text;
  v_name text;
  v_def_id uuid;
  v_set_id uuid;
  v_ext_printing_ref text;
  v_finish text;
  v_rarity text;
BEGIN
  IF jsonb_typeof(p_definitions) IS DISTINCT FROM 'array'
     OR jsonb_typeof(p_printings) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'definitions and printings arrays required';
  END IF;

  FOR item IN SELECT * FROM jsonb_array_elements(p_definitions) LOOP
    v_oracle_ref := nullif(btrim(item->>'oracleRef'), '');
    v_name := nullif(btrim(item->>'name'), '');
    IF v_oracle_ref IS NULL OR v_name IS NULL THEN
      CONTINUE;
    END IF;

    INSERT INTO app.card_definition (
      oracle_ref,
      name,
      is_game_changer,
      ub_only_oracle,
      type_line,
      mana_value,
      colors,
      color_identity,
      edhrec_rank,
      stage1_parsed,
      stage2_playable,
      compiler_revision,
      support_checked_at
    ) VALUES (
      v_oracle_ref,
      v_name,
      COALESCE((item->>'isGameChanger')::boolean, false),
      COALESCE((item->>'ubOnlyOracle')::boolean, false),
      nullif(btrim(item->>'typeLine'), ''),
      (nullif(btrim(item->>'manaValue'), ''))::numeric(10,2),
      CASE WHEN jsonb_typeof(item->'colors') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'colors'))
        ELSE NULL END,
      CASE WHEN jsonb_typeof(item->'colorIdentity') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'colorIdentity'))
        ELSE NULL END,
      (nullif(btrim(item->>'edhrecRank'), ''))::integer,
      (item->>'stage1Parsed')::boolean,
      (item->>'stage2Playable')::boolean,
      nullif(btrim(item->>'compilerRevision'), ''),
      clock_timestamp()
    )
    ON CONFLICT (oracle_ref) DO UPDATE
    SET name = EXCLUDED.name,
        is_game_changer = EXCLUDED.is_game_changer,
        ub_only_oracle = EXCLUDED.ub_only_oracle,
        type_line = COALESCE(EXCLUDED.type_line, app.card_definition.type_line),
        mana_value = COALESCE(EXCLUDED.mana_value, app.card_definition.mana_value),
        colors = COALESCE(EXCLUDED.colors, app.card_definition.colors),
        color_identity = COALESCE(EXCLUDED.color_identity, app.card_definition.color_identity),
        edhrec_rank = COALESCE(EXCLUDED.edhrec_rank, app.card_definition.edhrec_rank),
        stage1_parsed = EXCLUDED.stage1_parsed,
        stage2_playable = EXCLUDED.stage2_playable,
        compiler_revision = EXCLUDED.compiler_revision,
        support_checked_at = clock_timestamp();

    defs_upserted := defs_upserted + 1;
  END LOOP;

  FOR item IN SELECT * FROM jsonb_array_elements(p_printings) LOOP
    v_oracle_ref := nullif(btrim(item->>'oracleRef'), '');
    v_ext_printing_ref := nullif(btrim(item->>'externalPrintingRef'), '');
    v_finish := COALESCE(nullif(btrim(item->>'finish'), ''), 'nonfoil');
    v_rarity := COALESCE(nullif(btrim(item->>'rarity'), ''), 'common');

    IF v_oracle_ref IS NULL OR v_ext_printing_ref IS NULL THEN
      CONTINUE;
    END IF;

    SELECT id INTO v_def_id FROM app.card_definition WHERE oracle_ref = v_oracle_ref;
    SELECT id INTO v_set_id FROM app.card_set WHERE lower(code) = lower(btrim(COALESCE(item->>'setCode', '')));

    IF v_def_id IS NULL OR v_set_id IS NULL THEN
      CONTINUE;
    END IF;

    INSERT INTO app.printing (
      definition_id,
      set_id,
      external_printing_ref,
      rarity,
      finish,
      image_ref,
      collector_number,
      language,
      is_universes_beyond,
      promo_types,
      border_color,
      layout,
      square_corners,
      back_image_ref,
      frame_effects,
      reference_price_usd
    ) VALUES (
      v_def_id,
      v_set_id,
      v_ext_printing_ref,
      v_rarity,
      v_finish,
      nullif(btrim(item->>'imageRef'), ''),
      nullif(btrim(item->>'collectorNumber'), ''),
      COALESCE(nullif(btrim(item->>'language'), ''), 'en'),
      COALESCE((item->>'isUniversesBeyond')::boolean, false),
      CASE WHEN jsonb_typeof(item->'promoTypes') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'promoTypes'))
        ELSE NULL END,
      nullif(btrim(item->>'borderColor'), ''),
      nullif(btrim(item->>'layout'), ''),
      COALESCE((item->>'squareCorners')::boolean, false),
      nullif(btrim(item->>'backImageRef'), ''),
      CASE WHEN jsonb_typeof(item->'frameEffects') = 'array'
        THEN ARRAY(SELECT jsonb_array_elements_text(item->'frameEffects'))
        ELSE NULL END,
      (nullif(btrim(item->>'referencePriceUsd'), ''))::numeric(12,2)
    )
    ON CONFLICT (external_printing_ref, finish) DO UPDATE
    SET rarity = EXCLUDED.rarity,
        image_ref = COALESCE(EXCLUDED.image_ref, app.printing.image_ref),
        collector_number = COALESCE(EXCLUDED.collector_number, app.printing.collector_number),
        is_universes_beyond = EXCLUDED.is_universes_beyond,
        promo_types = COALESCE(EXCLUDED.promo_types, app.printing.promo_types),
        border_color = COALESCE(EXCLUDED.border_color, app.printing.border_color),
        layout = COALESCE(EXCLUDED.layout, app.printing.layout),
        square_corners = EXCLUDED.square_corners,
        back_image_ref = COALESCE(EXCLUDED.back_image_ref, app.printing.back_image_ref),
        frame_effects = COALESCE(EXCLUDED.frame_effects, app.printing.frame_effects),
        reference_price_usd = COALESCE(EXCLUDED.reference_price_usd, app.printing.reference_price_usd);

    printings_upserted := printings_upserted + 1;
  END LOOP;

  RETURN jsonb_build_object(
    'definitionsUpserted', defs_upserted,
    'printingsUpserted', printings_upserted
  );
END $$;

REVOKE ALL ON FUNCTION app.upsert_dynamic_catalogue_cards(jsonb, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.upsert_dynamic_catalogue_cards(jsonb, jsonb)
  TO service_role;

-- List all official cards currently gated off (`stage2_playable = false`) so developers
-- and AI agents can inspect blockers and re-evaluate them after parser/engine fixes.
CREATE OR REPLACE FUNCTION app.read_unsupported_card_definitions(
  p_limit integer DEFAULT 500
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  clamped integer := LEAST(GREATEST(COALESCE(p_limit, 500), 1), 5000);
  rows jsonb;
BEGIN
  SELECT COALESCE(jsonb_agg(to_jsonb(t) ORDER BY t.name ASC), '[]'::jsonb)
  INTO rows
  FROM (
    SELECT
      d.id,
      d.oracle_ref AS "oracleRef",
      d.name,
      d.stage1_parsed AS "stage1Parsed",
      d.stage2_playable AS "stage2Playable",
      d.compiler_revision AS "compilerRevision",
      d.support_checked_at AS "supportCheckedAt"
    FROM app.card_definition d
    WHERE d.stage2_playable = false
    ORDER BY d.name ASC
    LIMIT clamped
  ) t;
  RETURN rows;
END $$;

REVOKE ALL ON FUNCTION app.read_unsupported_card_definitions(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_unsupported_card_definitions(integer)
  TO service_role;

-- Read the last stored revision marker for an automation sync domain so hourly ticks
-- can short-circuit in ~150ms when neither Scryfall's bulk export nor our compiler changed.
CREATE OR REPLACE FUNCTION app.read_automation_sync_revision(
  p_domain text
) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT remote_updated_at
  FROM app.automation_sync_state
  WHERE domain = p_domain;
$$;

REVOKE ALL ON FUNCTION app.read_automation_sync_revision(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_automation_sync_revision(text)
  TO service_role;

-- Move scryfall_catalog to an hourly check (`15 * * * *` UTC) with skip-if-unchanged
-- fingerprinting, while keeping mtgjson_sealed on its 6-hour cadence.
DO $reschedule_scryfall_hourly$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-sync-hourly-scryfall',
      '15 * * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['scryfall_catalog']);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-sync-6h-mtg-data',
      '15 */6 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['mtgjson_sealed']);$cmd$
    );
  END IF;
END $reschedule_scryfall_hourly$;

-- Silently omit unsupported official cards (`stage2_playable = false`) from grouped card search.
CREATE OR REPLACE FUNCTION app.read_my_cards(
  p_query text,
  p_exact boolean,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
  needle text := lower(btrim(p_query));
BEGIN
  IF p_query IS NULL OR length(p_query) > 1024 OR p_exact IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
    OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
    FROM app.card_definition d
    WHERE d.stage2_playable IS DISTINCT FROM false
      AND (
        CASE
          WHEN p_exact THEN lower(d.name) = needle
          WHEN needle = '' THEN true
          ELSE strpos(lower(d.name), needle) > 0
        END
      )
      AND (p_after IS NULL OR d.id > p_after)
      AND (
        NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
        OR EXISTS (
          SELECT 1
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND NOT app.is_excluded_non_product_set(s.code, s.name)
        )
      )
    ORDER BY d.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

-- Silently omit unsupported official cards (`stage2_playable = false`) from per-printing browse & search.
CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q text := NULLIF(btrim(COALESCE(p_query, '')), '');
  after_tier integer;
  after_released date;
  after_set_code text;
  after_price numeric(12,2);
  after_edhrec integer;
  after_name text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  IF p_after IS NOT NULL THEN
    SELECT
      CASE
        WHEN s.released_at IS NOT NULL
          AND s.released_at <= CURRENT_DATE
          AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
          AND COALESCE(s.card_count, 0) >= 80
          AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
        THEN 0
        ELSE 1
      END,
      COALESCE(s.released_at, '1900-01-01'::date),
      lower(COALESCE(s.code, '')),
      COALESCE(p.reference_price_usd, -1::numeric(12,2)),
      COALESCE(d.edhrec_rank, 2147483647),
      lower(d.name)
    INTO after_tier, after_released, after_set_code, after_price, after_edhrec, after_name
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_after;
  END IF;

  IF q IS NULL THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        CASE
          WHEN s.released_at IS NOT NULL
            AND s.released_at <= CURRENT_DATE
            AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
            AND COALESCE(s.card_count, 0) >= 80
            AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
          THEN 0
          ELSE 1
        END AS sort_tier,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(COALESCE(s.code, '')) AS sort_set_code,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_tier IS NULL
        OR sort_tier > after_tier
        OR (sort_tier = after_tier AND (
          sort_released < after_released
          OR (sort_released = after_released AND (
            sort_set_code > after_set_code
            OR (sort_set_code = after_set_code AND (
              sort_price < after_price
              OR (sort_price = after_price AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ))
        ))
      ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_tier,
        c.sort_released,
        c.sort_set_code,
        c.sort_price,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  ELSE
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(d.name) LIKE '%' || lower(q) || '%'
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_edhrec IS NULL
        OR sort_edhrec > after_edhrec
        OR (sort_edhrec = after_edhrec AND (
          sort_price < after_price
          OR (sort_price = after_price AND (
            sort_released < after_released
            OR (sort_released = after_released AND (
              sort_name > after_name
              OR (sort_name = after_name AND id > p_after)
            ))
          ))
        ))
      ORDER BY sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_edhrec,
        c.sort_price,
        c.sort_released,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  END IF;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'printingId')::uuid;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', items, 'nextCursor', cursor_id)
  );
END $$;
