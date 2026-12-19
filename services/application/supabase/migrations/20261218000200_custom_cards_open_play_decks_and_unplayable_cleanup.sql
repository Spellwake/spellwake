-- Enforce Adept+ Patreon membership and stage2_playable for Open Play deck custom cards,
-- add deck-usage lookup for Custom Card Studio, and atomically remove custom cards from
-- Open Play decks when an edit makes them unplayable (or advance decks to the latest
-- playable revision when still playable).
BEGIN;

CREATE OR REPLACE FUNCTION app.save_deck_contents(
  p_actor uuid,
  p_deck uuid,
  p_expected_revision uuid,
  p_entries jsonb,
  p_request uuid,
  p_custom_entries jsonb DEFAULT '[]'::jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  saved app.deck;
  revision uuid;
  next_number numeric;
  entry jsonb;
  v_definition uuid;
  v_printing uuid;
  v_custom_rev uuid;
  v_custom_playable boolean;
  section_name text;
  count_text text;
  terms jsonb;
  custom_arr jsonb := COALESCE(p_custom_entries, '[]'::jsonb);
BEGIN
  terms := jsonb_build_object('expectedRevision', p_expected_revision, 'entries', p_entries);
  IF jsonb_typeof(custom_arr) = 'array' AND jsonb_array_length(custom_arr) > 0 THEN
    terms := terms || jsonb_build_object('customEntries', custom_arr);
  END IF;

  receipt := app.begin_account_command(p_actor, p_request, 'deck_save', p_deck::text, terms);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO saved
  FROM app.deck
  WHERE id = p_deck AND account_id = p_actor AND source_kind = 'account'
  FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck unavailable'));
  END IF;

  IF saved.current_revision_id IS DISTINCT FROM p_expected_revision THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('revision', 'deck changed; reload before saving'));
  END IF;

  IF p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array' OR jsonb_typeof(custom_arr) <> 'array' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'expected deck entry array'));
  END IF;

  IF jsonb_array_length(p_entries) + jsonb_array_length(custom_arr) > 1000 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'too many deck entries'));
  END IF;

  IF jsonb_array_length(custom_arr) > 0 THEN
    IF saved.mode <> 'open' THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom cards require open play'));
    END IF;
    IF NOT app.account_has_custom_cards_access(p_actor) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  BEGIN
    FOR entry IN SELECT value FROM jsonb_array_elements(p_entries) LOOP
      IF jsonb_typeof(entry) <> 'object'
         OR (entry - ARRAY['definitionId', 'printingId', 'section', 'quantity']) <> '{}'::jsonb
         OR jsonb_typeof(entry->'definitionId') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'section') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'quantity') IS DISTINCT FROM 'string'
         OR (entry ? 'printingId' AND jsonb_typeof(entry->'printingId') NOT IN ('string', 'null')) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid entry shape';
      END IF;
      v_definition := (entry->>'definitionId')::uuid;
      v_printing := (entry->>'printingId')::uuid;
      section_name := entry->>'section';
      count_text := entry->>'quantity';
      IF section_name !~ '^[a-z][a-z0-9_]{0,31}$'
         OR count_text !~ '^[1-9][0-9]{0,77}$'
         OR NOT EXISTS (SELECT 1 FROM app.card_definition WHERE id = v_definition AND app.catalogue_source_visible(catalogue_receipt_id))
         OR (v_printing IS NOT NULL AND NOT EXISTS (SELECT 1 FROM app.printing WHERE id = v_printing AND definition_id = v_definition AND app.catalogue_source_visible(catalogue_receipt_id))) THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deck entry';
      END IF;
    END LOOP;

    IF EXISTS (
      SELECT 1 FROM jsonb_array_elements(p_entries) e
      GROUP BY (e->>'definitionId')::uuid, (e->>'printingId')::uuid, e->>'section'
      HAVING count(*) > 1
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'duplicate deck entry';
    END IF;

    FOR entry IN SELECT value FROM jsonb_array_elements(custom_arr) LOOP
      IF jsonb_typeof(entry) <> 'object'
         OR (entry - ARRAY['customCardRevisionId', 'section', 'quantity']) <> '{}'::jsonb
         OR jsonb_typeof(entry->'customCardRevisionId') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'section') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'quantity') IS DISTINCT FROM 'string' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid custom entry shape';
      END IF;
      v_custom_rev := (entry->>'customCardRevisionId')::uuid;
      section_name := entry->>'section';
      count_text := entry->>'quantity';
      IF section_name !~ '^[a-z][a-z0-9_]{0,31}$'
         OR count_text !~ '^[1-9][0-9]{0,77}$' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid custom deck entry';
      END IF;

      SELECT cr.stage2_playable INTO v_custom_playable
      FROM app.custom_card_revision cr
      JOIN app.custom_card cc ON cc.id = cr.custom_card_id
      WHERE cr.id = v_custom_rev
        AND cc.account_id = p_actor
        AND cc.archived_at IS NULL;

      IF NOT FOUND THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom card unavailable'));
      END IF;
      IF NOT v_custom_playable THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom card is not playable'));
      END IF;
    END LOOP;

    IF EXISTS (
      SELECT 1 FROM jsonb_array_elements(custom_arr) e
      GROUP BY (e->>'customCardRevisionId')::uuid, e->>'section'
      HAVING count(*) > 1
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'duplicate custom deck entry';
    END IF;
  EXCEPTION WHEN invalid_parameter_value OR invalid_text_representation THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'invalid deck entries'));
  END;

  SELECT COALESCE(max(revision_number), 0) + 1 INTO next_number
  FROM app.deck_revision WHERE deck_id = p_deck;

  INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
  VALUES (p_deck, next_number, clock_timestamp())
  RETURNING id INTO revision;

  INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
  SELECT revision, (e->>'definitionId')::uuid, (e->>'printingId')::uuid, e->>'section', (e->>'quantity')::numeric
  FROM jsonb_array_elements(p_entries) e;

  INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
  SELECT revision, (e->>'customCardRevisionId')::uuid, e->>'section', (e->>'quantity')::numeric
  FROM jsonb_array_elements(custom_arr) e;

  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = revision;
  UPDATE app.deck SET current_revision_id = revision WHERE id = p_deck;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', revision));
END $$;

REVOKE ALL ON FUNCTION app.save_deck_contents(uuid, uuid, uuid, jsonb, uuid, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Read the signed-in owner's Open Play decks that currently include any revision of a custom card.
CREATE OR REPLACE FUNCTION app.read_custom_card_decks(
  p_card_id uuid
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
BEGIN
  IF p_card_id IS NULL OR p_card_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('card', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.custom_card
    WHERE id = p_card_id AND account_id = actor
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('card', 'unavailable'));
  END IF;

  SELECT COALESCE(
    jsonb_agg(
      jsonb_build_object(
        'deckId', d.id,
        'name', d.name,
        'formatName', f.name
      )
      ORDER BY lower(d.name), d.id
    ),
    '[]'::jsonb
  ) INTO items
  FROM app.deck d
  JOIN app.format f ON f.id = d.format_id
  WHERE d.account_id = actor
    AND d.source_kind = 'account'
    AND d.mode = 'open'
    AND d.current_revision_id IS NOT NULL
    AND EXISTS (
      SELECT 1
      FROM app.deck_custom_entry ce
      JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
      WHERE ce.revision_id = d.current_revision_id
        AND cr.custom_card_id = p_card_id
        AND ce.quantity > 0
    );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'cardId', p_card_id,
      'items', items
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_custom_card_decks(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_custom_card_decks(uuid) TO authenticated;

-- Update save_custom_card_revision_command to:
-- 1. Refuse saving an unplayable revision while Open Play decks still include this card
--    unless confirmRemoveFromDecks = true.
-- 2. When confirmed, atomically strip the card from every affected Open Play deck by
--    creating a new sealed deck_revision (preserving immutable deck history) and updating
--    face_custom_card_revision_id if needed.
-- 3. When still playable, advance affected Open Play decks' current revision to point
--    to the newly saved playable custom_card_revision_id.
CREATE OR REPLACE FUNCTION app.save_custom_card_revision_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_card_id uuid,
  p_expected_revision uuid,
  p_payload jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  card app.custom_card;
  next_number numeric;
  rev_id uuid;
  art_item jsonb;
  art_bytes_decoded bytea;
  v_name text;
  v_layout text;
  v_rarity text;
  v_rules_sha text;
  v_compiler_rev text;
  v_faces jsonb;
  v_accents jsonb;
  v_flavors jsonb;
  v_note text;
  v_stage1 boolean;
  v_stage2 boolean;
  v_confirm_remove boolean;
  v_has_affected_decks boolean;
  affected_deck record;
  next_deck_rev_number numeric;
  new_deck_rev_id uuid;
  next_official_face uuid;
  next_custom_face uuid;
  face_was_this_card boolean;
  removed_decks jsonb := '[]'::jsonb;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_card_id IS NULL OR p_card_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR jsonb_typeof(p_payload) IS DISTINCT FROM 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  v_name := btrim(COALESCE(p_payload->>'name', ''));
  v_layout := COALESCE(p_payload->>'layout', '');
  v_rarity := COALESCE(p_payload->>'rarity', '');
  v_rules_sha := COALESCE(p_payload->>'rulesSha256', '');
  v_compiler_rev := COALESCE(p_payload->>'compilerRevision', '');
  v_faces := p_payload->'facesRules';
  v_accents := COALESCE(p_payload->'visualFrameAccents', '[]'::jsonb);
  v_flavors := COALESCE(p_payload->'flavorTexts', '[]'::jsonb);
  v_note := NULLIF(p_payload->>'collectorNote', '');
  v_stage1 := COALESCE((p_payload->>'stage1Parsed')::boolean, false);
  v_stage2 := COALESCE((p_payload->>'stage2Playable')::boolean, false);
  v_confirm_remove := COALESCE((p_payload->>'confirmRemoveFromDecks')::boolean, false);

  receipt := app.begin_account_command(
    player.id,
    p_request,
    'custom_card_revision_save_v1',
    p_card_id::text,
    jsonb_build_object(
      'expectedRevisionId', p_expected_revision,
      'name', v_name,
      'layout', v_layout,
      'rarity', v_rarity,
      'rulesSha256', v_rules_sha,
      'compilerRevision', v_compiler_rev
    ) || CASE WHEN v_confirm_remove THEN jsonb_build_object('confirmRemoveFromDecks', true) ELSE '{}'::jsonb END
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO card
  FROM app.custom_card
  WHERE id = p_card_id AND account_id = player.id
  FOR UPDATE;
  IF card.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('card', 'unavailable'));
  END IF;
  IF p_expected_revision IS NOT NULL AND card.current_revision_id IS DISTINCT FROM p_expected_revision THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('revision', 'conflict'));
  END IF;

  SELECT EXISTS (
    SELECT 1
    FROM app.deck d
    WHERE d.account_id = player.id
      AND d.source_kind = 'account'
      AND d.mode = 'open'
      AND d.current_revision_id IS NOT NULL
      AND EXISTS (
        SELECT 1
        FROM app.deck_custom_entry ce
        JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
        WHERE ce.revision_id = d.current_revision_id
          AND cr.custom_card_id = p_card_id
          AND ce.quantity > 0
      )
  ) INTO v_has_affected_decks;

  IF NOT v_stage2 AND v_has_affected_decks AND NOT v_confirm_remove THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('decks', 'unplayable_in_decks'));
  END IF;

  SELECT COALESCE(max(revision_number), 0) + 1 INTO next_number
  FROM app.custom_card_revision
  WHERE custom_card_id = p_card_id;

  BEGIN
    INSERT INTO app.custom_card_revision(
      custom_card_id, revision_number, rules_sha256, name, layout, rarity,
      faces_rules_json, visual_frame_accents_json, primary_printing, flavor_texts_json, collector_note,
      stage1_parsed, stage2_playable, compiler_revision
    ) VALUES (
      p_card_id, next_number, v_rules_sha, v_name, v_layout, v_rarity,
      v_faces, v_accents, NULLIF(p_payload->'primaryPrinting', 'null'::jsonb), v_flavors, v_note,
      v_stage1, v_stage2, v_compiler_rev
    ) RETURNING id INTO rev_id;

    IF jsonb_typeof(p_payload->'art') = 'array' THEN
      FOR art_item IN SELECT value FROM jsonb_array_elements(p_payload->'art') LOOP
        IF art_item ? 'artBase64' AND jsonb_typeof(art_item->'artBase64') = 'string' THEN
          art_bytes_decoded := decode(art_item->>'artBase64', 'base64');
          INSERT INTO app.custom_card_revision_art(
            revision_id, face_index, mime_type, art_bytes, art_sha256,
            crop_x, crop_y, zoom, artist
          ) VALUES (
            rev_id,
            (art_item->>'faceIndex')::smallint,
            art_item->>'mimeType',
            art_bytes_decoded,
            art_item->>'artSha256',
            COALESCE((art_item->>'cropX')::double precision, 0),
            COALESCE((art_item->>'cropY')::double precision, 0),
            COALESCE((art_item->>'zoom')::double precision, 1),
            NULLIF(art_item->>'artist', '')
          );
        ELSIF art_item ? 'copyFromRevisionId' AND card.current_revision_id IS NOT NULL THEN
          INSERT INTO app.custom_card_revision_art(
            revision_id, face_index, mime_type, art_bytes, art_sha256,
            crop_x, crop_y, zoom, artist
          )
          SELECT
            rev_id,
            (art_item->>'faceIndex')::smallint,
            prior.mime_type,
            prior.art_bytes,
            prior.art_sha256,
            COALESCE((art_item->>'cropX')::double precision, prior.crop_x),
            COALESCE((art_item->>'cropY')::double precision, prior.crop_y),
            COALESCE((art_item->>'zoom')::double precision, prior.zoom),
            CASE WHEN art_item ? 'artist' THEN NULLIF(art_item->>'artist', '') ELSE prior.artist END
          FROM app.custom_card_revision_art prior
          JOIN app.custom_card_revision prior_rev ON prior_rev.id = prior.revision_id
          WHERE prior.revision_id = (art_item->>'copyFromRevisionId')::uuid
            AND prior_rev.custom_card_id = p_card_id
            AND prior.face_index = (art_item->>'faceIndex')::smallint
            AND prior.art_bytes IS NOT NULL;
        END IF;
      END LOOP;
    END IF;

    UPDATE app.custom_card
    SET current_revision_id = rev_id, updated_at = clock_timestamp()
    WHERE id = p_card_id;

    IF v_has_affected_decks THEN
      FOR affected_deck IN
        SELECT d.id, d.name, d.current_revision_id, d.face_definition_id, d.face_custom_card_revision_id
        FROM app.deck d
        WHERE d.account_id = player.id
          AND d.source_kind = 'account'
          AND d.mode = 'open'
          AND d.current_revision_id IS NOT NULL
          AND EXISTS (
            SELECT 1
            FROM app.deck_custom_entry ce
            JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
            WHERE ce.revision_id = d.current_revision_id
              AND cr.custom_card_id = p_card_id
              AND ce.quantity > 0
          )
        ORDER BY d.id
        FOR UPDATE
      LOOP
        SELECT COALESCE(max(revision_number), 0) + 1 INTO next_deck_rev_number
        FROM app.deck_revision
        WHERE deck_id = affected_deck.id;

        INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
        VALUES (affected_deck.id, next_deck_rev_number, clock_timestamp())
        RETURNING id INTO new_deck_rev_id;

        INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
        SELECT new_deck_rev_id, e.definition_id, e.printing_id, e.section, e.quantity
        FROM app.deck_entry e
        WHERE e.revision_id = affected_deck.current_revision_id;

        IF NOT v_stage2 THEN
          -- Strip every entry for this unplayable custom card.
          INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
          SELECT new_deck_rev_id, ce.custom_card_revision_id, ce.section, ce.quantity
          FROM app.deck_custom_entry ce
          JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
          WHERE ce.revision_id = affected_deck.current_revision_id
            AND cr.custom_card_id <> p_card_id;
        ELSE
          -- Keep all other custom cards and advance this custom card to the new playable revision.
          INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
          SELECT
            new_deck_rev_id,
            CASE WHEN cr.custom_card_id = p_card_id THEN rev_id ELSE ce.custom_card_revision_id END,
            ce.section,
            sum(ce.quantity)
          FROM app.deck_custom_entry ce
          JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
          WHERE ce.revision_id = affected_deck.current_revision_id
          GROUP BY
            CASE WHEN cr.custom_card_id = p_card_id THEN rev_id ELSE ce.custom_card_revision_id END,
            ce.section;
        END IF;

        UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = new_deck_rev_id;

        face_was_this_card := affected_deck.face_custom_card_revision_id IS NOT NULL AND EXISTS (
          SELECT 1 FROM app.custom_card_revision cr
          WHERE cr.id = affected_deck.face_custom_card_revision_id
            AND cr.custom_card_id = p_card_id
        );

        next_official_face := affected_deck.face_definition_id;
        next_custom_face := affected_deck.face_custom_card_revision_id;

        IF face_was_this_card THEN
          IF v_stage2 THEN
            next_official_face := NULL;
            next_custom_face := rev_id;
          ELSE
            next_official_face := NULL;
            next_custom_face := NULL;
            SELECT e.definition_id INTO next_official_face
            FROM app.deck_entry e
            WHERE e.revision_id = new_deck_rev_id AND e.quantity > 0
            ORDER BY e.id
            LIMIT 1;
            IF next_official_face IS NULL THEN
              SELECT ce.custom_card_revision_id INTO next_custom_face
              FROM app.deck_custom_entry ce
              WHERE ce.revision_id = new_deck_rev_id AND ce.quantity > 0
              ORDER BY ce.id
              LIMIT 1;
            END IF;
          END IF;
        END IF;

        UPDATE app.deck
        SET current_revision_id = new_deck_rev_id,
            face_definition_id = next_official_face,
            face_custom_card_revision_id = next_custom_face
        WHERE id = affected_deck.id;

        IF NOT v_stage2 THEN
          removed_decks := removed_decks || jsonb_build_array(
            jsonb_build_object('deckId', affected_deck.id, 'name', affected_deck.name)
          );
        END IF;
      END LOOP;
    END IF;
  EXCEPTION
    WHEN check_violation THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('card', 'invalid custom card payload'));
  END;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', p_card_id,
      'revisionId', rev_id,
      'revisionNumber', next_number::text,
      'removedFromDecks', removed_decks
    )
  );
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

REVOKE ALL ON FUNCTION app.save_custom_card_revision_command(uuid, uuid, uuid, uuid, uuid, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.save_custom_card_revision_command(uuid, uuid, uuid, uuid, uuid, jsonb) TO service_role;

COMMIT;
