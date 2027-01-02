BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Match read_player_public_summary's self exception and public visibility
-- without computing rank, supporter or match aggregates on cache hits.
CREATE FUNCTION app.read_player_summary_access(p_player uuid)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  viewer uuid;
  target_state text;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  viewer := (authority #>> '{data,accountId}')::uuid;
  IF viewer IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  SELECT state INTO target_state FROM app.account
    WHERE id=p_player AND (id=viewer OR state='active');
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('player','unavailable'));
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','shared',target_state='active',
    'version',encode(sha256(convert_to(p_player::text || ':' || target_state,'UTF8')),'hex'),
    'projection',NULL));
END $$;
REVOKE ALL ON FUNCTION app.read_player_summary_access(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_player_summary_access(uuid) TO authenticated;
COMMIT;
