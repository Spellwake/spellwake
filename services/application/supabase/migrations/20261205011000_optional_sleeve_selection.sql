BEGIN;

-- Sleeves are optional just like playmats: players may choose None for either slot.
ALTER TABLE app.profile ALTER COLUMN default_sleeve_id DROP NOT NULL;
ALTER TABLE app.deck ALTER COLUMN sleeve_id DROP NOT NULL;

CREATE OR REPLACE FUNCTION app.check_saved_cosmetic_slots() RETURNS trigger
LANGUAGE plpgsql SET search_path='' AS $$
DECLARE back uuid; sleeve uuid; dice uuid; playmat uuid;
BEGIN
 IF TG_TABLE_NAME='profile' THEN
  back:=NEW.default_back_id; sleeve:=NEW.default_sleeve_id; dice:=NEW.default_dice_id; playmat:=NEW.default_playmat_id;
 ELSE
  back:=NEW.back_id; sleeve:=NEW.sleeve_id; dice:=NEW.dice_id; playmat:=NEW.playmat_id;
 END IF;
 IF NOT EXISTS(SELECT 1 FROM app.cosmetic WHERE id=back AND kind='back')
 OR (sleeve IS NOT NULL AND NOT EXISTS(SELECT 1 FROM app.cosmetic WHERE id=sleeve AND kind='sleeve'))
 OR NOT EXISTS(SELECT 1 FROM app.cosmetic WHERE id=dice AND kind='dice')
 OR (playmat IS NOT NULL AND NOT EXISTS(SELECT 1 FROM app.cosmetic WHERE id=playmat AND kind='playmat')) THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='cosmetic selection belongs to another slot';
 END IF;
 RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION app.valid_appearance_selection(p_appearance jsonb) RETURNS boolean
LANGUAGE plpgsql IMMUTABLE SET search_path='' AS $$
DECLARE key text; value uuid;
BEGIN
 IF jsonb_typeof(p_appearance) IS DISTINCT FROM 'object' OR
 (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(p_appearance) k)
 IS DISTINCT FROM ARRAY['backId','diceId','playmatId','sleeveId']::text[] THEN RETURN false; END IF;
 FOREACH key IN ARRAY ARRAY['backId','sleeveId','diceId','playmatId'] LOOP
  IF key IN ('playmatId','sleeveId') AND p_appearance->key='null'::jsonb THEN CONTINUE; END IF;
  IF jsonb_typeof(p_appearance->key) IS DISTINCT FROM 'string' THEN RETURN false; END IF;
  value:=(p_appearance->>key)::uuid;
  IF value='00000000-0000-0000-0000-000000000000'::uuid THEN RETURN false; END IF;
 END LOOP;
 RETURN true;
EXCEPTION WHEN invalid_text_representation THEN RETURN false;
END $$;

CREATE OR REPLACE FUNCTION app.resolve_cosmetic(p_actor uuid,p_selected uuid,p_kind text) RETURNS uuid
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE replacement uuid;
BEGIN
 IF p_kind NOT IN ('back','sleeve','dice','playmat') OR p_kind IS NULL THEN
  RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid appearance slot';
 END IF;
 IF p_selected IS NULL AND p_kind IN ('playmat','sleeve') THEN RETURN NULL; END IF;
 IF app.has_cosmetic(p_actor,p_selected,p_kind) THEN RETURN p_selected; END IF;
 replacement:=app.free_cosmetic(p_actor,p_kind);
 IF replacement IS NULL AND p_kind NOT IN ('playmat','sleeve') THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='free cosmetic is not configured for account';
 END IF;
 RETURN replacement;
END $$;

CREATE OR REPLACE FUNCTION app.change_profile_defaults_command(p_subject uuid,p_session uuid,p_request uuid,p_expected jsonb,p_appearance jsonb)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE player app.account; receipt app.command_receipt; defaults app.profile; observed jsonb;
BEGIN
 player:=app.lock_session_account(p_subject,p_session);
 IF p_request IS NULL OR p_request='00000000-0000-0000-0000-000000000000'::uuid
 OR NOT app.valid_appearance_selection(p_expected) OR NOT app.valid_appearance_selection(p_appearance) THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','invalid')); END IF;
 receipt:=app.begin_account_command(player.id,p_request,'profile_defaults',player.id::text,
  jsonb_build_object('expected',p_expected,'appearance',p_appearance));
 IF receipt.state<>'pending' THEN RETURN receipt.response_payload; END IF;
 IF player.state<>'active' THEN
  RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('account','account unavailable')); END IF;
 SELECT * INTO STRICT defaults FROM app.profile WHERE account_id=player.id FOR NO KEY UPDATE;
 observed:=jsonb_build_object('backId',defaults.default_back_id,'sleeveId',defaults.default_sleeve_id,
  'diceId',defaults.default_dice_id,'playmatId',defaults.default_playmat_id);
 IF observed IS DISTINCT FROM p_expected THEN
  RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('defaults','account defaults changed; reload before saving')); END IF;
 IF NOT app.has_cosmetic(player.id,(p_appearance->>'backId')::uuid,'back')
 OR (p_appearance->>'sleeveId' IS NOT NULL AND NOT app.has_cosmetic(player.id,(p_appearance->>'sleeveId')::uuid,'sleeve'))
 OR NOT app.has_cosmetic(player.id,(p_appearance->>'diceId')::uuid,'dice')
 OR (p_appearance->>'playmatId' IS NOT NULL AND NOT app.has_cosmetic(player.id,(p_appearance->>'playmatId')::uuid,'playmat')) THEN
  RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('cosmetics','cosmetic selection unavailable')); END IF;
 UPDATE app.profile SET default_back_id=(p_appearance->>'backId')::uuid,default_sleeve_id=(p_appearance->>'sleeveId')::uuid,
  default_dice_id=(p_appearance->>'diceId')::uuid,default_playmat_id=(p_appearance->>'playmatId')::uuid WHERE id=defaults.id;
 RETURN app.finish_account_command(receipt.id,true,jsonb_build_object('resourceId',defaults.id));
EXCEPTION WHEN invalid_authorization_specification THEN
 RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
WHEN check_violation THEN
 IF SQLERRM='request identity was used for different command terms' THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','conflict')); END IF;
 RAISE;
END $$;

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
  next_face_custom uuid;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_deck IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_request, p_deck)
     OR NOT app.valid_deck_settings(p_expected)
     OR NOT app.valid_deck_settings(p_settings) THEN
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
  WHERE id = p_deck AND account_id = player.id AND source_kind = 'account' AND deleted_at IS NULL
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
  next_face_custom := saved.face_custom_card_revision_id;

  IF p_settings ? 'faceCardId' THEN
    next_face_def := (p_settings->>'faceCardId')::uuid;
    next_face_custom := NULL;
    IF NOT EXISTS (
      SELECT 1 FROM app.deck_entry e
      WHERE e.revision_id = saved.current_revision_id
        AND e.definition_id = next_face_def
        AND e.quantity > 0
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('faceCard', 'card not in deck'));
    END IF;
  ELSIF p_settings ? 'faceCustomCardRevisionId' THEN
    next_face_def := NULL;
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

COMMIT;
