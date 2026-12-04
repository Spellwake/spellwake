-- Return each deck's WUBRG color identity directly from `app.read_my_deck_library`
-- so the Deck Shelf renders immediately from one query instead of firing an
-- N+1+M client-side waterfall (GET /v1/decks/:id for every deck + sequential
-- POST /v1/catalogue/metadata batches).

CREATE OR REPLACE FUNCTION app.deck_color_identity_json(p_revision_id uuid)
RETURNS jsonb
LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT CASE
    WHEN p_revision_id IS NULL THEN '[]'::jsonb
    ELSE COALESCE(
      (
        SELECT jsonb_agg(c ORDER BY array_position(ARRAY['W','U','B','R','G'], c))
        FROM (
          SELECT DISTINCT upper(col) AS c
          FROM app.deck_entry de
          JOIN app.card_definition cd ON cd.id = de.definition_id
          CROSS JOIN LATERAL unnest(
            CASE
              WHEN array_length(cd.color_identity, 1) > 0 THEN cd.color_identity
              ELSE cd.colors
            END
          ) AS col
          WHERE de.revision_id = p_revision_id
            AND de.section <> 'considering'
            AND upper(col) IN ('W','U','B','R','G')
        ) colors
      ),
      '[]'::jsonb
    )
  END;
$$;

CREATE OR REPLACE FUNCTION app.read_my_deck_library(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path TO ''
AS $function$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT COALESCE(jsonb_agg(page.entry ORDER BY page.id), '[]'::jsonb) INTO result FROM (
    SELECT d.id, jsonb_build_object(
      'id', d.id,
      'name', d.name,
      'mode', d.mode,
      'currentRevisionId', d.current_revision_id,
      'format', jsonb_build_object('id', f.id, 'key', f.key, 'name', f.name),
      'appearance', jsonb_build_object('backId', d.back_id, 'sleeveId', d.sleeve_id, 'diceId', d.dice_id, 'playmatId', d.playmat_id),
      'faceCard', app.deck_face_card_json(r.id, d.face_definition_id, d.face_custom_card_revision_id),
      'hasCustomCards', CASE WHEN r.id IS NULL THEN false ELSE EXISTS (SELECT 1 FROM app.deck_custom_entry ce WHERE ce.revision_id = r.id) END,
      'colorIdentity', app.deck_color_identity_json(r.id)
    ) AS entry
    FROM app.deck d
    JOIN app.format f ON f.id = d.format_id
    LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id AND r.sealed_at IS NOT NULL
    WHERE d.account_id = actor AND d.source_kind = 'account' AND (p_after IS NULL OR d.id > p_after)
    ORDER BY d.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
  ));
END $function$;

GRANT EXECUTE ON FUNCTION app.deck_color_identity_json(uuid) TO authenticated, service_role;
