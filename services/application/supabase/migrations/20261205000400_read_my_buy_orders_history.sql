-- Allow read_market_buy_orders to include the caller's own filled and cancelled
-- buy orders alongside all public open buy orders so My listings history works.
CREATE OR REPLACE FUNCTION app.read_market_buy_orders(p_actor uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  rows jsonb;
BEGIN
  IF p_actor IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.account WHERE id = p_actor AND state IN ('active', 'pending_deletion')
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'id', o.id,
        'assetId', o.asset_definition_id,
        'asset', app.asset_identity_json(d),
        'quantity', o.quantity::text,
        'remainingQuantity', o.remaining_quantity::text,
        'unitPriceCoins', o.unit_price_coins::text,
        'state', o.state,
        'revision', o.revision::text,
        'isMine', (o.buyer_id = p_actor),
        'createdAt', to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      )
      ORDER BY o.unit_price_coins DESC, o.created_at ASC
    ),
    '[]'::jsonb
  )
  INTO rows
  FROM app.market_buy_order o
  JOIN app.asset_definition d ON d.id = o.asset_definition_id
  WHERE o.state = 'open' OR o.buyer_id = p_actor;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', rows)
  );
END $$;

REVOKE ALL ON FUNCTION app.read_market_buy_orders(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_market_buy_orders(uuid) TO service_role;
