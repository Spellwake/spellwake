-- Pin face cards by specific printing (`face_printing_id`) on both `app.deck`
-- and `app.cube`, so multi-printing decks and cubes display the exact chosen
-- printing's artwork instead of falling back to the first printing of the card.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Add face_printing_id to app.deck and app.cube
-- ---------------------------------------------------------------------------
ALTER TABLE app.deck
  ADD COLUMN IF NOT EXISTS face_printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT;

ALTER TABLE app.deck
  DROP CONSTRAINT IF EXISTS deck_face_printing_requires_definition;
ALTER TABLE app.deck
  ADD CONSTRAINT deck_face_printing_requires_definition
  CHECK (face_printing_id IS NULL OR (face_definition_id IS NOT NULL AND face_custom_card_revision_id IS NULL));

ALTER TABLE app.cube
  ADD COLUMN IF NOT EXISTS face_printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT;

ALTER TABLE app.cube
  DROP CONSTRAINT IF EXISTS cube_face_printing_requires_definition;
ALTER TABLE app.cube
  ADD CONSTRAINT cube_face_printing_requires_definition
  CHECK (face_printing_id IS NULL OR (face_definition_id IS NOT NULL AND face_custom_card_revision_id IS NULL));

-- ---------------------------------------------------------------------------
-- 2. Update deck_face_card_json to prioritize exact (definition_id, printing_id)
--    and include printingId in the official faceCard payload
-- ---------------------------------------------------------------------------
DROP FUNCTION IF EXISTS app.deck_face_card_json(uuid, uuid, uuid);

CREATE OR REPLACE FUNCTION app.deck_face_card_json(
  p_revision uuid,
  p_face uuid,
  p_custom_face uuid DEFAULT NULL,
  p_face_printing uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  WITH candidates AS (
    SELECT
      'official'::text AS kind,
      e.definition_id,
      e.printing_id,
      NULL::uuid AS custom_rev_id,
      c.name AS sort_name,
      CASE e.section WHEN 'commander' THEN 0 WHEN 'companion' THEN 1 WHEN 'main' THEN 2 ELSE 3 END AS section_rank,
      (p_face IS NOT NULL AND p_face_printing IS NOT NULL AND e.definition_id = p_face AND e.printing_id = p_face_printing) AS is_exact_printing,
      (p_face IS NOT NULL AND e.definition_id = p_face) AS is_selected
    FROM app.deck_entry e
    JOIN app.card_definition c ON c.id = e.definition_id
    WHERE e.revision_id = p_revision AND e.quantity > 0

    UNION ALL

    SELECT
      'custom'::text AS kind,
      NULL::uuid AS definition_id,
      NULL::uuid AS printing_id,
      ce.custom_card_revision_id AS custom_rev_id,
      cr.name AS sort_name,
      CASE ce.section WHEN 'commander' THEN 0 WHEN 'companion' THEN 1 WHEN 'main' THEN 2 ELSE 3 END AS section_rank,
      false AS is_exact_printing,
      (p_custom_face IS NOT NULL AND ce.custom_card_revision_id = p_custom_face) AS is_selected
    FROM app.deck_custom_entry ce
    JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
    WHERE ce.revision_id = p_revision AND ce.quantity > 0
  ),
  chosen AS (
    SELECT * FROM candidates
    ORDER BY is_exact_printing DESC, is_selected DESC, section_rank ASC, sort_name ASC, COALESCE(definition_id, custom_rev_id) ASC, printing_id NULLS LAST
    LIMIT 1
  )
  SELECT CASE
    WHEN chosen.kind = 'official' THEN jsonb_build_object(
      'kind', 'official',
      'definitionId', chosen.definition_id,
      'artUrl', app.card_art_url(chosen.definition_id, chosen.printing_id)
    )
    ELSE jsonb_build_object(
      'kind', 'custom',
      'customCardRevisionId', chosen.custom_rev_id,
      'artPath', '/v1/custom-cards/revisions/' || chosen.custom_rev_id::text || '/art/0'
    )
  END
  FROM chosen
$$;

REVOKE ALL ON FUNCTION app.deck_face_card_json(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.deck_face_card_json(uuid, uuid, uuid, uuid)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 3. Update read_my_deck and read_my_deck_library to pass d.face_printing_id
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_my_deck(p_deck uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT jsonb_build_object(
    'deck', jsonb_build_object(
      'id', d.id,
      'name', d.name,
      'mode', d.mode,
      'currentRevisionId', d.current_revision_id,
      'format', jsonb_build_object('id', f.id, 'key', f.key, 'name', f.name),
      'appearance', jsonb_build_object('backId', d.back_id, 'sleeveId', d.sleeve_id, 'diceId', d.dice_id, 'playmatId', d.playmat_id),
      'faceCard', app.deck_face_card_json(r.id, d.face_definition_id, d.face_custom_card_revision_id, d.face_printing_id),
      'hasCustomCards', CASE WHEN r.id IS NULL THEN false ELSE EXISTS (SELECT 1 FROM app.deck_custom_entry ce WHERE ce.revision_id = r.id) END
    ),
    'revision', CASE WHEN r.id IS NULL THEN NULL ELSE jsonb_build_object(
      'id', r.id,
      'number', r.revision_number::text,
      'entries', (
        SELECT COALESCE(jsonb_agg(jsonb_build_object(
          'definitionId', e.definition_id,
          'printingId', e.printing_id,
          'section', e.section,
          'quantity', e.quantity::text
        ) ORDER BY e.section, e.definition_id, e.printing_id NULLS FIRST), '[]'::jsonb)
        FROM app.deck_entry e WHERE e.revision_id = r.id
      ),
      'customEntries', (
        SELECT COALESCE(jsonb_agg(jsonb_build_object(
          'customCardRevisionId', ce.custom_card_revision_id,
          'section', ce.section,
          'quantity', ce.quantity::text
        ) ORDER BY ce.section, ce.custom_card_revision_id), '[]'::jsonb)
        FROM app.deck_custom_entry ce WHERE ce.revision_id = r.id
      )
    ) END
  )
  INTO result
  FROM app.deck d
  JOIN app.format f ON f.id = d.format_id
  LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id AND r.sealed_at IS NOT NULL
  WHERE d.id = p_deck AND d.account_id = actor AND d.source_kind = 'account';
  IF result IS NULL THEN RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'unavailable')); END IF;
  RETURN jsonb_build_object('status', 'success', 'data', result);
END $$;

CREATE OR REPLACE FUNCTION app.read_my_deck_library(p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT COALESCE(jsonb_agg(page.entry ORDER BY page.id), '[]'::jsonb) INTO result FROM (
    SELECT d.id, jsonb_build_object(
      'id', d.id,
      'name', d.name,
      'mode', d.mode,
      'currentRevisionId', d.current_revision_id,
      'format', jsonb_build_object('id', f.id, 'key', f.key, 'name', f.name),
      'appearance', jsonb_build_object('backId', d.back_id, 'sleeveId', d.sleeve_id, 'diceId', d.dice_id, 'playmatId', d.playmat_id),
      'faceCard', app.deck_face_card_json(r.id, d.face_definition_id, d.face_custom_card_revision_id, d.face_printing_id),
      'hasCustomCards', CASE WHEN r.id IS NULL THEN false ELSE EXISTS (SELECT 1 FROM app.deck_custom_entry ce WHERE ce.revision_id = r.id) END,
      'colorIdentity', app.deck_color_identity_json(r.id)
    ) AS entry
    FROM app.deck d
    JOIN app.format f ON f.id = d.format_id
    LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id AND r.sealed_at IS NOT NULL
    WHERE d.account_id = actor AND d.source_kind = 'account' AND (p_after IS NULL OR d.id > p_after)
    ORDER BY d.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
  ));
END $$;

-- ---------------------------------------------------------------------------
-- 4. Update valid_deck_settings_change and change_deck_settings_command
--    for facePrintingId (preserving optional sleeve_id)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.valid_deck_settings_change(p_settings jsonb) RETURNS boolean
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
BEGIN
  IF jsonb_typeof(p_settings) IS DISTINCT FROM 'object' THEN RETURN false; END IF;
  IF (p_settings ? 'faceCardId') AND (p_settings ? 'faceCustomCardRevisionId') THEN RETURN false; END IF;
  IF (p_settings ? 'facePrintingId') AND NOT (p_settings ? 'faceCardId') THEN RETURN false; END IF;
  IF p_settings ? 'faceCardId' AND (
    jsonb_typeof(p_settings->'faceCardId') IS DISTINCT FROM 'string'
    OR (p_settings->>'faceCardId')::uuid = '00000000-0000-0000-0000-000000000000'::uuid
  ) THEN RETURN false; END IF;
  IF p_settings ? 'facePrintingId' AND p_settings->'facePrintingId' IS DISTINCT FROM 'null'::jsonb AND (
    jsonb_typeof(p_settings->'facePrintingId') IS DISTINCT FROM 'string'
    OR (p_settings->>'facePrintingId')::uuid = '00000000-0000-0000-0000-000000000000'::uuid
  ) THEN RETURN false; END IF;
  IF p_settings ? 'faceCustomCardRevisionId' AND (
    jsonb_typeof(p_settings->'faceCustomCardRevisionId') IS DISTINCT FROM 'string'
    OR (p_settings->>'faceCustomCardRevisionId')::uuid = '00000000-0000-0000-0000-000000000000'::uuid
  ) THEN RETURN false; END IF;
  RETURN app.valid_deck_settings(p_settings - 'faceCardId' - 'facePrintingId' - 'faceCustomCardRevisionId');
EXCEPTION WHEN invalid_text_representation THEN RETURN false;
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

-- ---------------------------------------------------------------------------
-- 5. Update read_my_cubes, save_cube_revision, and duplicate_cube for face_printing_id
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_my_cubes(p_mode text DEFAULT NULL) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', c.id,
    'mode', c.mode,
    'name', c.name,
    'description', c.description,
    'faceDefinitionId', c.face_definition_id,
    'facePrintingId', c.face_printing_id,
    'faceArtUrl', CASE
      WHEN c.face_definition_id IS NOT NULL THEN app.card_art_url(c.face_definition_id, c.face_printing_id)
      ELSE NULL
    END,
    'faceCustomCardRevisionId', c.face_custom_card_revision_id,
    'currentRevisionId', c.current_revision_id,
    'cardCount', coalesce(r.card_count, 0),
    'hasCustomCards', coalesce(r.has_custom_cards, false),
    'playable', coalesce(r.card_count, 0) >= 180,
    'isCommanderCube', c.is_commander_cube,
    'defaultDraftMethod', c.default_draft_method,
    'defaultPackCount', c.default_pack_count,
    'defaultPackSize', c.default_pack_size,
    'collationMode', c.collation_mode,
    'collationSlots', c.collation_slots,
    'appearance', jsonb_build_object(
      'backId', c.back_id,
      'sleeveId', c.sleeve_id,
      'diceId', c.dice_id,
      'playmatId', c.playmat_id
    ),
    'updatedAt', to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
  ) ORDER BY c.updated_at DESC, c.id ASC), '[]'::jsonb)
  INTO items
  FROM app.cube c
  LEFT JOIN app.cube_revision r ON r.id = c.current_revision_id
  WHERE c.account_id = actor
    AND c.archived_at IS NULL
    AND (p_mode IS NULL OR c.mode = p_mode);

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cubes', items));
END $$;

DROP FUNCTION IF EXISTS app.save_cube_revision(uuid, jsonb, jsonb, jsonb, uuid, uuid, text, text, jsonb);

CREATE OR REPLACE FUNCTION app.save_cube_revision(
  p_cube_id uuid,
  p_entries jsonb,
  p_custom_entries jsonb DEFAULT '[]'::jsonb,
  p_rules jsonb DEFAULT NULL,
  p_face_definition_id uuid DEFAULT NULL,
  p_face_printing_id uuid DEFAULT NULL,
  p_face_custom_card_revision_id uuid DEFAULT NULL,
  p_name text DEFAULT NULL,
  p_description text DEFAULT NULL,
  p_appearance jsonb DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  c app.cube;
  next_rev_num integer;
  v_rev_id uuid;
  v_card_count integer := 0;
  v_has_custom boolean := false;
  v_hash text;
  v_draft_method text;
  v_pack_count smallint;
  v_pack_size smallint;
  v_picks smallint;
  v_burns smallint;
  v_collation_mode text;
  v_collation_slots jsonb;
  v_slot_el jsonb;
  v_slot_sum integer := 0;
  v_slot_cnt integer;
  v_is_commander boolean;
  v_min_deck smallint;
  v_life smallint;
  v_basics boolean;
  v_rules_snapshot jsonb;
  v_clean_name text;
  v_clean_desc text;
  entry_el jsonb;
  custom_el jsonb;
  v_qty integer;
  v_tags text[];
  v_tags_json jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array'
     OR p_custom_entries IS NULL OR jsonb_typeof(p_custom_entries) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'entries must be JSON arrays'));
  END IF;

  IF p_rules IS NOT NULL AND jsonb_typeof(p_rules) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'rules must be a JSON object'));
  END IF;

  IF p_face_definition_id IS NOT NULL AND p_face_custom_card_revision_id IS NOT NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('faceCard', 'cannot set both standard and custom showcase cards'));
  END IF;

  IF p_face_printing_id IS NOT NULL AND p_face_definition_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('faceCard', 'face printing requires face definition'));
  END IF;

  IF p_name IS NOT NULL THEN
    v_clean_name := btrim(p_name);
    IF length(v_clean_name) NOT BETWEEN 1 AND 128 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('name', 'cube name must be 1 to 128 characters'));
    END IF;
  END IF;

  IF p_description IS NOT NULL THEN
    v_clean_desc := NULLIF(btrim(p_description), '');
    IF v_clean_desc IS NOT NULL AND length(v_clean_desc) > 2000 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('description', 'description must be at most 2000 characters'));
    END IF;
  END IF;

  IF p_appearance IS NOT NULL THEN
    IF NOT app.valid_appearance_selection(p_appearance) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cosmetics', 'invalid appearance selection'));
    END IF;
    IF NOT app.has_cosmetic(actor, (p_appearance->>'backId')::uuid, 'back')
       OR (p_appearance->>'sleeveId' IS NOT NULL AND NOT app.has_cosmetic(actor, (p_appearance->>'sleeveId')::uuid, 'sleeve'))
       OR NOT app.has_cosmetic(actor, (p_appearance->>'diceId')::uuid, 'dice')
       OR (p_appearance->>'playmatId' IS NOT NULL AND NOT app.has_cosmetic(actor, (p_appearance->>'playmatId')::uuid, 'playmat')) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cosmetics', 'cosmetic selection unavailable'));
    END IF;
  END IF;

  SELECT * INTO c FROM app.cube WHERE id = p_cube_id AND account_id = actor AND archived_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', 'cube unavailable'));
  END IF;

  IF jsonb_array_length(p_custom_entries) > 0 THEN
    IF c.mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('customEntries', 'custom cards are only allowed in open play cubes'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  IF p_face_custom_card_revision_id IS NOT NULL THEN
    IF c.mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('faceCard', 'custom showcase card requires open play cube'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  BEGIN
    v_draft_method := coalesce(p_rules->>'draftMethod', c.default_draft_method);
    v_pack_count := coalesce((p_rules->>'packCount')::smallint, c.default_pack_count);
    v_pack_size := coalesce((p_rules->>'packSize')::smallint, c.default_pack_size);
    v_picks := coalesce((p_rules->>'picksPerPass')::smallint, c.default_picks_per_pass);
    v_burns := coalesce((p_rules->>'burnsPerPass')::smallint, c.default_burns_per_pass);
    v_collation_mode := coalesce(p_rules->>'collationMode', c.collation_mode);
    v_collation_slots := CASE
      WHEN p_rules IS NOT NULL AND p_rules ? 'collationSlots' THEN
        CASE WHEN jsonb_typeof(p_rules->'collationSlots') = 'null' THEN NULL ELSE p_rules->'collationSlots' END
      ELSE c.collation_slots
    END;
    v_is_commander := coalesce((p_rules->>'isCommanderCube')::boolean, c.is_commander_cube);
    v_min_deck := coalesce((p_rules->>'minDeckSize')::smallint, c.min_deck_size);
    v_life := coalesce((p_rules->>'startingLife')::smallint, c.starting_life);
    v_basics := coalesce((p_rules->>'unlimitedBasicLands')::boolean, c.unlimited_basic_lands);
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'invalid cube rule field type'));
  END;

  IF v_draft_method NOT IN ('booster_draft', 'sealed')
     OR v_pack_count NOT BETWEEN 1 AND 12
     OR v_pack_size NOT BETWEEN 5 AND 30
     OR v_picks NOT BETWEEN 1 AND 4
     OR v_burns NOT BETWEEN 0 AND 4
     OR v_picks + v_burns > v_pack_size
     OR v_collation_mode NOT IN ('random', 'tagged_slots')
     OR v_min_deck NOT BETWEEN 30 AND 100
     OR v_life NOT BETWEEN 10 AND 60 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'invalid cube draft or deckbuilding rules'));
  END IF;

  IF v_collation_slots IS NOT NULL AND jsonb_typeof(v_collation_slots) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'collationSlots must be an array or null'));
  END IF;

  IF v_collation_mode = 'tagged_slots' THEN
    IF v_collation_slots IS NULL OR jsonb_array_length(v_collation_slots) = 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'tagged_slots requires non-empty collationSlots'));
    END IF;
    FOR v_slot_el IN SELECT * FROM jsonb_array_elements(v_collation_slots) LOOP
      IF jsonb_typeof(v_slot_el) <> 'object' THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'each slot must be an object'));
      END IF;
      BEGIN
        v_slot_cnt := (v_slot_el->>'count')::integer;
      EXCEPTION
        WHEN invalid_text_representation OR numeric_value_out_of_range THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'invalid slot count'));
      END;
      IF v_slot_cnt IS NULL OR v_slot_cnt NOT BETWEEN 1 AND 30 THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot count must be between 1 and 30'));
      END IF;
      IF v_slot_el ? 'tag' AND jsonb_typeof(v_slot_el->'tag') <> 'null' THEN
        IF jsonb_typeof(v_slot_el->'tag') <> 'string' OR length(btrim(v_slot_el->>'tag')) NOT BETWEEN 1 AND 32 THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot tag must be null or 1 to 32 characters'));
        END IF;
      END IF;
      v_slot_sum := v_slot_sum + v_slot_cnt;
    END LOOP;
  END IF;

  v_rules_snapshot := jsonb_build_object(
    'draftMethod', v_draft_method,
    'packCount', v_pack_count,
    'packSize', v_pack_size,
    'picksPerPass', v_picks,
    'burnsPerPass', v_burns,
    'collationMode', v_collation_mode,
    'collationSlots', v_collation_slots,
    'isCommanderCube', v_is_commander,
    'minDeckSize', v_min_deck,
    'startingLife', v_life,
    'unlimitedBasicLands', v_basics
  );

  SELECT coalesce(max(revision_number), 0) + 1 INTO next_rev_num
  FROM app.cube_revision WHERE cube_id = p_cube_id;

  v_hash := 'sha256:' || encode(
    sha256(convert_to(p_cube_id::text || ':' || next_rev_num::text || ':' || p_entries::text || ':' || p_custom_entries::text, 'UTF8')),
    'hex'
  );

  BEGIN
    INSERT INTO app.cube_revision (
      cube_id, revision_number, card_count, has_custom_cards, list_sha256, rules_snapshot
    ) VALUES (
      p_cube_id, next_rev_num, 0, false, v_hash, v_rules_snapshot
    ) RETURNING id INTO v_rev_id;

    FOR entry_el IN SELECT * FROM jsonb_array_elements(p_entries) LOOP
      IF jsonb_typeof(entry_el) <> 'object' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'each entry must be an object';
      END IF;
      v_qty := coalesce((entry_el->>'quantity')::integer, 1);
      IF v_qty NOT BETWEEN 1 AND 99 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid cube entry quantity';
      END IF;
      v_tags_json := entry_el->'tags';
      IF v_tags_json IS NULL OR jsonb_typeof(v_tags_json) = 'null' THEN
        v_tags := ARRAY[]::text[];
      ELSIF jsonb_typeof(v_tags_json) <> 'array' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'entry tags must be an array';
      ELSE
        SELECT coalesce(array_agg(DISTINCT lower(btrim(t)) ORDER BY lower(btrim(t))), ARRAY[]::text[])
        INTO v_tags
        FROM jsonb_array_elements_text(v_tags_json) AS t
        WHERE length(btrim(t)) BETWEEN 1 AND 32;
      END IF;

      INSERT INTO app.cube_entry (revision_id, definition_id, printing_id, quantity, tags)
      VALUES (
        v_rev_id,
        (entry_el->>'definitionId')::uuid,
        NULLIF(entry_el->>'printingId', '')::uuid,
        v_qty::smallint,
        v_tags
      );
      IF NOT ('__considering' = ANY(v_tags)) THEN
        v_card_count := v_card_count + v_qty;
      END IF;
    END LOOP;

    FOR custom_el IN SELECT * FROM jsonb_array_elements(p_custom_entries) LOOP
      IF jsonb_typeof(custom_el) <> 'object' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'each custom entry must be an object';
      END IF;
      v_qty := coalesce((custom_el->>'quantity')::integer, 1);
      IF v_qty NOT BETWEEN 1 AND 99 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid cube custom entry quantity';
      END IF;
      v_tags_json := custom_el->'tags';
      IF v_tags_json IS NULL OR jsonb_typeof(v_tags_json) = 'null' THEN
        v_tags := ARRAY[]::text[];
      ELSIF jsonb_typeof(v_tags_json) <> 'array' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'custom entry tags must be an array';
      ELSE
        SELECT coalesce(array_agg(DISTINCT lower(btrim(t)) ORDER BY lower(btrim(t))), ARRAY[]::text[])
        INTO v_tags
        FROM jsonb_array_elements_text(v_tags_json) AS t
        WHERE length(btrim(t)) BETWEEN 1 AND 32;
      END IF;

      INSERT INTO app.cube_custom_entry (revision_id, custom_card_revision_id, quantity, tags)
      VALUES (
        v_rev_id,
        (custom_el->>'customCardRevisionId')::uuid,
        v_qty::smallint,
        v_tags
      );
      IF NOT ('__considering' = ANY(v_tags)) THEN
        v_card_count := v_card_count + v_qty;
      END IF;
      v_has_custom := true;
    END LOOP;

    UPDATE app.cube_revision
    SET card_count = v_card_count,
        has_custom_cards = v_has_custom,
        sealed_at = clock_timestamp()
    WHERE id = v_rev_id;

    UPDATE app.cube
    SET name = coalesce(v_clean_name, name),
        description = CASE WHEN p_description IS NOT NULL THEN v_clean_desc ELSE description END,
        face_definition_id = CASE
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN NULL
          WHEN p_face_definition_id IS NOT NULL THEN p_face_definition_id
          ELSE face_definition_id
        END,
        face_printing_id = CASE
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN NULL
          WHEN p_face_definition_id IS NOT NULL THEN p_face_printing_id
          ELSE face_printing_id
        END,
        face_custom_card_revision_id = CASE
          WHEN p_face_definition_id IS NOT NULL THEN NULL
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN p_face_custom_card_revision_id
          ELSE face_custom_card_revision_id
        END,
        back_id = CASE WHEN p_appearance IS NOT NULL THEN (p_appearance->>'backId')::uuid ELSE back_id END,
        sleeve_id = CASE WHEN p_appearance IS NOT NULL THEN (p_appearance->>'sleeveId')::uuid ELSE sleeve_id END,
        dice_id = CASE WHEN p_appearance IS NOT NULL THEN (p_appearance->>'diceId')::uuid ELSE dice_id END,
        playmat_id = CASE WHEN p_appearance IS NOT NULL THEN (p_appearance->>'playmatId')::uuid ELSE playmat_id END,
        current_revision_id = v_rev_id,
        default_draft_method = v_draft_method,
        default_pack_count = v_pack_count,
        default_pack_size = v_pack_size,
        default_picks_per_pass = v_picks,
        default_burns_per_pass = v_burns,
        collation_mode = v_collation_mode,
        collation_slots = v_collation_slots,
        is_commander_cube = v_is_commander,
        min_deck_size = v_min_deck,
        starting_life = v_life,
        unlimited_basic_lands = v_basics,
        updated_at = clock_timestamp()
    WHERE id = p_cube_id;
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range OR invalid_parameter_value OR not_null_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'invalid cube entry payload'));
    WHEN unique_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'duplicate card entry in cube revision'));
    WHEN foreign_key_violation OR check_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', SQLERRM));
  END;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'cubeId', p_cube_id,
      'revisionId', v_rev_id,
      'revisionNumber', next_rev_num,
      'cardCount', v_card_count,
      'hasCustomCards', v_has_custom,
      'playable', v_card_count >= 180 AND (v_collation_mode <> 'tagged_slots' OR v_slot_sum = v_pack_size)
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.duplicate_cube(
  p_cube_id uuid,
  p_name text DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  src app.cube;
  src_rev app.cube_revision;
  clean_name text;
  v_cube_id uuid;
  v_rev_id uuid;
  v_hash text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO src
  FROM app.cube
  WHERE id = p_cube_id AND account_id = actor AND archived_at IS NULL
  FOR SHARE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', 'cube unavailable'));
  END IF;

  clean_name := coalesce(
    NULLIF(btrim(coalesce(p_name, '')), ''),
    left(src.name || ' (copy)', 128)
  );
  IF length(clean_name) NOT BETWEEN 1 AND 128 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('name', 'cube name must be 1 to 128 characters'));
  END IF;

  INSERT INTO app.cube (
    account_id, mode, name, description,
    face_definition_id, face_printing_id, face_custom_card_revision_id,
    default_draft_method, default_pack_count, default_pack_size,
    default_picks_per_pass, default_burns_per_pass,
    collation_mode, collation_slots,
    is_commander_cube, min_deck_size, starting_life, unlimited_basic_lands,
    back_id, sleeve_id, dice_id, playmat_id
  ) VALUES (
    actor, src.mode, clean_name, src.description,
    src.face_definition_id, src.face_printing_id, src.face_custom_card_revision_id,
    src.default_draft_method, src.default_pack_count, src.default_pack_size,
    src.default_picks_per_pass, src.default_burns_per_pass,
    src.collation_mode, src.collation_slots,
    src.is_commander_cube, src.min_deck_size, src.starting_life, src.unlimited_basic_lands,
    src.back_id, src.sleeve_id, src.dice_id, src.playmat_id
  ) RETURNING id INTO v_cube_id;

  IF src.current_revision_id IS NOT NULL THEN
    SELECT * INTO src_rev FROM app.cube_revision WHERE id = src.current_revision_id;
  END IF;

  v_hash := 'sha256:' || encode(
    sha256(convert_to('dup-cube-v1:' || v_cube_id::text || ':' || coalesce(src_rev.list_sha256, ''), 'UTF8')),
    'hex'
  );

  INSERT INTO app.cube_revision (
    cube_id, revision_number, card_count, has_custom_cards, list_sha256, rules_snapshot
  ) VALUES (
    v_cube_id,
    1,
    coalesce(src_rev.card_count, 0),
    coalesce(src_rev.has_custom_cards, false),
    v_hash,
    coalesce(src_rev.rules_snapshot, '{}'::jsonb)
  ) RETURNING id INTO v_rev_id;

  IF src.current_revision_id IS NOT NULL THEN
    INSERT INTO app.cube_entry (revision_id, definition_id, printing_id, quantity, tags)
    SELECT v_rev_id, definition_id, printing_id, quantity, tags
    FROM app.cube_entry
    WHERE revision_id = src.current_revision_id;

    INSERT INTO app.cube_custom_entry (revision_id, custom_card_revision_id, quantity, tags)
    SELECT v_rev_id, custom_card_revision_id, quantity, tags
    FROM app.cube_custom_entry
    WHERE revision_id = src.current_revision_id;
  END IF;

  UPDATE app.cube_revision
  SET sealed_at = clock_timestamp()
  WHERE id = v_rev_id;

  UPDATE app.cube
  SET current_revision_id = v_rev_id
  WHERE id = v_cube_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'cubeId', v_cube_id,
      'revisionId', v_rev_id
    )
  );
END $$;

REVOKE ALL ON FUNCTION
  app.save_cube_revision(uuid, jsonb, jsonb, jsonb, uuid, uuid, uuid, text, text, jsonb)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.save_cube_revision(uuid, jsonb, jsonb, jsonb, uuid, uuid, uuid, text, text, jsonb)
TO authenticated;

COMMIT;
