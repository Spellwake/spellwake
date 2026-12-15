-- A runner may reconfirm after a wake with a fresh request ID while the host
-- is admitting a room. Preserve each authenticated receipt, but never move the
-- room revision or its countdown for the same already-qualified seat.
CREATE OR REPLACE FUNCTION app.commit_ai_ready_confirmation(
  p_grant uuid, p_epoch numeric, p_revision uuid, p_qualification text, p_authentication text, p_configuration uuid, p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt; binding app.ai_runner_binding; slot app.room_slot; lobby app.room;
  original_sponsor uuid; source_binding uuid; source_slot uuid; fingerprint text; changed boolean; repeated boolean; accepted jsonb;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI ready confirmation requires read committed retry'; END IF;
  IF p_configuration IS NULL OR p_grant IS NULL OR p_epoch IS NULL OR p_epoch::text !~ '^(0|[1-9][0-9]{0,77})$' OR p_revision IS NULL
     OR p_qualification IS NULL OR length(btrim(p_qualification)) NOT BETWEEN 1 AND 2048 OR p_authentication IS NULL OR length(btrim(p_authentication)) NOT BETWEEN 1 AND 2048
     OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid THEN RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid authenticated AI ready envelope'; END IF;
  SELECT b.id, b.room_slot_id, s.sponsor_id INTO source_binding, source_slot, original_sponsor
  FROM app.controller_grant g JOIN app.ai_runner_binding b ON b.id = g.binding_id JOIN app.room_slot s ON s.id = b.room_slot_id WHERE g.id = p_grant;
  IF source_binding IS NULL THEN RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'AI controller grant unavailable'; END IF;
  fingerprint := encode(sha256(convert_to(jsonb_build_object('epoch', p_epoch::text, 'revision', p_revision, 'qualification', p_qualification, 'authentication', p_authentication, 'configuration', p_configuration)::text, 'UTF8')), 'hex');
  INSERT INTO app.command_receipt(controller_grant_id, principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES (p_grant, 'controller:' || p_grant::text, 'ai_ready_v1', source_binding::text, p_request::text, fingerprint, 'pending', '') ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt WHERE principal_key = 'controller:' || p_grant::text AND scope = 'ai_ready_v1' AND request_ref = p_request::text FOR UPDATE;
    IF receipt.target_ref <> source_binding::text OR receipt.payload_hash <> fingerprint THEN RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'AI ready source terms conflict'; END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI ready disposition pending'; END IF;
    RETURN receipt.response_payload;
  END IF;
  PERFORM id FROM app.account WHERE id = original_sponsor AND (state = 'active' OR app.ai_sponsor_continuing_match(source_binding, original_sponsor)) FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('sponsor', 'unavailable')); END IF;
  SELECT * INTO slot FROM app.room_slot WHERE retired_at IS NULL AND id = source_slot;
  SELECT * INTO lobby FROM app.room WHERE id = slot.room_id FOR NO KEY UPDATE;
  SELECT * INTO slot FROM app.room_slot WHERE retired_at IS NULL AND id = source_slot FOR NO KEY UPDATE;
  IF slot.id IS NULL THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('slot', 'retired or unavailable')); END IF;
  SELECT * INTO binding FROM app.ai_runner_binding WHERE id = source_binding FOR NO KEY UPDATE;
  IF slot.sponsor_id IS DISTINCT FROM original_sponsor OR binding.room_slot_id <> slot.id THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI sponsor or slot changed before fence'; END IF;
  IF lobby.configuration_id IS DISTINCT FROM p_configuration THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('configuration', 'stale')); END IF;
  IF binding.binding_epoch <> p_epoch OR binding.desired_state <> 'running' OR binding.observed_state NOT IN ('running', 'ready') OR binding.provider_runner_ref IS NULL
     OR (lobby.state NOT IN ('lobby', 'countdown') AND NOT (lobby.state = 'started' AND EXISTS (SELECT 1 FROM app.match m JOIN app.match_seat seat ON seat.match_id = m.id WHERE seat.id = binding.match_seat_id AND m.room_id = lobby.id AND m.state IN ('ready', 'active', 'between_games'))))
     OR NOT EXISTS (SELECT 1 FROM app.controller_grant WHERE id = p_grant AND binding_id = binding.id AND binding_epoch = p_epoch AND match_seat_id IS NOT DISTINCT FROM binding.match_seat_id AND state = 'active' AND (issue_receipt_id IS NULL OR delivery_state = 'delivered') FOR SHARE) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('controller', 'stale or unavailable'));
  END IF;
  PERFORM r.id FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id WHERE r.id = p_revision FOR SHARE OF r, d;
  IF NOT app.room_seat_can_use_deck(lobby.id, original_sponsor, p_revision, 'ai') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'unavailable'));
  END IF;
  IF lobby.state = 'started' AND slot.deck_revision_id IS DISTINCT FROM p_revision THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'accepted selection is immutable'));
  END IF;
  changed := slot.deck_revision_id IS DISTINCT FROM p_revision;
  repeated := NOT changed
    AND binding.ready_qualification_ref IS NOT DISTINCT FROM p_qualification
    AND binding.ready_authentication_ref IS NOT DISTINCT FROM p_authentication
    -- Checks the current grant, configuration, epoch, deck and accepted receipt.
    AND app.ai_slot_ready(slot.id);
  IF NOT repeated THEN
    UPDATE app.ai_runner_binding SET observed_state = 'ready', ready_configuration_id = p_configuration, ready_epoch = p_epoch, ready_deck_revision_id = p_revision, ready_qualification_ref = p_qualification, ready_authentication_ref = p_authentication WHERE id = binding.id;
    UPDATE app.room_slot SET deck_revision_id = p_revision, ready = true WHERE id = slot.id;
    IF lobby.state IN ('lobby', 'countdown') THEN
      IF changed THEN
        UPDATE app.room_slot SET ready = false WHERE retired_at IS NULL AND room_id = lobby.id AND controller_kind = 'human';
        UPDATE app.room SET state = 'lobby', countdown_at = NULL WHERE id = lobby.id;
      END IF;
      UPDATE app.room SET revision = revision + 1 WHERE id = lobby.id;
    END IF;
  END IF;
  accepted := app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', binding.id, 'epoch', p_epoch::text, 'revisionId', p_revision, 'qualificationRef', p_qualification, 'authenticationRef', p_authentication, 'configurationId', p_configuration));
  IF NOT repeated AND lobby.state IN ('lobby', 'countdown') THEN PERFORM app.refresh_room_countdown(lobby.id, false); END IF;
  RETURN accepted;
END $$;
