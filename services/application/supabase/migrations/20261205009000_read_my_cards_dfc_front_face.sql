-- Allow front-face-only DFC names (e.g. "Delver of Secrets", "Fable of the Mirror-Breaker")
-- in exact card lookups (app.read_my_cards) when no exact full-name row exists.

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
