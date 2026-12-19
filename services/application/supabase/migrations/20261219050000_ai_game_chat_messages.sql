BEGIN;

-- Service-role persisted match chat messages authored by native AI seats.
-- Kept separate from human `app.message` so human receipt/block triggers remain
-- untouched while `app.read_my_game_chat` projects human and AI messages seamlessly
-- in exact descending chronological order.
CREATE TABLE app.ai_game_message (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  match_id uuid NOT NULL REFERENCES app.match(id) ON DELETE CASCADE,
  conversation_id uuid NOT NULL REFERENCES app.conversation(id) ON DELETE CASCADE,
  seat_id uuid NOT NULL REFERENCES app.match_seat(id) ON DELETE CASCADE,
  send_request_ref text NOT NULL,
  author text NOT NULL CHECK (author ~ '^[A-Za-z0-9_]{3,24}$'),
  body text NOT NULL CHECK (length(body) BETWEEN 1 AND 500 AND body ~ '[^[:space:]]'),
  sent_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (seat_id, send_request_ref)
);

CREATE INDEX ai_game_message_conversation_page
  ON app.ai_game_message(conversation_id, sent_at DESC, id DESC);

ALTER TABLE app.ai_game_message ENABLE ROW LEVEL SECURITY;

REVOKE ALL ON TABLE app.ai_game_message
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT, INSERT ON TABLE app.ai_game_message TO service_role;

-- Service-role RPC allowing native AI seats to post in-game table chat replies
-- directly into the match's game conversation.
CREATE FUNCTION app.send_native_ai_game_message(
  p_match uuid,
  p_seat uuid,
  p_request uuid,
  p_body text
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  seat_row app.match_seat;
  match_row app.match;
  conv_id uuid;
  existing_row app.ai_game_message;
  author_name text;
  cleaned_body text;
  message_id uuid;
BEGIN
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_seat IS NULL OR p_seat = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  cleaned_body := btrim(coalesce(p_body, ''));
  IF length(cleaned_body) NOT BETWEEN 1 AND 500 OR cleaned_body !~ '[^[:space:]]' THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('body', 'message must contain 1 to 500 characters')
    );
  END IF;

  SELECT * INTO seat_row
  FROM app.match_seat
  WHERE id = p_seat AND match_id = p_match AND controller_kind = 'ai';
  IF seat_row.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seat', 'unavailable'));
  END IF;

  SELECT * INTO match_row
  FROM app.match
  WHERE id = p_match AND state IN ('ready', 'active', 'between_games') AND accepted_release_id IS NOT NULL;
  IF match_row.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'conversation unavailable'));
  END IF;

  SELECT c.id INTO conv_id
  FROM app.conversation c
  WHERE c.kind = 'game' AND c.match_id = p_match;
  IF conv_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversation', 'conversation unavailable'));
  END IF;

  SELECT * INTO existing_row
  FROM app.ai_game_message
  WHERE seat_id = p_seat AND send_request_ref = p_request::text;
  IF FOUND THEN
    IF existing_row.match_id IS DISTINCT FROM p_match OR existing_row.body IS DISTINCT FROM cleaned_body THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', existing_row.id::text));
  END IF;

  author_name := CASE WHEN seat_row.ai_tier = 'advanced' THEN 'AI_Advanced_' ELSE 'AI_Bot_' END
    || (seat_row.seat_index + 1)::text;

  INSERT INTO app.ai_game_message(match_id, conversation_id, seat_id, send_request_ref, author, body, sent_at)
  VALUES (p_match, conv_id, p_seat, p_request::text, author_name, cleaned_body, clock_timestamp())
  RETURNING id INTO message_id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', message_id::text));
END $$;

REVOKE ALL ON FUNCTION app.send_native_ai_game_message(uuid, uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.send_native_ai_game_message(uuid, uuid, uuid, text) TO service_role;

-- Update `app.read_my_game_chat` so admitted human participants receive AI seat
-- replies seamlessly alongside human messages with identical descending cursor paging.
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
        'sentAt', page.sent_at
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
