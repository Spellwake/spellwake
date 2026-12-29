BEGIN;
-- Match the exact target and JSON string terms used by buy_listing_partial.
CREATE FUNCTION app.read_partial_purchase_receipt(
  p_subject uuid, p_session uuid, p_request uuid, p_listing uuid, p_quantity text, p_revision text
) RETURNS jsonb LANGUAGE sql SECURITY DEFINER SET search_path='' AS $$
  SELECT app.read_session_command(p_subject, p_session, jsonb_build_object(
    'scope', 'market_buy_partial', 'requestId', p_request,
    'targetId', p_listing::text,
    'terms', jsonb_build_object('quantity', p_quantity, 'revision', p_revision)
  ))
$$;
REVOKE ALL ON FUNCTION app.read_partial_purchase_receipt(uuid,uuid,uuid,uuid,text,text)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_partial_purchase_receipt(uuid,uuid,uuid,uuid,text,text)
  TO service_role;
COMMIT;
