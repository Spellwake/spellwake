-- Friend presence (online / away / offline) scoped strictly to mutual, unblocked friends
-- inside private social projections (`app.social_person_snapshot`), never on public profiles.
BEGIN;

CREATE TABLE IF NOT EXISTS app.account_presence (
  account_id uuid PRIMARY KEY REFERENCES app.account(id) ON DELETE CASCADE,
  status text NOT NULL CHECK (status IN ('online', 'away')),
  updated_at timestamptz NOT NULL DEFAULT statement_timestamp()
);

ALTER TABLE app.account_presence ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_presence FORCE ROW LEVEL SECURITY;

REVOKE ALL ON TABLE app.account_presence
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.report_my_presence(p_status text) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  evaluated timestamptz := statement_timestamp();
BEGIN
  IF p_status IS NULL OR p_status NOT IN ('online', 'away', 'offline') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('presence', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_status = 'offline' THEN
    DELETE FROM app.account_presence WHERE account_id = actor;
  ELSE
    INSERT INTO app.account_presence (account_id, status, updated_at)
    VALUES (actor, p_status, evaluated)
    ON CONFLICT (account_id) DO UPDATE
      SET status = EXCLUDED.status,
          updated_at = EXCLUDED.updated_at;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('accountId', actor, 'status', p_status)
  );
END $$;

REVOKE ALL ON FUNCTION app.report_my_presence(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.report_my_presence(text) TO authenticated;

CREATE OR REPLACE FUNCTION app.social_person_snapshot(p_actor uuid, p_peer uuid, p_at timestamptz) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
 SELECT app.account_identity_json(a) || jsonb_build_object(
   'relationship', CASE
     WHEN a.state = 'deleted' THEN 'none'
     WHEN f.state = 'accepted' THEN 'friend'
     WHEN f.state = 'pending' AND f.requested_by_id = p_actor THEN 'outgoing_request'
     WHEN f.state = 'pending' THEN 'incoming_request'
     ELSE 'none'
   END,
   'friendshipId', CASE
     WHEN a.state <> 'deleted' AND f.state IN ('pending', 'accepted') THEN f.id
   END,
   'isBlocked', EXISTS(
     SELECT 1 FROM app.block b
     WHERE b.blocker_id = p_actor AND b.blocked_id = a.id
   ),
   'canContact', app.contact_allowed_at(p_actor, a.id, p_at),
   'conversationId', c.id,
   'unreadMessages', (
     SELECT count(*)::text
     FROM app.message m
     JOIN app.notification n
       ON n.source_kind = 'dm_message'
      AND n.source_ref = m.id::text
      AND n.recipient_id = p_actor
      AND n.read_at IS NULL
     WHERE m.conversation_id = c.id AND m.sender_id <> p_actor
   ),
   'supporter', app.active_supporter_tier(a.id) IS NOT NULL,
   'presence', CASE
     WHEN a.state <> 'deleted'
      AND f.state = 'accepted'
      AND NOT EXISTS(
        SELECT 1 FROM app.block b
        WHERE (b.blocker_id = p_actor AND b.blocked_id = a.id)
           OR (b.blocker_id = a.id AND b.blocked_id = p_actor)
      )
     THEN CASE
       WHEN ap.updated_at IS NOT NULL AND ap.updated_at >= p_at - interval '90 seconds'
       THEN ap.status
       ELSE 'offline'
     END
     ELSE NULL
   END
 )
 FROM app.account a
 LEFT JOIN app.friendship f
   ON f.account_low_id = least(p_actor, a.id)
  AND f.account_high_id = greatest(p_actor, a.id)
 LEFT JOIN app.conversation c
   ON c.kind = 'dm'
  AND c.dm_low_account_id = least(p_actor, a.id)
  AND c.dm_high_account_id = greatest(p_actor, a.id)
  AND EXISTS(
    SELECT 1 FROM app.conversation_member cm
    WHERE cm.conversation_id = c.id AND cm.account_id = p_actor
  )
 LEFT JOIN app.account_presence ap ON ap.account_id = a.id
 WHERE a.id = p_peer AND a.id <> p_actor
$$;

COMMIT;
