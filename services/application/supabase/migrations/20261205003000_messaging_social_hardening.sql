-- Messaging & social hardening:
-- 1. Add created_at + partial DM-unread index on app.notification.
-- 2. Blocking ends any pending or accepted friendship between the pair.
-- 3. Mutual simultaneous friend requests auto-accept instead of silently no-oping.
-- 4. Marking viewed DMs read also clears older unread DMs in the same conversation
--    up to the newest viewed message timestamp so >16 unread messages never strand badges.
BEGIN;

ALTER TABLE app.notification
  ADD COLUMN IF NOT EXISTS created_at timestamptz NOT NULL DEFAULT clock_timestamp();

CREATE INDEX IF NOT EXISTS notification_dm_unread_idx
  ON app.notification (recipient_id, source_ref)
  WHERE source_kind = 'dm_message' AND read_at IS NULL;

CREATE INDEX IF NOT EXISTS notification_recipient_created_idx
  ON app.notification (recipient_id, created_at DESC, id DESC);

CREATE OR REPLACE FUNCTION app.change_friendship(
  p_actor uuid,
  p_other uuid,
  p_action text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  v_friendship app.friendship;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'social',
    p_other::text,
    jsonb_build_object('action', p_action, 'other', p_other::text)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  IF p_action NOT IN ('request', 'accept', 'remove') OR p_action IS NULL THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('action', 'invalid friend action')
    );
  END IF;
  IF NOT app.lock_contact_pair(p_actor, p_other, p_action <> 'remove')
     OR (p_action <> 'remove' AND app.contact_blocked(p_actor, p_other)) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('contact', 'contact unavailable')
    );
  END IF;

  SELECT * INTO v_friendship
  FROM app.friendship
  WHERE account_low_id = least(p_actor, p_other)
    AND account_high_id = greatest(p_actor, p_other)
  FOR UPDATE;

  IF p_action = 'request' THEN
    IF v_friendship.id IS NULL THEN
      INSERT INTO app.friendship(account_low_id, account_high_id, requested_by_id, state)
      VALUES (least(p_actor, p_other), greatest(p_actor, p_other), p_actor, 'pending')
      RETURNING * INTO v_friendship;
    ELSIF v_friendship.state = 'removed' THEN
      UPDATE app.friendship
      SET requested_by_id = p_actor, state = 'pending', accepted_at = NULL
      WHERE id = v_friendship.id
      RETURNING * INTO v_friendship;
    ELSIF v_friendship.state = 'pending' AND v_friendship.requested_by_id <> p_actor THEN
      UPDATE app.friendship
      SET state = 'accepted', accepted_at = clock_timestamp()
      WHERE id = v_friendship.id
      RETURNING * INTO v_friendship;
    END IF;
  ELSIF p_action = 'accept' THEN
    IF v_friendship.id IS NULL OR v_friendship.state <> 'pending' OR v_friendship.requested_by_id = p_actor THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object('friendship', 'no incoming request to accept')
      );
    END IF;
    UPDATE app.friendship
    SET state = 'accepted', accepted_at = clock_timestamp()
    WHERE id = v_friendship.id
    RETURNING * INTO v_friendship;
  ELSE
    IF v_friendship.id IS NULL THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object('friendship', 'friendship unavailable')
      );
    END IF;
    UPDATE app.friendship
    SET state = 'removed', accepted_at = NULL
    WHERE id = v_friendship.id
    RETURNING * INTO v_friendship;
  END IF;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', v_friendship.id::text)
  );
END $$;

CREATE OR REPLACE FUNCTION app.change_block(
  p_actor uuid,
  p_other uuid,
  p_blocked boolean,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'social',
    p_other::text,
    jsonb_build_object('action', 'block', 'other', p_other::text, 'blocked', p_blocked)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  IF p_blocked IS NULL OR NOT app.lock_contact_pair(p_actor, p_other, false) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('contact', 'contact unavailable')
    );
  END IF;

  IF p_blocked THEN
    INSERT INTO app.block(blocker_id, blocked_id, created_at)
    VALUES (p_actor, p_other, clock_timestamp())
    ON CONFLICT DO NOTHING;

    UPDATE app.friendship
    SET state = 'removed', accepted_at = NULL
    WHERE account_low_id = least(p_actor, p_other)
      AND account_high_id = greatest(p_actor, p_other)
      AND state IN ('pending', 'accepted');
  ELSE
    DELETE FROM app.block
    WHERE blocker_id = p_actor AND blocked_id = p_other;
  END IF;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', p_other::text)
  );
END $$;

CREATE OR REPLACE FUNCTION app.mark_direct_messages_read(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_conversation uuid,
  p_messages uuid[]
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  matched bigint;
  newest_sent_at timestamptz;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'message read acknowledgment requires read committed';
  END IF;
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_conversation IS NULL OR NOT app.valid_direct_read_ids(p_messages)
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_request, p_conversation) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id,
    p_request,
    'chat_read',
    p_conversation::text,
    jsonb_build_object('messageIds', to_jsonb(p_messages))
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  SELECT count(*), max(m.sent_at)
  INTO matched, newest_sent_at
  FROM app.message m
  JOIN app.conversation c ON c.id = m.conversation_id
  WHERE m.id = ANY(p_messages)
    AND m.conversation_id = p_conversation
    AND c.kind = 'dm'
    AND player.id IN (c.dm_low_account_id, c.dm_high_account_id)
    AND EXISTS (
      SELECT 1 FROM app.conversation_member cm
      WHERE cm.conversation_id = c.id AND cm.account_id = player.id
    );

  IF matched <> cardinality(p_messages) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('conversation', 'conversation unavailable')
    );
  END IF;

  -- Mark the explicitly acknowledged messages plus any older unread messages
  -- in the same conversation up to newest_sent_at so >16 unread messages never strand badges.
  UPDATE app.notification n
  SET read_at = clock_timestamp()
  WHERE n.recipient_id = player.id
    AND n.source_kind = 'dm_message'
    AND n.read_at IS NULL
    AND (
      n.source_ref IN (SELECT id::text FROM unnest(p_messages) id)
      OR n.source_ref IN (
        SELECT m.id::text
        FROM app.message m
        WHERE m.conversation_id = p_conversation
          AND m.sent_at <= newest_sent_at
      )
    );

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', p_conversation)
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

REVOKE ALL ON FUNCTION
  app.change_friendship(uuid, uuid, text, uuid),
  app.change_block(uuid, uuid, boolean, uuid),
  app.mark_direct_messages_read(uuid, uuid, uuid, uuid, uuid[])
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION app.mark_direct_messages_read(uuid, uuid, uuid, uuid, uuid[]) TO service_role;

COMMIT;
