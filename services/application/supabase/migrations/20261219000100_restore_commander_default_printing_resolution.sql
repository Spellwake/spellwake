-- Restore Open Play Commander default printing resolution inside `app.save_deck_contents`
-- (accidentally omitted when 20261218000200 recreated the function for custom card entries).
-- Newly imported and re-saved Open Play Commander decks resolve omitted `printingId` values
-- to a visible English default printing so `app.lobby_deck_issue` accepts them cleanly.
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

  -- Resolve unspecified Open Play Commander printings at save/import time and
  -- merge any duplicate (definition, printing, section) pairs.
  INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
  SELECT revision, resolved.card, resolved.art, resolved.zone, sum(resolved.qty)
  FROM (
    SELECT (e->>'definitionId')::uuid AS card,
      e->>'section' AS zone,
      (e->>'quantity')::numeric AS qty,
      coalesce(
        (e->>'printingId')::uuid,
        CASE WHEN saved.mode = 'open'
          AND EXISTS (SELECT FROM app.format WHERE id = saved.format_id AND key = 'commander')
          THEN (
            SELECT pr.id
            FROM app.printing pr
            LEFT JOIN app.card_set s ON s.id = pr.set_id
            WHERE pr.definition_id = (e->>'definitionId')::uuid
              AND app.catalogue_source_visible(pr.catalogue_receipt_id)
            ORDER BY
              CASE WHEN s.id IS NOT NULL AND NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
              (lower(COALESCE(pr.language, 'en')) = 'en') DESC,
              (lower(COALESCE(pr.finish, 'nonfoil')) IN ('nonfoil', 'non-foil')) DESC,
              pr.id
            LIMIT 1
          )
        END
      ) AS art
    FROM jsonb_array_elements(p_entries) e
  ) resolved
  GROUP BY resolved.card, resolved.art, resolved.zone;

  INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
  SELECT revision, (e->>'customCardRevisionId')::uuid, e->>'section', (e->>'quantity')::numeric
  FROM jsonb_array_elements(custom_arr) e;

  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = revision;
  UPDATE app.deck SET current_revision_id = revision WHERE id = p_deck;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', revision));
END $$;

REVOKE ALL ON FUNCTION app.save_deck_contents(uuid, uuid, uuid, jsonb, uuid, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
