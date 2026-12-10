-- Fix card search ranking, unique-card deduplication, and canonical default
-- printing selection for Deck Builder and Cube Builder:
-- 1. Rank search matches by name relevance first (exact -> prefix -> word -> substring)
--    so basic lands like "Forest" and "Island" (which have NULL edhrec_rank) appear
--    at the top instead of getting pushed past the page limit.
-- 2. Add `p_unique_cards boolean DEFAULT false` to `app.search_cards_rich` so
--    Deck Builder and Cube Builder receive one canonical default printing per
--    card definition (up to `p_limit` unique cards) instead of 60 printings
--    sorted by highest price (which always selected foils and Guru Island).
-- 3. Align both `app.search_cards_rich` (when `p_unique_cards = true`) and
--    `app.read_card_metadata` on the same canonical default printing rule:
--    canonical unlimited basic land -> non-foil -> non-promo -> mainline set ->
--    most recent release -> deterministic id.

DROP FUNCTION IF EXISTS app.search_cards_rich(text, uuid, text, uuid, uuid, integer);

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

REVOKE ALL ON FUNCTION app.search_cards_rich(text, uuid, text, uuid, uuid, integer, boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.search_cards_rich(text, uuid, text, uuid, uuid, integer, boolean)
  TO authenticated;

-- Keep `app.read_card_metadata` aligned on the exact same canonical default printing order.
CREATE OR REPLACE FUNCTION app.read_card_metadata(p_printing_ids uuid[], p_definition_ids uuid[])
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  p_ids uuid[] := COALESCE(p_printing_ids, ARRAY[]::uuid[]);
  d_ids uuid[] := COALESCE(p_definition_ids, ARRAY[]::uuid[]);
  printings_out jsonb;
  definitions_out jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF cardinality(p_ids) > 100 OR cardinality(d_ids) > 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  SELECT COALESCE(jsonb_agg(entry ORDER BY p.id) FILTER (WHERE entry IS NOT NULL), '[]'::jsonb)
  INTO printings_out
  FROM app.printing p
  CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
  WHERE p.id = ANY(p_ids);

  SELECT COALESCE(jsonb_agg(
    first_printing.entry ORDER BY first_printing.definition_id
  ), '[]'::jsonb)
  INTO definitions_out
  FROM (
    SELECT DISTINCT ON (p.definition_id) p.definition_id, entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE p.definition_id = ANY(d_ids) AND entry IS NOT NULL
    ORDER BY
      p.definition_id,
      CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
      CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
      CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
      CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
      s.released_at DESC NULLS LAST,
      p.id ASC
  ) first_printing;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    )
  );
END $function$;
