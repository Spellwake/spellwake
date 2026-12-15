BEGIN;
-- Both functions use qualified application objects and built-in SQL functions.
ALTER FUNCTION app.attach_bug_report_github_issue(uuid,integer,text) SET search_path = '';
ALTER FUNCTION app.consume_milestone_game_activity(uuid) SET search_path = '';
-- The application calls the bounded two-argument milestone consumer.
REVOKE EXECUTE ON FUNCTION app.consume_milestone_game_activity(uuid) FROM service_role;

-- A registered caller can submit for their own account. Only the backend can
-- provide an account on behalf of the bearer it has already verified.
CREATE OR REPLACE FUNCTION app.create_bug_report(
  p_account_id uuid,
  p_category text,
  p_description text,
  p_route text DEFAULT NULL,
  p_diagnostics jsonb DEFAULT '{}'::jsonb,
  p_attachments jsonb DEFAULT '[]'::jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_account_id uuid := CASE WHEN current_setting('role', true) = 'service_role'
    THEN p_account_id ELSE app.current_account_id() END;
  v_category text := lower(trim(coalesce(p_category, '')));
  v_description text := trim(coalesce(p_description, ''));
  v_recent_count integer;
  v_id uuid;
BEGIN
  IF v_account_id IS NULL THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('session', 'unauthorized')
    );
  END IF;

  IF v_category NOT IN ('visual', 'gameplay', 'cards', 'market', 'other') THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('category', 'Choose a valid category.')
    );
  END IF;

  IF char_length(v_description) < 1 OR char_length(v_description) > 5000 THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('description', 'Describe what happened before sending.')
    );
  END IF;

  IF jsonb_typeof(coalesce(p_attachments, '[]'::jsonb)) <> 'array'
     OR jsonb_array_length(coalesce(p_attachments, '[]'::jsonb)) > 8 THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('attachments', 'Attach up to 8 images.')
    );
  END IF;

  -- Bound report spam per account (max 10 per rolling hour).
  SELECT count(*) INTO v_recent_count
  FROM app.bug_reports
  WHERE account_id = v_account_id
    AND created_at > now() - interval '1 hour';

  IF v_recent_count >= 10 THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('rate', 'Too many bug reports recently. Try again later.')
    );
  END IF;

  INSERT INTO app.bug_reports (
    account_id,
    category,
    description,
    route,
    diagnostics,
    attachments
  )
  VALUES (
    v_account_id,
    v_category,
    v_description,
    left(coalesce(p_route, ''), 500),
    coalesce(p_diagnostics, '{}'::jsonb),
    coalesce(p_attachments, '[]'::jsonb)
  )
  RETURNING id INTO v_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('bugReportId', v_id)
  );
END;
$$;

COMMIT;
