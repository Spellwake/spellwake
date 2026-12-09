-- Map duplicate-email and disposable-email signup guard exceptions inside
-- `app.register_account_command` to structured fail responses instead of
-- unhandled Postgres errors (which surfaced as HTTP 503).
CREATE OR REPLACE FUNCTION app.register_account_command(
  p_subject uuid,
  p_session uuid,
  p_username text,
  p_back uuid,
  p_sleeve uuid,
  p_dice uuid
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $$
DECLARE
  result uuid;
  violated text;
  reason text;
BEGIN
  result := app.register_account(p_subject, p_session, p_username, p_back, p_sleeve, p_dice);
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('accountId', result));
EXCEPTION
  WHEN unique_violation THEN
    GET STACKED DIAGNOSTICS violated = CONSTRAINT_NAME, reason = MESSAGE_TEXT;
    IF violated IN ('account_username_key', 'account_normalized_username') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('username', 'unavailable'));
    END IF;
    IF violated = 'account_normalized_email_hash_idx'
       OR reason = 'an account already exists for this email address' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('email', 'unavailable'));
    END IF;
    RAISE;
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    GET STACKED DIAGNOSTICS reason = MESSAGE_TEXT;
    IF reason = 'account method or lifecycle does not permit registration' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
    END IF;
    IF reason = 'disposable email domains are not permitted' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('email', 'disposable'));
    END IF;
    RAISE;
END $$;
