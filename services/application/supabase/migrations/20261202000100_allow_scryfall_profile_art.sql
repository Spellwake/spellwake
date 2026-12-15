BEGIN;

-- Allow players to save any Scryfall Magic: The Gathering artwork UUID as their
-- profile portrait without requiring that printing to be pre-seeded in app.printing.
-- Crop bounds and non-nil UUID invariants remain enforced by complete_art_crop
-- and app.normalize_profile_art.

DROP TRIGGER IF EXISTS catalogue_avatar_source ON app.profile;
ALTER TABLE app.profile DROP CONSTRAINT IF EXISTS profile_printing_id_fkey;

CREATE OR REPLACE FUNCTION app.change_profile_art_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_expected jsonb,
  p_art jsonb
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  player app.account;
  current_profile app.profile;
  receipt app.command_receipt;
  expected jsonb;
  art jsonb;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'profile art command requires read committed retry';
  END IF;
  player := app.lock_session_account(p_subject, p_session);
  expected := app.normalize_profile_art(p_expected);
  art := app.normalize_profile_art(p_art);
  IF p_request IS NULL
    OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
    OR expected IS NULL
    OR art IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;
  receipt := app.begin_account_command(
    player.id,
    p_request,
    'profile_art',
    player.id::text,
    jsonb_build_object('expected', expected, 'cardArtProfile', art)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  SELECT * INTO current_profile FROM app.profile WHERE account_id = player.id FOR NO KEY UPDATE;
  IF current_profile.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;
  IF app.profile_art_snapshot(current_profile) IS DISTINCT FROM expected THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('profile', 'profile art changed; reload before saving'));
  END IF;
  UPDATE app.profile
  SET
    printing_id = (art ->> 'printingId')::uuid,
    crop_x = (art ->> 'cropX')::double precision,
    crop_y = (art ->> 'cropY')::double precision,
    crop_scale = (art ->> 'scale')::double precision
  WHERE id = current_profile.id;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', player.id));
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

REVOKE ALL ON FUNCTION app.change_profile_art_command(uuid, uuid, uuid, jsonb, jsonb) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.change_profile_art_command(uuid, uuid, uuid, jsonb, jsonb) TO service_role;

COMMIT;
