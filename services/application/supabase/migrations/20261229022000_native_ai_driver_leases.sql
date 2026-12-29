BEGIN;

-- Every API machine discovers the same games. Coordinate model work per
-- game, independent of the shared host identity and the individual seats'
-- controller grants. Authoritative commands still require those grants.
CREATE TABLE app.native_ai_driver_lease (
  game_id uuid PRIMARY KEY REFERENCES app.game(id) ON DELETE CASCADE,
  worker_id uuid NOT NULL,
  expires_at timestamptz NOT NULL
);
CREATE INDEX native_ai_driver_expiry ON app.native_ai_driver_lease(expires_at);
ALTER TABLE app.native_ai_driver_lease ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.native_ai_driver_lease FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.native_ai_driver_lease FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.claim_native_ai_game_drivers(p_worker uuid, p_games uuid[])
RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
DECLARE
  checked_at timestamptz := clock_timestamp();
  claimed jsonb;
BEGIN
  IF p_worker IS NULL OR p_worker = '00000000-0000-0000-0000-000000000000'
    OR p_games IS NULL OR cardinality(p_games) NOT BETWEEN 1 AND 100
    OR array_ndims(p_games) <> 1 OR array_position(p_games, NULL) IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native AI driver claim';
  END IF;

  -- Renew at most once per ten seconds. Avoid even locking a peer's
  -- unexpired lease on the common polling path. ON CONFLICT arbitrates
  -- simultaneous starts and takeover of an expired worker in game ID order.
  WITH eligible AS MATERIALIZED (
    SELECT g.id, l.worker_id, l.expires_at
    FROM app.game g LEFT JOIN app.native_ai_driver_lease l ON l.game_id = g.id
    WHERE g.id = ANY(p_games) AND g.state IN ('reserved','active')
  ), acquired AS (
    INSERT INTO app.native_ai_driver_lease AS prior(game_id,worker_id,expires_at)
    SELECT id,p_worker,checked_at + interval '30 seconds' FROM eligible
    WHERE expires_at IS NULL OR expires_at <= checked_at
      OR (worker_id = p_worker AND expires_at <= checked_at + interval '20 seconds')
    ORDER BY id
    ON CONFLICT (game_id) DO UPDATE
    SET worker_id = EXCLUDED.worker_id, expires_at = EXCLUDED.expires_at
    WHERE prior.expires_at <= checked_at OR prior.worker_id = p_worker
    RETURNING game_id
  )
  SELECT coalesce(jsonb_agg(id ORDER BY id),'[]'::jsonb) INTO claimed FROM (
    SELECT id FROM eligible WHERE worker_id = p_worker AND expires_at > checked_at + interval '20 seconds'
    UNION ALL SELECT game_id FROM acquired
  ) owned;

  DELETE FROM app.native_ai_driver_lease WHERE game_id IN (
    SELECT game_id FROM app.native_ai_driver_lease
    WHERE expires_at < checked_at - interval '1 hour'
    ORDER BY expires_at LIMIT 32 FOR UPDATE SKIP LOCKED
  );
  RETURN claimed;
END
$$;
REVOKE ALL ON FUNCTION app.claim_native_ai_game_drivers(uuid,uuid[])
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.claim_native_ai_game_drivers(uuid,uuid[]) TO service_role;
COMMIT;
