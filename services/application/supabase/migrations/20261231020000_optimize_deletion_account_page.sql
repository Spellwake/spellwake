-- Prevent PostgREST 8s statement_timeout failures (`deletion_errors=1`) during
-- background deletion reconciliation (`read_deletion_account_page`):
-- 1. Index `app.account(id)` over `state IN ('deletion_pending', 'deleted')` so
--    `read_deletion_account_page` never scans active accounts.
-- 2. Add missing lookup indexes referenced by `app.valid_account_minimization`
--    inside `app.read_account_retirement_proof`.
-- 3. Evaluate `app.read_account_retirement_proof` once (not twice) inside
--    `app.account_deletion_complete`.
-- 4. Set an explicit 15s `statement_timeout` on `app.read_deletion_account_page`
--    so legitimate reconciliation sweeps have headroom under active load.

BEGIN;

CREATE INDEX IF NOT EXISTS account_deletion_work_idx
  ON app.account (id)
  WHERE state IN ('deletion_pending', 'deleted');

CREATE INDEX IF NOT EXISTS room_host_id_idx
  ON app.room (host_id);

CREATE INDEX IF NOT EXISTS room_slot_sponsor_id_idx
  ON app.room_slot (sponsor_id)
  WHERE sponsor_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS ai_runner_binding_room_slot_id_idx
  ON app.ai_runner_binding (room_slot_id);

CREATE INDEX IF NOT EXISTS controller_grant_binding_id_idx
  ON app.controller_grant (binding_id);

CREATE INDEX IF NOT EXISTS notification_recipient_id_idx
  ON app.notification (recipient_id);

CREATE INDEX IF NOT EXISTS purchase_account_id_idx
  ON app.purchase (account_id);

CREATE OR REPLACE FUNCTION app.account_deletion_complete(p_account uuid) RETURNS boolean
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  retirement app.command_receipt;
  cleanup app.command_receipt;
BEGIN
  SELECT * INTO player FROM app.account WHERE id = p_account;
  IF NOT FOUND
     OR player.state <> 'deleted'
     OR player.retirement_operation_id IS NULL
     OR player.auth_subject IS NOT NULL
     OR player.auth_cleanup_subject IS NOT NULL THEN
    RETURN false;
  END IF;

  retirement := app.read_account_retirement_proof(player.id, player.retirement_operation_id);
  IF retirement.id IS NULL THEN
    RETURN false;
  END IF;

  SELECT * INTO cleanup
  FROM app.command_receipt
  WHERE principal_key = retirement.principal_key
    AND scope = 'auth_cleanup_v1'
    AND request_ref = 'primary';
  IF cleanup.id IS NULL
     OR cleanup.state <> 'accepted'
     OR cleanup.target_ref IS DISTINCT FROM player.id::text THEN
    RETURN false;
  END IF;
  PERFORM app.check_auth_receipt_shape(cleanup);

  RETURN NOT EXISTS (
    SELECT 1
    FROM app.command_receipt job
    WHERE job.principal_key = 'account-resources:' || player.id::text
      AND job.scope = 'account_resource_cleanup_v1'
      AND (job.state <> 'accepted' OR NOT app.account_resource_absent(job.id))
  );
EXCEPTION WHEN check_violation OR invalid_text_representation OR invalid_authorization_specification THEN
  RETURN false;
END $$;

CREATE OR REPLACE FUNCTION app.read_deletion_account_page(p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET statement_timeout = '15s' AS $$
DECLARE
  result jsonb;
BEGIN
  IF p_limit IS NULL
     OR p_limit NOT BETWEEN 1 AND 100
     OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion account page bounds';
  END IF;

  SELECT coalesce(jsonb_agg(page.id ORDER BY page.id), '[]'::jsonb) INTO result
  FROM (
    SELECT id
    FROM app.account
    WHERE (p_after IS NULL OR id > p_after)
      AND state IN ('deletion_pending', 'deleted')
      AND (state = 'deletion_pending' OR NOT app.account_deletion_complete(id))
    ORDER BY id
    LIMIT p_limit
  ) page;

  RETURN jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->>-1 ELSE NULL END
  );
END $$;

REVOKE ALL ON FUNCTION app.account_deletion_complete(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.read_deletion_account_page(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_deletion_account_page(uuid, integer) TO service_role;

COMMIT;
