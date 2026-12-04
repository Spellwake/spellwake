-- Speed up grouped card search (`app.card_definition`) and per-printing lookups
-- (`app.printing`) across the full Scryfall paper catalogue, and allow substring
-- matching in `app.read_my_cards` while preserving strict UUID keyset pagination.

CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA extensions;

CREATE INDEX IF NOT EXISTS card_definition_lower_name_idx
  ON app.card_definition (lower(name));

CREATE INDEX IF NOT EXISTS card_definition_name_trgm_idx
  ON app.card_definition USING gin (lower(name) extensions.gin_trgm_ops);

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
    WHERE (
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
