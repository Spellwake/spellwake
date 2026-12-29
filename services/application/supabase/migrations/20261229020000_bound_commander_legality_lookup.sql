BEGIN;
SET LOCAL lock_timeout = '3s';

-- Keep the existence probe correlated. The former semi-join could aggregate
-- every revision/format pair across millions of cards before checking even
-- the first eligible release, exceeding the API startup statement timeout.
CREATE OR REPLACE FUNCTION app.latest_commander_legality_revision()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT lr.id
  FROM app.legality_revision lr
  JOIN app.format f ON f.key = 'commander'
  CROSS JOIN LATERAL (
    SELECT 1
    FROM app.card_legality cl
    WHERE cl.legality_revision_id = lr.id
      AND cl.format_id = f.id
    LIMIT 1
  ) AS eligible
  WHERE lr.effective_at <= statement_timestamp()
  ORDER BY lr.effective_at DESC, lr.id DESC
  LIMIT 1;
$$;

REVOKE ALL ON FUNCTION app.latest_commander_legality_revision()
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.latest_commander_legality_revision() TO service_role;
COMMIT;
