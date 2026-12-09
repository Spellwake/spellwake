-- Include `sealed_product` assets in `app.read_my_inventory_page` so owned
-- Booster Boxes, Bundles, Decks, Scene Boxes, and boosters purchased via
-- `app.buy_sealed_product` serialize cleanly in `GET /v1/inventory`.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_my_inventory_page(p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  result jsonb;
  actor uuid;
  session_state jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('limit', 'must_be_between_1_and_100'));
  END IF;
  actor := app.current_account_id();
  IF actor IS NULL THEN
    session_state := app.read_current_session();
    IF session_state->>'status' = 'fail' THEN RETURN session_state; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result
  FROM (
    SELECT
      i.id,
      jsonb_build_object(
        'id', i.id,
        'assetId', d.id,
        'revision', i.revision::text,
        'owned', a.owned::text,
        'held', a.held::text,
        'available', a.available::text,
        'asset', CASE d.kind
          WHEN 'coin' THEN jsonb_build_object('kind', 'coin', 'currencyKey', d.currency_key)
          WHEN 'card' THEN jsonb_build_object('kind', 'card', 'printingId', d.printing_id)
          WHEN 'pack' THEN jsonb_build_object('kind', 'pack', 'recipeId', d.recipe_id)
          WHEN 'sealed_product' THEN jsonb_build_object(
            'kind', 'sealed_product',
            'sealedProductId', d.sealed_product_id,
            'title', coalesce(sp.title, 'Sealed product'),
            'setCode', sp.set_code,
            'productLine', sp.product_line,
            'physicalModelKind', sp.physical_model_kind
          )
        END
      ) AS entry
    FROM app.inventory_asset i
    JOIN app.asset_owner o ON o.id = i.owner_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    JOIN app.asset_availability a ON a.id = i.id
    LEFT JOIN app.sealed_product sp ON sp.id = d.sealed_product_id
    WHERE o.account_id = actor
      AND i.owned_quantity > 0
      AND (p_after IS NULL OR i.id > p_after)
    ORDER BY i.id
    LIMIT p_limit
  ) page;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

COMMIT;
