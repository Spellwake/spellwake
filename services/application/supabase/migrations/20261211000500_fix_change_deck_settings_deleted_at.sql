-- Fix app.change_deck_settings_command referencing nonexistent app.deck.deleted_at
-- column (introduced in 20261206000300_face_printing_id.sql), which caused every
-- deck rename/settings/appearance/face-card save to fail with HTTP 503.
BEGIN;

CREATE OR REPLACE FUNCTION app.change_deck_settings_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_deck uuid,
  p_expected jsonb,
  p_settings jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  saved app.deck;
  observed jsonb;
  appearance jsonb;
  next_face_def uuid;
  next_face_printing uuid;
  next_face_custom uuid;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_deck IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_request, p_deck)
     OR NOT app.valid_deck_settings(p_expected)
     OR NOT app.valid_deck_settings_change(p_settings) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id, p_request, 'deck_settings', p_deck::text,
    jsonb_build_object('deckId', p_deck, 'expected', p_expected, 'settings', p_settings)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO saved FROM app.deck
  WHERE id = p_deck AND account_id = player.id AND source_kind = 'account'
  FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck unavailable'));
  END IF;

  observed := jsonb_build_object(
    'name', saved.name,
    'mode', saved.mode,
    'formatId', saved.format_id,
    'appearance', jsonb_build_object(
      'backId', saved.back_id,
      'sleeveId', saved.sleeve_id,
      'diceId', saved.dice_id,
      'playmatId', saved.playmat_id
    )
  );
  IF observed IS DISTINCT FROM p_expected THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('settings', 'deck settings changed; reload before saving'));
  END IF;

  IF NOT EXISTS (SELECT 1 FROM app.format WHERE id = (p_settings->>'formatId')::uuid) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'invalid deck metadata'));
  END IF;

  IF p_settings->>'mode' <> 'open' AND EXISTS (
    SELECT 1 FROM app.deck_revision r
    JOIN app.deck_custom_entry ce ON ce.revision_id = r.id
    WHERE r.deck_id = saved.id
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('mode', 'custom cards require open play'));
  END IF;

  appearance := p_settings->'appearance';
  IF NOT app.has_cosmetic(player.id, (appearance->>'backId')::uuid, 'back')
     OR (appearance->>'sleeveId' IS NOT NULL AND NOT app.has_cosmetic(player.id, (appearance->>'sleeveId')::uuid, 'sleeve'))
     OR NOT app.has_cosmetic(player.id, (appearance->>'diceId')::uuid, 'dice')
     OR (appearance->>'playmatId' IS NOT NULL AND NOT app.has_cosmetic(player.id, (appearance->>'playmatId')::uuid, 'playmat')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('cosmetics', 'cosmetic selection unavailable'));
  END IF;

  next_face_def := saved.face_definition_id;
  next_face_printing := saved.face_printing_id;
  next_face_custom := saved.face_custom_card_revision_id;

  IF p_settings ? 'faceCardId' THEN
    next_face_def := (p_settings->>'faceCardId')::uuid;
    next_face_printing := CASE
      WHEN p_settings ? 'facePrintingId' AND p_settings->>'facePrintingId' IS NOT NULL
      THEN (p_settings->>'facePrintingId')::uuid
      ELSE NULL
    END;
    next_face_custom := NULL;
    IF NOT EXISTS (
      SELECT 1 FROM app.deck_entry e
      WHERE e.revision_id = saved.current_revision_id
        AND e.definition_id = next_face_def
        AND (next_face_printing IS NULL OR e.printing_id = next_face_printing)
        AND e.quantity > 0
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('faceCard', 'card not in deck'));
    END IF;
  ELSIF p_settings ? 'faceCustomCardRevisionId' THEN
    next_face_def := NULL;
    next_face_printing := NULL;
    next_face_custom := (p_settings->>'faceCustomCardRevisionId')::uuid;
    IF NOT EXISTS (
      SELECT 1 FROM app.deck_custom_entry ce
      WHERE ce.revision_id = saved.current_revision_id
        AND ce.custom_card_revision_id = next_face_custom
        AND ce.quantity > 0
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('faceCard', 'card not in deck'));
    END IF;
  END IF;

  UPDATE app.deck
  SET name = btrim(p_settings->>'name'),
      mode = p_settings->>'mode',
      format_id = (p_settings->>'formatId')::uuid,
      back_id = (appearance->>'backId')::uuid,
      sleeve_id = (appearance->>'sleeveId')::uuid,
      dice_id = (appearance->>'diceId')::uuid,
      playmat_id = (appearance->>'playmatId')::uuid,
      face_definition_id = next_face_def,
      face_printing_id = next_face_printing,
      face_custom_card_revision_id = next_face_custom
  WHERE id = p_deck;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_deck));
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

REVOKE ALL ON FUNCTION app.change_deck_settings_command(uuid, uuid, uuid, uuid, jsonb, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.change_deck_settings_command(uuid, uuid, uuid, uuid, jsonb, jsonb)
  TO service_role;

COMMIT;
