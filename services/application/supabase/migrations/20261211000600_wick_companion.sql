BEGIN;

-- Existing and newly created decks follow the account until the player chooses
-- a different pet or explicitly turns the companion off on that deck.
ALTER TABLE app.deck ADD COLUMN pet_disabled boolean NOT NULL DEFAULT false,
  ADD CONSTRAINT deck_pet_choice CHECK (pet_id IS NULL OR NOT pet_disabled);

CREATE FUNCTION app.deck_pet(d app.deck) RETURNS uuid
LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT CASE WHEN NOT d.pet_disabled THEN COALESCE(d.pet_id,
    (SELECT default_pet_id FROM app.profile WHERE account_id = d.account_id)) END
$$;
REVOKE ALL ON FUNCTION app.deck_pet(app.deck) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION app.deck_pet(app.deck) TO authenticated, service_role;

-- Preserve the original four-key receipts. A missing pet in a legacy command
-- compares as None and cannot silently overwrite a subsequently equipped pet.
CREATE OR REPLACE FUNCTION app.valid_appearance_selection(p_appearance jsonb)
RETURNS boolean LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE key text; value uuid;
BEGIN
 IF jsonb_typeof(p_appearance) IS DISTINCT FROM 'object' THEN RETURN false; END IF;
 IF (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(p_appearance - 'petId') k)
 IS DISTINCT FROM ARRAY['backId','diceId','playmatId','sleeveId']::text[] THEN RETURN false; END IF;
 FOREACH key IN ARRAY ARRAY['backId','sleeveId','diceId','playmatId','petId'] LOOP
  IF key='petId' AND NOT p_appearance ? key THEN CONTINUE; END IF;
  IF key IN ('playmatId','sleeveId','petId') AND p_appearance->key='null'::jsonb THEN CONTINUE; END IF;
  IF jsonb_typeof(p_appearance->key) IS DISTINCT FROM 'string' THEN RETURN false; END IF;
  value:=(p_appearance->>key)::uuid;
  IF value='00000000-0000-0000-0000-000000000000'::uuid THEN RETURN false; END IF;
 END LOOP;
 RETURN true;
EXCEPTION WHEN invalid_text_representation THEN RETURN false;
END $$;

-- Retain the existing receipt, ownership, face-card, RLS and native roster
-- checks. Fail migration if a writer or reader has drifted from its anchor.
DO $migration$
DECLARE
  patch record;
  original text;
  revised text;
BEGIN
  FOR patch IN SELECT * FROM (VALUES
    ('app.check_saved_cosmetic_slots', $a$DECLARE back uuid;$a$, $b$DECLARE pet uuid; back uuid;$b$),
    ('app.check_saved_cosmetic_slots', $a$playmat:=NEW.default_playmat_id;$a$, $b$playmat:=NEW.default_playmat_id; pet:=NEW.default_pet_id;$b$),
    ('app.check_saved_cosmetic_slots', $a$playmat:=NEW.playmat_id;$a$, $b$playmat:=NEW.playmat_id; pet:=NEW.pet_id;$b$),
    ('app.check_saved_cosmetic_slots', $a$OR (playmat IS NOT NULL$a$,
      $b$OR (pet IS NOT NULL AND NOT EXISTS(SELECT 1 FROM app.cosmetic WHERE id=pet AND kind='pet'))
 OR (playmat IS NOT NULL$b$),

    ('app.read_my_account', $a$'playmatId',p.default_playmat_id$a$, $b$'playmatId',p.default_playmat_id,'petId',p.default_pet_id$b$),
    ('app.read_my_deck', $a$'playmatId', d.playmat_id$a$, $b$'playmatId', d.playmat_id, 'petId', app.deck_pet(d)$b$),
    ('app.read_my_deck_library', $a$'playmatId', d.playmat_id$a$, $b$'playmatId', d.playmat_id, 'petId', app.deck_pet(d)$b$),
    ('app.duplicate_deck_command', $a$playmat_id, pet_id,$a$, $b$playmat_id, pet_id, pet_disabled,$b$),
    ('app.duplicate_deck_command', $a$source.playmat_id, source.pet_id,$a$, $b$source.playmat_id, source.pet_id, source.pet_disabled,$b$),

    ('app.change_profile_defaults_command', $a$'playmatId',defaults.default_playmat_id$a$,
      $b$'playmatId',defaults.default_playmat_id,'petId',defaults.default_pet_id$b$),
    ('app.change_profile_defaults_command', $a$observed IS DISTINCT FROM p_expected$a$,
      $b$observed IS DISTINCT FROM ('{"petId":null}'::jsonb || p_expected)$b$),
    ('app.change_profile_defaults_command', $a$OR (p_appearance->>'playmatId'$a$,
      $b$OR (p_appearance->>'petId' IS NOT NULL AND NOT app.has_cosmetic(player.id,(p_appearance->>'petId')::uuid,'pet'))
 OR (p_appearance->>'playmatId'$b$),
    ('app.change_profile_defaults_command', $a$default_playmat_id=(p_appearance$a$,
      $b$default_pet_id=(p_appearance->>'petId')::uuid,default_playmat_id=(p_appearance$b$),

    ('app.change_deck_settings_command', $a$'playmatId', saved.playmat_id$a$,
      $b$'playmatId', saved.playmat_id, 'petId', app.deck_pet(saved)$b$),
    ('app.change_deck_settings_command', $a$observed IS DISTINCT FROM p_expected$a$,
      $b$observed IS DISTINCT FROM jsonb_set(p_expected,'{appearance}','{"petId":null}'::jsonb || (p_expected->'appearance'))$b$),
    ('app.change_deck_settings_command', $a$OR (appearance->>'playmatId'$a$,
      $b$OR (appearance->>'petId' IS NOT NULL AND NOT app.has_cosmetic(player.id,(appearance->>'petId')::uuid,'pet'))
     OR (appearance->>'playmatId'$b$),
    ('app.change_deck_settings_command', $a$playmat_id = (appearance$a$,
      $b$pet_id = CASE WHEN (appearance->>'petId')::uuid IS NOT DISTINCT FROM app.deck_pet(saved)
                    THEN saved.pet_id ELSE (appearance->>'petId')::uuid END,
      pet_disabled = CASE WHEN (appearance->>'petId')::uuid IS NOT DISTINCT FROM app.deck_pet(saved)
                          THEN saved.pet_disabled ELSE appearance->>'petId' IS NULL END,
      playmat_id = (appearance$b$),

    ('app.repair_revoked_cosmetic', $a$ELSE
  UPDATE app.profile SET default_playmat_id$a$,
      $b$ELSIF slot='pet' THEN
  UPDATE app.profile SET default_pet_id=NULL WHERE account_id=NEW.account_id AND default_pet_id=NEW.cosmetic_id;
  UPDATE app.deck SET pet_id=NULL WHERE account_id=NEW.account_id AND pet_id=NEW.cosmetic_id;
 ELSIF slot='playmat' THEN
  UPDATE app.profile SET default_playmat_id$b$),
    ('app.retire_account', $a$playmat_id = NULL,$a$, $b$playmat_id = NULL, pet_id = NULL, pet_disabled = false,$b$),
    ('app.valid_account_minimization', $a$d.playmat_id IS NOT NULL$a$, $b$d.playmat_id IS NOT NULL OR d.pet_id IS NOT NULL OR d.pet_disabled$b$),

    ('app.read_native_human_presentation', $a$OR p_free->'playmatId'$a$,
      $b$OR p_free->>'petId' IS NOT NULL OR p_free->'playmatId'$b$),
    ('app.read_native_human_presentation', $a$library.dice_id, library.playmat_id);$a$,
      $b$library.dice_id, library.playmat_id);
      IF app.has_cosmetic(appearance_owner_id, app.deck_pet(library), 'pet') THEN
        selection := selection || jsonb_build_object('petId',app.deck_pet(library));
      END IF;$b$)
  ) AS edits(fn, needle, replacement)
  LOOP
    original := pg_get_functiondef(patch.fn::regproc);
    IF array_length(string_to_array(original, patch.needle),1) IS DISTINCT FROM 2 THEN
      RAISE EXCEPTION 'Unexpected definition of % at %', patch.fn, patch.needle;
    END IF;
    revised := replace(original, patch.needle, patch.replacement);
    EXECUTE revised;
  END LOOP;
END $migration$;

COMMIT;
