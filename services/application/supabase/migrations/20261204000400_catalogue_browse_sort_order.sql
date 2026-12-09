-- Unify catalogue browse & search ordering with Account Artwork picker
-- (`scryfall-art-search.ts` / `scryfall-default-order.ts`):
--   1. Empty-query browse: released mainline sets (expansion, core, masters,
--      draft_innovation, >= 80 cards, released_at <= today, excluding basic
--      lands) first, ordered newest set first (`released_at DESC, code ASC`),
--      then within each set by USD price descending (`reference_price_usd DESC`).
--      Remaining collectible printings follow in tier 1.
--   2. Typed search: ordered by EDHREC popularity (`edhrec_rank ASC`), then
--      USD price descending, then newest release, then name.
-- Critically, select and LIMIT candidate printing IDs BEFORE calling
-- `app.card_printing_rich_json(p.id)` so Postgres only builds JSON for the
-- returned page (<= 100 rows).

ALTER TABLE app.card_set
  ADD COLUMN IF NOT EXISTS card_count integer;

ALTER TABLE app.card_definition
  ADD COLUMN IF NOT EXISTS edhrec_rank integer;

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS reference_price_usd numeric(12,2);

CREATE INDEX IF NOT EXISTS card_set_released_at_idx
  ON app.card_set (released_at DESC NULLS LAST);

CREATE INDEX IF NOT EXISTS printing_set_price_idx
  ON app.printing (set_id, reference_price_usd DESC NULLS LAST, id ASC);

CREATE INDEX IF NOT EXISTS card_definition_edhrec_rank_idx
  ON app.card_definition (edhrec_rank ASC NULLS LAST);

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
    -- Default browse: newest released mainline sets first, price descending within each set.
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
      WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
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
    -- Typed search: EDHREC popularity ascending, then price descending, then newest release.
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
      WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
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
