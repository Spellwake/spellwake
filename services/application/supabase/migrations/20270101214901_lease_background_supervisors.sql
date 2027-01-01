BEGIN;

-- Discovery leases bound repeated scans. Individual commands still own their
-- transactional fences and AI games retain their separate driver leases.
CREATE TABLE app.supervisor_lease (
  domain text PRIMARY KEY,
  worker_id uuid NOT NULL,
  expires_at timestamptz NOT NULL
);
ALTER TABLE app.supervisor_lease ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.supervisor_lease FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.supervisor_lease FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.claim_supervisor_lease(p_domain text, p_worker uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
DECLARE
  checked_at timestamptz := clock_timestamp();
BEGIN
  IF p_worker IS NULL OR p_worker = '00000000-0000-0000-0000-000000000000'
     OR p_domain IS NULL OR NOT (
       p_domain IN ('lifecycle', 'scheduled', 'matchmaking', 'ai', 'ai_limited', 'ai_fallback')
       OR (left(p_domain, 7) = 'clocks:' AND char_length(btrim(substr(p_domain, 8))) BETWEEN 1 AND 256)
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid supervisor claim';
  END IF;

  -- Only run degraded binding cleanup if no fully capable worker is polling.
  IF p_domain = 'ai_fallback' AND EXISTS (
    SELECT FROM app.supervisor_lease WHERE domain = 'ai' AND expires_at > checked_at
  ) THEN
    RETURN false;
  END IF;

  -- Followers normally need only a read. The conflict predicate arbitrates
  -- concurrent first claims, renewals and takeovers after a process exits.
  IF EXISTS (SELECT FROM app.supervisor_lease
             WHERE domain = p_domain AND worker_id <> p_worker AND expires_at > checked_at) THEN
    RETURN false;
  END IF;
  INSERT INTO app.supervisor_lease AS prior(domain, worker_id, expires_at)
  VALUES (p_domain, p_worker, checked_at + interval '20 seconds')
  ON CONFLICT (domain) DO UPDATE
  SET worker_id = EXCLUDED.worker_id, expires_at = EXCLUDED.expires_at
  WHERE prior.worker_id = p_worker OR prior.expires_at <= checked_at;
  RETURN FOUND;
END
$$;
REVOKE ALL ON FUNCTION app.claim_supervisor_lease(text, uuid) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.claim_supervisor_lease(text, uuid) TO service_role;

COMMIT;
