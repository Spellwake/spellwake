BEGIN;
-- Use precisely the target and terms hashed by buy_sealed_product. The session
-- reader checks the owner and rejects a reused request ID with different terms.
CREATE FUNCTION app.read_sealed_purchase_receipt(
  p_subject uuid, p_session uuid, p_request uuid, p_pool_id uuid,
  p_sealed_product_id uuid, p_quantity integer, p_max_total_coins text
) RETURNS jsonb LANGUAGE sql SECURITY DEFINER SET search_path='' AS $$
  SELECT app.read_session_command(p_subject, p_session, jsonb_build_object(
    'scope', 'sealed_product_purchase_v1', 'requestId', p_request,
    'targetId', p_pool_id::text || ':' || p_sealed_product_id::text,
    'terms', jsonb_build_object('quantity', p_quantity, 'maxTotalCoins', p_max_total_coins)
  ))
$$;
REVOKE ALL ON FUNCTION app.read_sealed_purchase_receipt(uuid,uuid,uuid,uuid,uuid,integer,text)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_sealed_purchase_receipt(uuid,uuid,uuid,uuid,uuid,integer,text)
  TO service_role;
COMMIT;
