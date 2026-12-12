-- Fix app.archive_custom_card_command violating app.command_receipt's
-- command_response_envelope CHECK constraint (which requires all values inside
-- response_payload.data to be JSON strings, not booleans).
BEGIN;

CREATE OR REPLACE FUNCTION app.archive_custom_card_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_card_id uuid,
  p_archived boolean
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  player app.account;
  receipt app.command_receipt;
  card app.custom_card;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_card_id IS NULL OR p_card_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_archived IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id,
    p_request,
    'custom_card_archive_v1',
    p_card_id::text,
    jsonb_build_object('archived', p_archived)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO card FROM app.custom_card WHERE id = p_card_id AND account_id = player.id FOR UPDATE;
  IF card.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('card', 'unavailable'));
  END IF;

  BEGIN
    UPDATE app.custom_card
    SET archived_at = CASE WHEN p_archived THEN COALESCE(archived_at, clock_timestamp()) ELSE NULL END,
        updated_at = clock_timestamp()
    WHERE id = p_card_id;
  EXCEPTION
    WHEN check_violation THEN
      IF SQLERRM = 'custom card limit of 250 active cards reached' THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('limit', 'active_card_limit_reached'));
      END IF;
      RAISE;
  END;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', p_card_id, 'archived', CASE WHEN p_archived THEN 'true' ELSE 'false' END)
  );
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $function$;

COMMIT;
