-- A pinned printing cannot outlive its face definition, even during deck removal.
BEGIN;

CREATE OR REPLACE FUNCTION app.delete_deck_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_deck uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  target app.deck;
  affected_rooms uuid[];
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_deck IS NULL OR p_deck = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id, p_request, 'deck_delete_v1', p_deck::text, jsonb_build_object('deckId', p_deck)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO target FROM app.deck WHERE id = p_deck AND account_id = player.id FOR UPDATE;
  IF target.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck unavailable'));
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.queue_entry q
    WHERE q.account_id = player.id AND q.state = 'queued'
      AND q.deck_revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck)
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck in active queue'));
  END IF;

  -- Clear ANY pregame lobby/countdown slot referencing this deck (owner, lent guest, or AI seat).
  SELECT array_agg(DISTINCT r.id) INTO affected_rooms
  FROM app.room_slot rs
  JOIN app.room r ON r.id = rs.room_id
  WHERE r.state IN ('lobby', 'countdown')
    AND rs.retired_at IS NULL
    AND rs.deck_revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck);

  IF affected_rooms IS NOT NULL THEN
    UPDATE app.ai_runner_binding b
    SET observed_state = 'running'
    FROM app.room_slot rs
    WHERE b.room_slot_id = rs.id
      AND rs.room_id = ANY(affected_rooms)
      AND rs.deck_revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck)
      AND b.ready_epoch IS NOT NULL;

    UPDATE app.room_slot rs
    SET deck_revision_id = NULL, ready = false
    WHERE rs.room_id = ANY(affected_rooms)
      AND rs.retired_at IS NULL
      AND rs.deck_revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck);

    UPDATE app.room
    SET state = 'lobby', countdown_at = NULL, revision = revision + 1
    WHERE id = ANY(affected_rooms) AND state IN ('lobby', 'countdown');
  END IF;

  BEGIN
    PERFORM set_config('spellwake.deleting_unreferenced_deck', 'on', true);
    DELETE FROM app.deck_custom_entry WHERE revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck);
    DELETE FROM app.deck_entry WHERE revision_id IN (SELECT id FROM app.deck_revision WHERE deck_id = p_deck);
    -- Release the revision and its cover together to satisfy deck_face_printing_requires_definition.
    UPDATE app.deck
    SET current_revision_id = NULL,
        face_definition_id = NULL,
        face_printing_id = NULL,
        face_custom_card_revision_id = NULL
    WHERE id = p_deck;
    DELETE FROM app.deck_revision WHERE deck_id = p_deck;
    DELETE FROM app.deck WHERE id = p_deck;
  EXCEPTION
    WHEN foreign_key_violation THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck referenced by match history'));
  END;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_deck));
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
END $$;

COMMIT;
