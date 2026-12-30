-- Reduce Supabase Small CPU, buffer-cache, and storage pressure:
-- 1. Index accepted native_opening_v1 receipts by target_ref so
--    read_pending_native_handoffs avoids scanning app.command_receipt.
-- 2. Drop three redundant single-column indexes on app.card_legality that are
--    already covered by composite indexes or unused.
-- 3. Materialize pending AI stop bindings once in read_native_ai_binding_work
--    instead of invoking non-inlinable SECURITY DEFINER functions per binding.
-- 4. Allow cleanup_pre_game_lobbies to retire orphaned pre-match event
--    preparation rooms (closed with launch_event_id cleared and no match,
--    queue, invitation, AI binding, or accepted start) and delete unused
--    human-only preparation rooms in discard_single_match_preparation.

CREATE INDEX IF NOT EXISTS native_opening_receipt_by_game
  ON app.command_receipt (target_ref)
  WHERE scope = 'native_opening_v1' AND state = 'accepted';

DROP INDEX IF EXISTS
  app.card_legality_definition_id_idx,
  app.card_legality_format_id_idx,
  app.card_legality_legality_revision_id_idx;

CREATE OR REPLACE FUNCTION app.read_native_ai_binding_work(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE rows jsonb;
BEGIN
 IF p_after = '00000000-0000-0000-0000-000000000000'::uuid
    OR p_limit IS NULL
    OR p_limit NOT BETWEEN 1 AND 100 THEN
  RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native binding page';
 END IF;

 WITH pending_stops AS MATERIALIZED (
  SELECT DISTINCT stop.target_ref
  FROM app.command_receipt stop
  WHERE stop.principal_key = 'ai-runtime'
    AND stop.state = 'accepted'
    AND stop.scope = 'ai_stop_request_v1'
    AND stop.normalized_source->>'bindingId' = stop.target_ref
    AND NOT EXISTS (
      SELECT 1
      FROM app.command_receipt ack
      WHERE ack.principal_key = 'ai-runtime'
        AND ack.state = 'accepted'
        AND ack.scope = 'ai_stop_ack_v1'
        AND ack.target_ref = stop.target_ref
        AND ack.normalized_source->>'bindingId' = stop.target_ref
        AND ack.normalized_source->>'stopId' = stop.id::text
        AND ack.normalized_source->>'epoch' = stop.normalized_source->>'epoch'
    )
 )
 SELECT coalesce(jsonb_agg(body ORDER BY id), '[]') INTO rows
 FROM (
  SELECT b.id, jsonb_build_object(
   'id', b.id,
   'epoch', b.binding_epoch::text,
   'desiredState', b.desired_state,
   'observedState', b.observed_state,
   'aiTier', s.ai_tier,
   'roomId', s.room_id,
   'slotId', s.id,
   'matchSeatId', b.match_seat_id,
   'deckRevisionId', s.deck_revision_id,
   'configurationId', r.configuration_id,
   'formatId', r.format_id,
   'mode', r.mode,
   'startWork', app.read_ai_start_work(b.id, b.binding_epoch),
   'hasPendingStops', b.id::text IN (SELECT target_ref FROM pending_stops),
   'grant', (
     SELECT jsonb_build_object(
       'id', g.id,
       'epoch', g.binding_epoch::text,
       'secretRef', g.grant_secret_ref,
       'deliveryRevision', g.delivery_revision::text,
       'deliveryState', g.delivery_state
     )
     FROM app.controller_grant g
     WHERE g.binding_id = b.id
       AND g.binding_epoch = b.binding_epoch
       AND g.match_seat_id IS NOT DISTINCT FROM b.match_seat_id
       AND g.state = 'active'
   )
  ) body
  FROM app.ai_runner_binding b
  JOIN app.room_slot s ON s.id = b.room_slot_id
  JOIN app.room r ON r.id = s.room_id
  JOIN app.account a ON a.id = s.sponsor_id
  WHERE (p_after IS NULL OR b.id > p_after)
    AND (
      b.id::text IN (SELECT target_ref FROM pending_stops)
      OR (
        b.bootstrap_receipt_id IS NOT NULL
        AND b.desired_state = 'running'
        AND s.retired_at IS NULL
        AND r.state <> 'closed'
        AND NOT EXISTS (
          SELECT 1
          FROM app.match
          WHERE room_id = r.id
            AND state IN ('completed', 'no_contest')
        )
        AND (a.state = 'active' OR app.ai_sponsor_continuing_match(b.id, a.id))
        AND NOT app.ai_slot_ready(s.id)
      )
    )
  ORDER BY b.id
  LIMIT p_limit + 1
 ) selected;

 RETURN app.native_bounded_work_page(rows, p_limit);
END
$function$;

CREATE OR REPLACE FUNCTION app.cleanup_pre_game_lobbies(p_account uuid, p_limit integer DEFAULT 100)
 RETURNS integer
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  lobby app.room;
  receipt app.command_receipt;
  player app.account;
  cleaned integer := 0;
  role_name text;
  has_room_create boolean;
  is_discarded_event_prep boolean;
BEGIN
 IF current_setting('transaction_isolation') <> 'read committed' THEN
  RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'lobby cleanup requires read committed retry';
 END IF;
 IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
  RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid lobby cleanup limit';
 END IF;
 SELECT * INTO player FROM app.account WHERE id = p_account FOR UPDATE;
 IF player.id IS NULL OR player.state <> 'deletion_pending' OR NOT EXISTS (
  SELECT 1 FROM app.command_receipt r WHERE r.account_id = p_account AND r.principal_key = 'human:' || p_account::text
   AND r.scope = 'account_delete' AND r.target_ref = p_account::text AND r.state = 'accepted'
   AND substring(r.result_ref FROM '"statusKeyHash": "([0-9a-f]{64})"') IS NOT NULL
   AND r.result_ref = jsonb_build_object('version', 1, 'statusKeyHash', substring(r.result_ref FROM '"statusKeyHash": "([0-9a-f]{64})"'))::text
   AND r.payload_hash = app.auth_json_hash(jsonb_build_object('statusKeyHash', substring(r.result_ref FROM '"statusKeyHash": "([0-9a-f]{64})"')))
   AND r.response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', p_account))
 ) THEN RETURN 0; END IF;

 FOR lobby IN
  SELECT r.* FROM app.room r WHERE r.state IN ('lobby', 'countdown', 'closed')
   AND (r.host_id = p_account OR EXISTS (
     SELECT 1 FROM app.room_slot s
     WHERE s.room_id = r.id AND s.account_id = p_account AND s.controller_kind = 'human'
   ))
  ORDER BY r.id FOR UPDATE OF r
 LOOP
  -- Recheck references after the strongest room lock. Concurrent FK insertions serialize here.
  IF EXISTS (SELECT 1 FROM app.match WHERE room_id = lobby.id)
   OR EXISTS (SELECT 1 FROM app.invitation WHERE room_id = lobby.id)
   OR EXISTS (SELECT 1 FROM app.room_slot s JOIN app.ai_runner_binding b ON b.room_slot_id = s.id WHERE s.room_id = lobby.id)
   OR EXISTS (SELECT 1 FROM app.room_slot WHERE room_id = lobby.id AND (controller_kind <> 'human' OR sponsor_id IS NOT NULL)) THEN
   CONTINUE;
  END IF;

  SELECT EXISTS (
   SELECT 1 FROM app.command_receipt r
   WHERE r.account_id = lobby.host_id
     AND r.principal_key = 'human:' || lobby.host_id::text
     AND r.scope = 'room_create'
     AND r.target_ref = lobby.host_id::text
     AND r.state = 'accepted'
     AND r.payload_hash = app.auth_json_hash(jsonb_build_object(
       'format', lobby.format_id,
       'profile', lobby.profile_id,
       'mode', lobby.mode,
       'competitive', lobby.competitive,
       'visibility', lobby.visibility
     ))
     AND r.response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', lobby.id))
  ) INTO has_room_create;

  is_discarded_event_prep := (
   NOT has_room_create
   AND lobby.state = 'closed'
   AND lobby.visibility = 'private'
   AND NOT lobby.competitive
   AND lobby.structure = 'bo1'
   AND lobby.launch_event_id IS NULL
   AND lobby.scheduled_event_id IS NULL
   AND lobby.tournament_event_id IS NULL
   AND lobby.queue_claim_receipt_id IS NULL
   AND NOT EXISTS (SELECT 1 FROM app.queue_entry WHERE claimed_room_id = lobby.id)
   AND NOT EXISTS (SELECT 1 FROM app.event_pairing WHERE backing_room_id = lobby.id)
   AND NOT EXISTS (SELECT 1 FROM app.event_pod_seat WHERE backing_room_id = lobby.id)
   AND NOT EXISTS (SELECT 1 FROM app.limited_draft WHERE room_id = lobby.id)
   AND NOT EXISTS (SELECT 1 FROM app.limited_match_seat_pool WHERE room_id = lobby.id)
   AND NOT EXISTS (
     SELECT 1 FROM app.command_receipt r
     WHERE r.scope IN ('room_create', 'room_leave', 'queue_cancel')
       AND (r.target_ref = lobby.id::text OR r.response_payload->'data'->>'resourceId' = lobby.id::text)
   )
   AND NOT EXISTS (
     SELECT 1 FROM app.command_receipt r
     WHERE r.scope = 'room_start_v1'
       AND r.target_ref = lobby.id::text
       AND r.state IN ('pending', 'accepted')
   )
  );

  IF NOT has_room_create AND NOT is_discarded_event_prep THEN
   CONTINUE;
  END IF;

  role_name := CASE WHEN lobby.host_id = p_account THEN 'host' ELSE 'guest' END;
  receipt := app.begin_account_command(
   p_account,
   lobby.id,
   'lobby_retirement_v1',
   lobby.id::text,
   jsonb_build_object('version', 1, 'accountId', p_account, 'roomId', lobby.id, 'role', role_name)
  );
  IF receipt.state <> 'pending' THEN
   RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'lobby cleanup receipt contradicts retained participation';
  END IF;
  IF role_name = 'host' THEN
   DELETE FROM app.room_slot WHERE room_id = lobby.id;
   DELETE FROM app.room WHERE id = lobby.id;
  ELSE
   UPDATE app.room_slot SET account_id = NULL, sponsor_id = NULL, deck_revision_id = NULL, ready = false
    WHERE room_id = lobby.id AND account_id = p_account AND controller_kind = 'human';
   UPDATE app.room SET state = CASE WHEN state = 'closed' THEN 'closed' ELSE 'lobby' END, countdown_at = NULL, revision = revision + 1
    WHERE id = lobby.id;
  END IF;
  PERFORM app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', lobby.id));
  cleaned := cleaned + 1;
  IF cleaned >= p_limit THEN EXIT; END IF;
 END LOOP;
 RETURN cleaned;
END
$function$;

CREATE OR REPLACE FUNCTION app.discard_single_match_preparation()
 RETURNS trigger
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  prepared uuid;
  runner record;
BEGIN
  SELECT id INTO prepared FROM app.room WHERE launch_event_id = OLD.id
    AND state IN ('lobby', 'countdown') FOR UPDATE;
  IF prepared IS NULL OR EXISTS (SELECT 1 FROM app.match WHERE room_id = prepared) THEN
    RETURN NEW;
  END IF;
  FOR runner IN
    SELECT b.id, b.bootstrap_receipt_id FROM app.ai_runner_binding b
    JOIN app.room_slot s ON s.id = b.room_slot_id
    WHERE s.room_id = prepared AND b.desired_state = 'running' ORDER BY b.id
  LOOP
    PERFORM app.request_ai_stop(runner.id, runner.bootstrap_receipt_id);
  END LOOP;
  IF NOT EXISTS (SELECT 1 FROM app.room_slot s JOIN app.ai_runner_binding b ON b.room_slot_id = s.id WHERE s.room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.invitation WHERE room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.queue_entry WHERE claimed_room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.event_pairing WHERE backing_room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.event_pod_seat WHERE backing_room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.limited_draft WHERE room_id = prepared)
    AND NOT EXISTS (SELECT 1 FROM app.limited_match_seat_pool WHERE room_id = prepared) THEN
    DELETE FROM app.room_slot WHERE room_id = prepared;
    DELETE FROM app.room WHERE id = prepared;
  ELSE
    UPDATE app.room SET state = 'closed', countdown_at = NULL, launch_event_id = NULL, revision = revision + 1
      WHERE id = prepared;
  END IF;
  RETURN NEW;
END
$function$;
