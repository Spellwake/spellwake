-- Curated 6-emoji message reactions shared across all five chat surfaces:
-- Direct Messages, Trade Room, In-Game Table Chat (human + AI messages),
-- Event Lobby Chat, and Tournament Hub Chat.
-- Enforces one reaction per account per message (WhatsApp / iMessage semantics).
BEGIN;

CREATE TABLE app.message_reaction (
  scope text NOT NULL CHECK (scope IN ('conversation', 'event')),
  message_id uuid NOT NULL,
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  emoji text NOT NULL CHECK (emoji IN ('👍', '❤️', '😂', '😮', '🔥', '💀')),
  reacted_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (scope, message_id, account_id)
);

CREATE INDEX idx_message_reaction_lookup
  ON app.message_reaction (scope, message_id, reacted_at ASC, account_id ASC);

ALTER TABLE app.message_reaction ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.message_reaction FORCE ROW LEVEL SECURITY;

REVOKE ALL ON TABLE app.message_reaction
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Internal aggregation helper: returns compact deterministic JSON array of
-- reaction groups for a single message from the caller's perspective.
CREATE OR REPLACE FUNCTION app.message_reactions_json(
  p_scope text,
  p_message_id uuid,
  p_actor uuid
) RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'emoji', g.emoji,
        'count', g.cnt,
        'reactedByMe', g.reacted_by_me,
        'reactors', g.reactors
      )
      ORDER BY
        CASE g.emoji
          WHEN '👍' THEN 1
          WHEN '❤️' THEN 2
          WHEN '😂' THEN 3
          WHEN '😮' THEN 4
          WHEN '🔥' THEN 5
          WHEN '💀' THEN 6
          ELSE 99
        END
    ),
    '[]'::jsonb
  )
  FROM (
    SELECT
      mr.emoji,
      count(*)::integer AS cnt,
      bool_or(mr.account_id = p_actor) AS reacted_by_me,
      (
        SELECT coalesce(jsonb_agg(r.display_name ORDER BY r.ord), '[]'::jsonb)
        FROM (
          SELECT
            CASE WHEN a2.state = 'deleted' THEN 'Deleted player' ELSE a2.username END AS display_name,
            row_number() OVER (ORDER BY mr2.reacted_at ASC, mr2.account_id ASC) AS ord
          FROM app.message_reaction mr2
          JOIN app.account a2 ON a2.id = mr2.account_id
          WHERE mr2.scope = p_scope
            AND mr2.message_id = p_message_id
            AND mr2.emoji = mr.emoji
          ORDER BY mr2.reacted_at ASC, mr2.account_id ASC
          LIMIT 20
        ) r
      ) AS reactors
    FROM app.message_reaction mr
    WHERE mr.scope = p_scope
      AND mr.message_id = p_message_id
    GROUP BY mr.emoji
  ) g;
$$;

REVOKE ALL ON FUNCTION app.message_reactions_json(text, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Authenticated toggle RPC: adds, swaps, or removes the caller's single
-- reaction on an authorized conversation or event chat message.
CREATE OR REPLACE FUNCTION app.toggle_message_reaction(
  p_scope text,
  p_message_id uuid,
  p_emoji text
) RETURNS jsonb
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_conv app.conversation;
  v_conversation_id uuid;
  v_peer uuid;
  v_event_id uuid;
  v_kind text;
  v_existing_emoji text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_scope IS NULL OR p_scope NOT IN ('conversation', 'event')
     OR p_message_id IS NULL OR p_message_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_emoji IS NULL OR p_emoji NOT IN ('👍', '❤️', '😂', '😮', '🔥', '💀') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reaction', 'invalid'));
  END IF;

  IF p_scope = 'conversation' THEN
    SELECT m.conversation_id INTO v_conversation_id
    FROM app.message m
    WHERE m.id = p_message_id;

    IF v_conversation_id IS NULL THEN
      SELECT am.conversation_id INTO v_conversation_id
      FROM app.ai_game_message am
      WHERE am.id = p_message_id;
    END IF;

    IF v_conversation_id IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
    END IF;

    SELECT * INTO v_conv
    FROM app.conversation c
    WHERE c.id = v_conversation_id
      AND EXISTS (
        SELECT 1 FROM app.conversation_member cm
        WHERE cm.conversation_id = c.id AND cm.account_id = actor
      );

    IF NOT FOUND THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
    END IF;

    IF v_conv.kind = 'dm' THEN
      IF actor NOT IN (v_conv.dm_low_account_id, v_conv.dm_high_account_id) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
      END IF;
      v_peer := CASE
        WHEN v_conv.dm_low_account_id = actor THEN v_conv.dm_high_account_id
        ELSE v_conv.dm_low_account_id
      END;
      IF EXISTS (
        SELECT 1 FROM app.block b
        WHERE (b.blocker_id = actor AND b.blocked_id = v_peer)
           OR (b.blocker_id = v_peer AND b.blocked_id = actor)
      ) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
      END IF;
    ELSIF v_conv.kind = 'game' THEN
      IF v_conv.match_id IS NULL OR NOT app.can_read_match(v_conv.match_id) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
      END IF;
    ELSE
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
    END IF;
  ELSE
    SELECT ecm.event_id, ecm.kind INTO v_event_id, v_kind
    FROM app.event_chat_message ecm
    WHERE ecm.id = p_message_id;

    IF v_event_id IS NULL OR v_kind IS DISTINCT FROM 'message' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
    END IF;

    IF NOT EXISTS (
      SELECT 1 FROM app.event ev
      WHERE ev.id = v_event_id
        AND (
          ev.host_account_id = actor
          OR EXISTS (
            SELECT 1 FROM app.event_participant ep
            WHERE ep.event_id = ev.id AND ep.account_id = actor
          )
        )
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('message', 'unavailable'));
    END IF;
  END IF;

  SELECT mr.emoji INTO v_existing_emoji
  FROM app.message_reaction mr
  WHERE mr.scope = p_scope
    AND mr.message_id = p_message_id
    AND mr.account_id = actor
  FOR UPDATE;

  IF FOUND THEN
    IF v_existing_emoji = p_emoji THEN
      DELETE FROM app.message_reaction
      WHERE scope = p_scope
        AND message_id = p_message_id
        AND account_id = actor;
    ELSE
      UPDATE app.message_reaction
      SET emoji = p_emoji,
          reacted_at = clock_timestamp()
      WHERE scope = p_scope
        AND message_id = p_message_id
        AND account_id = actor;
    END IF;
  ELSE
    INSERT INTO app.message_reaction (scope, message_id, account_id, emoji, reacted_at)
    VALUES (p_scope, p_message_id, actor, p_emoji, clock_timestamp());
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'scope', p_scope,
      'messageId', p_message_id,
      'reactions', app.message_reactions_json(p_scope, p_message_id, actor)
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.toggle_message_reaction(text, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.toggle_message_reaction(text, uuid, text) TO authenticated;

-- Bulk reader for event lobby & tournament hub chat reactions (1 query per event poll).
CREATE OR REPLACE FUNCTION app.read_event_chat_reactions(
  p_event_id uuid
) RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_by_message jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_event_id IS NULL OR p_event_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'invalid'));
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.event ev
    WHERE ev.id = p_event_id
      AND (
        ev.host_account_id = actor
        OR EXISTS (
          SELECT 1 FROM app.event_participant ep
          WHERE ep.event_id = ev.id AND ep.account_id = actor
        )
      )
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  SELECT coalesce(
    jsonb_object_agg(
      msg.id::text,
      app.message_reactions_json('event', msg.id, actor)
    ),
    '{}'::jsonb
  )
  INTO v_by_message
  FROM (
    SELECT DISTINCT ecm.id
    FROM app.event_chat_message ecm
    JOIN app.message_reaction mr
      ON mr.scope = 'event'
     AND mr.message_id = ecm.id
    WHERE ecm.event_id = p_event_id
      AND ecm.kind = 'message'
  ) msg;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'byMessage', v_by_message
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_event_chat_reactions(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_event_chat_reactions(uuid) TO authenticated;

-- Project reactions on direct messages (shared by Messages panel and Trade Room).
CREATE OR REPLACE FUNCTION app.read_my_direct_messages(
  p_conversation uuid,
  p_before_at timestamptz,
  p_before_id uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  peer uuid;
  items jsonb;
BEGIN
  IF p_conversation IS NULL OR p_conversation = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 16
     OR ((p_before_at IS NULL) <> (p_before_id IS NULL))
     OR p_before_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('page', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT CASE WHEN c.dm_low_account_id = actor THEN c.dm_high_account_id ELSE c.dm_low_account_id END
  INTO peer
  FROM app.conversation c
  WHERE c.id = p_conversation
    AND c.kind = 'dm'
    AND actor IN (c.dm_low_account_id, c.dm_high_account_id)
    AND EXISTS (
      SELECT 1 FROM app.conversation_member cm
      WHERE cm.conversation_id = c.id AND cm.account_id = actor
    );
  IF peer IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'unavailable'));
  END IF;

  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'id', m.message_id,
        'senderId', m.sender_id,
        'author', m.author,
        'body', m.body,
        'sentAt', m.sent_at,
        'reactions', app.message_reactions_json('conversation', m.message_id, actor)
      )
      ORDER BY m.sent_at DESC, m.message_id DESC
    ),
    '[]'::jsonb
  )
  INTO items
  FROM app.read_conversation_messages(actor, p_conversation, p_before_at, p_before_id, p_limit) m;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'conversationId', p_conversation,
      'person', app.social_person_snapshot(actor, peer, statement_timestamp()),
      'items', items,
      'nextCursor', CASE
        WHEN jsonb_array_length(items) = p_limit
        THEN jsonb_build_object('sentAt', items->-1->'sentAt', 'id', items->-1->'id')
      END
    )
  );
END $$;

-- Project reactions on in-game table chat (both human and native AI messages).
CREATE OR REPLACE FUNCTION app.read_my_game_chat(
  p_match uuid,
  p_before_at timestamptz,
  p_before_id uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_conversation_id uuid;
  participants jsonb;
  items jsonb;
  cursor_value jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 16
     OR ((p_before_at IS NULL) <> (p_before_id IS NULL))
     OR p_before_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR (p_before_at IS NOT NULL AND NOT isfinite(p_before_at)) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('page', 'invalid'));
  END IF;
  IF NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'unavailable'));
  END IF;
  SELECT id INTO v_conversation_id
  FROM app.conversation c
  WHERE c.kind = 'game' AND c.match_id = p_match
    AND EXISTS (
      SELECT 1 FROM app.conversation_member cm
      WHERE cm.conversation_id = c.id AND cm.account_id = actor
    );
  IF v_conversation_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'unavailable'));
  END IF;

  SELECT jsonb_agg(
    jsonb_build_object('id', p.id, 'username', p.username, 'isDeleted', p.is_deleted)
    ORDER BY p.id
  )
  INTO participants
  FROM (
    SELECT a.id AS id,
           CASE WHEN a.state = 'deleted' THEN 'Deleted player' ELSE a.username END AS username,
           (a.state = 'deleted') AS is_deleted
    FROM app.match_seat s
    JOIN app.account a ON a.id = s.account_id
    WHERE s.match_id = p_match AND s.controller_kind = 'human'
    UNION ALL
    SELECT s.id AS id,
           (CASE WHEN s.ai_tier = 'advanced' THEN 'AI_Advanced_' ELSE 'AI_Bot_' END || (s.seat_index + 1)::text) AS username,
           false AS is_deleted
    FROM app.match_seat s
    WHERE s.match_id = p_match AND s.controller_kind = 'ai'
  ) p;

  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'id', page.message_id,
        'senderId', page.sender_id,
        'author', page.author,
        'body', page.body,
        'sentAt', page.sent_at,
        'reactions', app.message_reactions_json('conversation', page.message_id, actor)
      )
      ORDER BY page.sent_at DESC, page.message_id DESC
    ),
    '[]'::jsonb
  )
  INTO items
  FROM (
    SELECT merged.message_id, merged.sender_id, merged.author, merged.body, merged.sent_at
    FROM (
      SELECT m.message_id, m.sender_id, m.author, m.body, m.sent_at
      FROM app.read_conversation_messages(actor, v_conversation_id, p_before_at, p_before_id, p_limit) m
      UNION ALL
      SELECT am.id AS message_id,
             am.seat_id AS sender_id,
             am.author,
             am.body,
             am.sent_at
      FROM app.ai_game_message am
      WHERE am.conversation_id = v_conversation_id
        AND (p_before_at IS NULL OR (am.sent_at, am.id) < (p_before_at, p_before_id))
    ) merged
    ORDER BY merged.sent_at DESC, merged.message_id DESC
    LIMIT p_limit
  ) page;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_value := jsonb_build_object('sentAt', items->-1->'sentAt', 'id', items->-1->'id');
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'matchId', p_match,
      'conversationId', v_conversation_id,
      'participants', participants,
      'canSend', app.game_message_context(actor, v_conversation_id) IS NOT NULL,
      'items', items,
      'nextCursor', cursor_value
    )
  );
END $$;

COMMIT;
