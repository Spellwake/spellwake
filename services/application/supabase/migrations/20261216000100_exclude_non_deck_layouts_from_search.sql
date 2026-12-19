-- Exclude in-game-only and non-collectible card layouts (Planechase planes &
-- phenomena, Archenemy schemes, Vanguard cards, tokens, emblems, art series,
-- and Jumpstart front cards) from collectible/builder card search and printing
-- queries, matching `crates/contracts/catalogue-policy.v1.json`.
--
-- Previously only `app.is_excluded_non_product_set(s.code, s.name)` was checked,
-- which let Planechase planes printed in mainline Commander sets (e.g. MOC, WHO),
-- Archenemy schemes printed in Commander sets (DSC), tokens printed in SLD/PLST/WC,
-- and Scene Box art cards (AFIC/ALTC) leak into Deck Builder and Cube Builder search.

CREATE OR REPLACE FUNCTION app.read_my_cards(p_query text, p_exact boolean, p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
  needle text := translate(
    lower(btrim(p_query)),
    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
    'aaaaaaeeeeiiiioooooouuuuyync'
  );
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
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
      AND (
        CASE
          WHEN p_exact THEN translate(
            lower(d.name),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) = needle
          WHEN needle = '' THEN true
          ELSE strpos(
            translate(
              lower(d.name),
              'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
              'aaaaaaeeeeiiiioooooouuuuyync'
            ),
            needle
          ) > 0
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
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
        )
      )
    ORDER BY d.id LIMIT p_limit
  ) page;

  -- Front-face fallback for double-faced cards exported without " // Back Face"
  -- (e.g. "Delver of Secrets" -> "Delver of Secrets // Insectile Aberration").
  IF p_exact AND needle <> '' AND jsonb_array_length(result) = 0 AND p_after IS NULL THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND strpos(d.name, ' // ') > 0
        AND translate(
          lower(split_part(d.name, ' // ', 1)),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) = needle
        AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        AND (
          NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
          OR EXISTS (
            SELECT 1
            FROM app.printing p
            JOIN app.card_set s ON s.id = p.set_id
            WHERE p.definition_id = d.id
              AND NOT app.is_excluded_non_product_set(s.code, s.name)
              AND lower(COALESCE(p.layout, '')) NOT IN (
                'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
              )
          )
        )
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $function$;

CREATE OR REPLACE FUNCTION app.read_my_printings(
  p_definition uuid,
  p_name text,
  p_set_code text,
  p_collector text,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF (p_definition IS NULL) = (p_name IS NULL) OR p_definition = '00000000-0000-0000-0000-000000000000'::uuid
    OR (p_name IS NOT NULL AND length(p_name) NOT BETWEEN 1 AND 1024)
    OR (p_set_code IS NOT NULL AND length(p_set_code) NOT BETWEEN 1 AND 16)
    OR (p_collector IS NOT NULL AND length(p_collector) NOT BETWEEN 1 AND 128)
    OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result FROM (
    SELECT p.id, jsonb_build_object(
      'id', p.id,
      'definitionId', p.definition_id,
      'externalPrintingRef', p.external_printing_ref,
      'rarity', p.rarity,
      'finish', p.finish,
      'collectorNumber', p.collector_number,
      'language', p.language,
      'promoTypes', to_jsonb(p.promo_types),
      'frameEffects', to_jsonb(p.frame_effects),
      'borderColor', p.border_color,
      'layout', p.layout,
      'squareCorners', p.square_corners,
      'fullArt', p.full_art,
      'backImageRef', p.back_image_ref,
      'isUniversesBeyond', p.is_universes_beyond,
      'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
    ) entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    JOIN app.card_definition d ON d.id = p.definition_id
    WHERE (p_definition IS NULL OR p.definition_id = p_definition)
      AND (p_name IS NULL OR lower(d.name) = lower(btrim(p_name)))
      AND (p_set_code IS NULL OR lower(s.code) = lower(p_set_code))
      AND (p_collector IS NULL OR p.collector_number = p_collector)
      AND (p_after IS NULL OR p.id > p_after)
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
      AND lower(COALESCE(p.layout, '')) NOT IN (
        'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
      )
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
    ORDER BY p.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer,
  p_unique_cards boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q_lower text := lower(NULLIF(btrim(COALESCE(p_query, '')), ''));
  unique_cards boolean := COALESCE(p_unique_cards, false);
  after_tier integer;
  after_released date;
  after_set_code text;
  after_price numeric(12,2);
  after_edhrec integer;
  after_name text;
  after_match_rank integer;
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
      lower(d.name),
      CASE
        WHEN q_lower IS NULL THEN 0
        WHEN lower(d.name) = q_lower THEN 0
        WHEN starts_with(lower(d.name), q_lower) THEN 1
        WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
        ELSE 3
      END
    INTO after_tier, after_released, after_set_code, after_price, after_edhrec, after_name, after_match_rank
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_after;
  END IF;

  IF q_lower IS NULL THEN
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
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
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
  ELSIF unique_cards THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    deduped AS (
      SELECT DISTINCT ON (p.definition_id)
        p.id,
        CASE
          WHEN lower(d.name) = q_lower THEN 0
          WHEN starts_with(lower(d.name), q_lower) THEN 1
          WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
          ELSE 3
        END AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND strpos(lower(d.name), q_lower) > 0
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
      ORDER BY
        p.definition_id,
        CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
        CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
        CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
        s.released_at DESC NULLS LAST,
        p.id ASC
    ),
    candidates AS (
      SELECT *
      FROM deduped
      WHERE p_after IS NULL
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
          OR (sort_edhrec = after_edhrec AND (
            sort_name > after_name
            OR (sort_name = after_name AND id > p_after)
          ))
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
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
        CASE
          WHEN lower(d.name) = q_lower THEN 0
          WHEN starts_with(lower(d.name), q_lower) THEN 1
          WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
          ELSE 3
        END AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND strpos(lower(d.name), q_lower) > 0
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
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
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
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_price,
        c.sort_released,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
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

-- Expose `layout` in `app.card_printing_rich_json` so builders and inspectors
-- know sideways/split/battle/planar layouts immediately without a separate printing fetch.
CREATE OR REPLACE FUNCTION app.card_printing_rich_json(p_printing_id uuid)
 RETURNS jsonb
 LANGUAGE sql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
  WITH latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  )
  SELECT jsonb_build_object(
    'printingId', p.id,
    'definitionId', d.id,
    'oracleRef', d.oracle_ref,
    'name', d.name,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'layout', p.layout,
    'isUniversesBeyond', (COALESCE(p.is_universes_beyond, false) OR COALESCE(d.ub_only_oracle, false)),
    'isGameChanger', COALESCE(d.is_game_changer, false),
    'imageUrl', app.printing_art_url(p.image_ref, p.external_printing_ref),
    'setId', s.id,
    'setName', s.name,
    'setCode', COALESCE(NULLIF(btrim(s.code), ''), s.external_set_ref),
    'rulesTextRef', rev.rules_text_ref,
    'faces', COALESCE((
      SELECT jsonb_agg(
        jsonb_build_object(
          'faceIndex', f.face_index,
          'name', f.name,
          'characteristicsRef',
          CASE
            WHEN f.face_index = 0
              AND d.mana_cost IS NOT NULL
              AND f.characteristics_ref LIKE '{%'
              AND NOT ((f.characteristics_ref::jsonb) ? 'mana_cost')
            THEN (f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', d.mana_cost))::text
            ELSE f.characteristics_ref
          END
        ) ORDER BY f.face_index
      )
      FROM app.card_face f
      WHERE f.definition_revision_id = rev.id
    ), CASE WHEN NULLIF(btrim(d.type_line), '') IS NOT NULL THEN
      jsonb_build_array(jsonb_build_object(
        'faceIndex', 0,
        'name', d.name,
        'characteristicsRef', jsonb_strip_nulls(jsonb_build_object(
          'type_line', d.type_line,
          'mana_cost', d.mana_cost,
          'mana_value', d.mana_value,
          'colors', d.colors,
          'color_identity', d.color_identity
        ))::text
      ))
    ELSE '[]'::jsonb END),
    'legalities', COALESCE((
      SELECT jsonb_object_agg(fmt.key, cl.status)
      FROM app.card_legality cl
      JOIN app.format fmt ON fmt.id = cl.format_id
      JOIN latest_legality ll ON ll.id = cl.legality_revision_id
      WHERE cl.definition_id = d.id
    ), '{}'::jsonb)
  )
  FROM app.printing p
  JOIN app.card_definition d ON d.id = p.definition_id
  JOIN app.card_set s ON s.id = p.set_id
  LEFT JOIN LATERAL (
    SELECT r.id, r.rules_text_ref
    FROM app.card_definition_revision r
    WHERE r.definition_id = d.id
      AND app.catalogue_source_visible(r.catalogue_receipt_id)
    ORDER BY r.id DESC
    LIMIT 1
  ) rev ON TRUE
  WHERE p.id = p_printing_id
    AND app.catalogue_source_visible(p.catalogue_receipt_id)
    AND app.catalogue_source_visible(d.catalogue_receipt_id)
    AND app.catalogue_source_visible(s.catalogue_receipt_id)
$function$;

-- Expose `typeLine` on `app.read_my_catalogue` card summaries so Pack Opening,
-- Trade, and Prize zooms know Battle/Plane/Room type lines when rotating zoomed cards.
CREATE OR REPLACE FUNCTION app.read_my_catalogue(p_definitions uuid[], p_printings uuid[]) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; cards jsonb; printings jsonb;
BEGIN
  IF p_definitions IS NULL OR p_printings IS NULL OR cardinality(p_definitions) > 100 OR cardinality(p_printings) > 100
    OR array_position(p_definitions, NULL) IS NOT NULL OR array_position(p_printings, NULL) IS NOT NULL
    OR '00000000-0000-0000-0000-000000000000'::uuid = ANY(p_definitions)
    OR '00000000-0000-0000-0000-000000000000'::uuid = ANY(p_printings)
    OR cardinality(p_definitions) <> (SELECT count(DISTINCT id) FROM unnest(p_definitions) id)
    OR cardinality(p_printings) <> (SELECT count(DISTINCT id) FROM unnest(p_printings) id) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(to_jsonb(card) ORDER BY card.id), '[]') INTO cards FROM (
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef", d.type_line AS "typeLine"
    FROM app.card_definition d
    WHERE d.id = ANY(p_definitions)
  ) card;
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', p.id,
    'definitionId', p.definition_id,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'collectorNumber', p.collector_number,
    'language', p.language,
    'promoTypes', to_jsonb(p.promo_types),
    'frameEffects', to_jsonb(p.frame_effects),
    'borderColor', p.border_color,
    'layout', p.layout,
    'squareCorners', p.square_corners,
    'fullArt', p.full_art,
    'backImageRef', p.back_image_ref,
    'isUniversesBeyond', p.is_universes_beyond,
    'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
  ) ORDER BY p.id), '[]') INTO printings
  FROM app.printing p
  JOIN app.card_set s ON s.id = p.set_id
  WHERE p.id = ANY(p_printings);
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cards', cards, 'printings', printings));
END $$;
