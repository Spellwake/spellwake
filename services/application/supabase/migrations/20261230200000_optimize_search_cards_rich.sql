-- Optimize app.search_cards_rich so substring card searches hit the existing
-- pg_trgm GIN indexes (card_definition_folded_name_trgm_idx and
-- printing_folded_flavor_name_trgm_idx) instead of running an unindexable
-- `strpos(...) > 0` full-table scan across all 100k+ printings on every search.

CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer,
  p_unique_cards boolean DEFAULT false
)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q_lower text := lower(NULLIF(btrim(COALESCE(p_query, '')), ''));
  q_folded text := CASE
    WHEN q_lower IS NULL THEN NULL
    ELSE app.fold_card_search_text(q_lower)
  END;
  like_needle text;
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
        ELSE LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        )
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
    like_needle := '%' || replace(replace(replace(q_folded, '\', '\\'), '%', '\%'), '_', '\_') || '%';
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    matched_defs AS (
      SELECT d.id
      FROM app.card_definition d
      WHERE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\'
        AND d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
      UNION
      SELECT pf.definition_id AS id
      FROM app.printing pf
      JOIN app.card_definition df ON df.id = pf.definition_id
      WHERE pf.flavor_name IS NOT NULL
        AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\'
        AND df.stage2_playable IS DISTINCT FROM false
        AND COALESCE(df.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(df.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(df.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(df.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
    ),
    legal_defs AS (
      SELECT m.id
      FROM matched_defs m
      WHERE p_format IS NULL OR EXISTS (
        SELECT 1 FROM app.card_legality cl
        JOIN latest_legality ll ON ll.id = cl.legality_revision_id
        WHERE cl.definition_id = m.id AND cl.format_id = p_format AND cl.status = 'legal'
      )
    ),
    deduped AS (
      SELECT DISTINCT ON (p.definition_id)
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM legal_defs ld
      JOIN app.card_definition d ON d.id = ld.id
      JOIN app.printing p ON p.definition_id = ld.id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
      ORDER BY
        p.definition_id,
        CASE
          WHEN strpos(lower(d.name), q_lower) = 0
            AND p.flavor_name IS NOT NULL
            AND strpos(lower(p.flavor_name), q_lower) > 0
          THEN 0
          WHEN p.flavor_name IS NULL THEN 0
          ELSE 1
        END,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN lower(d.name) LIKE q_lower || '%' THEN 1
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 2
            ELSE 3
          END,
          CASE
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) = q_lower THEN 0
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) LIKE q_lower || '%' THEN 1
            WHEN p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0 THEN 2
            ELSE 3
          END
        ) ASC,
        CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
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
    like_needle := '%' || replace(replace(replace(q_folded, '\', '\\'), '%', '\%'), '_', '\_') || '%';
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    matched_defs AS (
      SELECT d.id
      FROM app.card_definition d
      WHERE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\'
        AND d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
      UNION
      SELECT pf.definition_id AS id
      FROM app.printing pf
      JOIN app.card_definition df ON df.id = pf.definition_id
      WHERE pf.flavor_name IS NOT NULL
        AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\'
        AND df.stage2_playable IS DISTINCT FROM false
        AND COALESCE(df.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(df.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(df.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(df.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
    ),
    legal_defs AS (
      SELECT m.id
      FROM matched_defs m
      WHERE p_format IS NULL OR EXISTS (
        SELECT 1 FROM app.card_legality cl
        JOIN latest_legality ll ON ll.id = cl.legality_revision_id
        WHERE cl.definition_id = m.id AND cl.format_id = p_format AND cl.status = 'legal'
      )
    ),
    scored AS (
      SELECT
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(d.name) AS sort_name
      FROM legal_defs ld
      JOIN app.card_definition d ON d.id = ld.id
      JOIN app.printing p ON p.definition_id = ld.id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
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
END $function$
;
