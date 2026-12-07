-- Bug reports table, RLS policies, and RPCs for player-submitted bug reports.
-- Full diagnostics & screenshot payloads are stored privately in app.bug_reports;
-- sanitized summaries are forwarded to GitHub Issues by the application service.

CREATE TABLE IF NOT EXISTS app.bug_reports (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  category text NOT NULL CHECK (category IN ('visual', 'gameplay', 'cards', 'market', 'other')),
  description text NOT NULL CHECK (char_length(trim(description)) BETWEEN 1 AND 5000),
  route text,
  diagnostics jsonb NOT NULL DEFAULT '{}'::jsonb,
  attachments jsonb NOT NULL DEFAULT '[]'::jsonb,
  github_issue_number integer,
  github_issue_url text,
  status text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'triaged', 'resolved', 'closed')),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS bug_reports_account_created_idx
  ON app.bug_reports (account_id, created_at DESC);

ALTER TABLE app.bug_reports ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.bug_reports FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS bug_reports_select_own ON app.bug_reports;
CREATE POLICY bug_reports_select_own
  ON app.bug_reports
  FOR SELECT
  TO authenticated
  USING (account_id = app.current_account_id());

DROP POLICY IF EXISTS bug_reports_insert_own ON app.bug_reports;
CREATE POLICY bug_reports_insert_own
  ON app.bug_reports
  FOR INSERT
  TO authenticated
  WITH CHECK (account_id = app.current_account_id());

GRANT SELECT, INSERT ON app.bug_reports TO authenticated;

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
SET search_path = app, public
AS $$
DECLARE
  v_account_id uuid := coalesce(app.current_account_id(), p_account_id);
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

REVOKE ALL ON FUNCTION app.create_bug_report(uuid, text, text, text, jsonb, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.create_bug_report(uuid, text, text, text, jsonb, jsonb) TO authenticated, service_role;

CREATE OR REPLACE FUNCTION app.attach_bug_report_github_issue(
  p_bug_report_id uuid,
  p_issue_number integer,
  p_issue_url text
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = app, public
AS $$
BEGIN
  UPDATE app.bug_reports
  SET github_issue_number = p_issue_number,
      github_issue_url = p_issue_url
  WHERE id = p_bug_report_id;
END;
$$;

REVOKE ALL ON FUNCTION app.attach_bug_report_github_issue(uuid, integer, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.attach_bug_report_github_issue(uuid, integer, text) TO service_role;
