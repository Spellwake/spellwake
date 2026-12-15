-- Exclude __considering cube entries from card_count and 180-card playable check.

CREATE OR REPLACE FUNCTION app.save_cube_revision(p_cube_id uuid, p_entries jsonb, p_custom_entries jsonb DEFAULT '[]'::jsonb, p_rules jsonb DEFAULT NULL::jsonb, p_face_definition_id uuid DEFAULT NULL::uuid, p_face_custom_card_revision_id uuid DEFAULT NULL::uuid, p_name text DEFAULT NULL::text, p_description text DEFAULT NULL::text)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
    IF v_slot_sum <> v_pack_size THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot counts must sum to packSize'));
    END IF;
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
        face_custom_card_revision_id = CASE
          WHEN p_face_definition_id IS NOT NULL THEN NULL
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN p_face_custom_card_revision_id
          ELSE face_custom_card_revision_id
        END,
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
      'playable', v_card_count >= 180
    )
  );
END $function$

;
