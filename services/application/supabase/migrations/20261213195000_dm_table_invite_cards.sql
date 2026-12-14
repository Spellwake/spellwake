BEGIN;

-- Record when each direct table invitation was sent so DM threads can place
-- table invite cards chronologically alongside messages and trade cards.
ALTER TABLE app.event_friend_invite
  ADD COLUMN IF NOT EXISTS created_at timestamptz NOT NULL DEFAULT clock_timestamp();

UPDATE app.event_friend_invite i
SET created_at = n.created_at
FROM app.notification n
WHERE n.recipient_id = i.recipient_id
  AND n.source_kind = 'event_invite'
  AND n.source_ref = i.event_id::text;

-- Keep invite history rows after a lobby starts or cancels so DM threads retain
-- the card with its final state; still revoke active friend grants whenever
-- lobby visibility rotates.
CREATE OR REPLACE FUNCTION app.refresh_event_invites() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF TG_OP='UPDATE' THEN
    IF NEW.visibility IS DISTINCT FROM OLD.visibility AND OLD.countdown_ends_at IS NOT NULL
        AND OLD.state='lobby' THEN
      RAISE EXCEPTION 'Cancel the countdown before changing visibility';
    END IF;
    IF OLD.state='lobby' AND NEW.visibility IS DISTINCT FROM OLD.visibility THEN
      DELETE FROM app.event_friend_invite WHERE event_id=OLD.id;
    END IF;
  END IF;
  IF NEW.visibility <> 'invite_only' OR NEW.state <> 'lobby' THEN
    NEW.invite_code := NULL;
  ELSIF NEW.invite_code IS NULL OR (TG_OP='UPDATE' AND OLD.visibility IS DISTINCT FROM NEW.visibility) THEN
    NEW.invite_code := replace(gen_random_uuid()::text,'-','');
  END IF;
  RETURN NEW;
END $$;

-- Read recent direct table invitations exchanged between the caller and one
-- counterparty for inline DM conversation cards. Exposes no invite codes or
-- private lobby rosters, and returns empty if either player has blocked the other.
CREATE OR REPLACE FUNCTION app.list_friend_event_invitations(p_friend_id uuid)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE
  actor uuid := app.current_account_id();
BEGIN
  IF actor IS NULL OR p_friend_id IS NULL OR actor = p_friend_id THEN
    RETURN '[]'::jsonb;
  END IF;
  IF EXISTS (
    SELECT FROM app.block
    WHERE (blocker_id = actor AND blocked_id = p_friend_id)
       OR (blocker_id = p_friend_id AND blocked_id = actor)
  ) THEN
    RETURN '[]'::jsonb;
  END IF;

  RETURN coalesce((
    SELECT jsonb_agg(row_obj ORDER BY created_at ASC, event_id ASC)
    FROM (
      SELECT
        i.event_id,
        i.created_at,
        jsonb_build_object(
          'id', i.event_id::text || ':' || i.recipient_id::text,
          'eventId', e.id,
          'title', e.title,
          'senderId', e.host_account_id,
          'recipientId', i.recipient_id,
          'sentAt', i.created_at,
          'state', CASE
            WHEN e.state = 'canceled' THEN 'canceled'
            WHEN e.state <> 'lobby' THEN 'started'
            WHEN e.countdown_ends_at IS NOT NULL THEN 'started'
            WHEN e.lobby_expires_at <= statement_timestamp() THEN 'expired'
            WHEN EXISTS (
              SELECT FROM app.event_participant p
              WHERE p.event_id = e.id AND p.account_id = i.recipient_id AND NOT p.dropped
            ) THEN 'joined'
            WHEN (
              SELECT count(*) FROM app.event_participant p
              WHERE p.event_id = e.id AND NOT p.dropped
            ) >= e.target_seats THEN 'full'
            ELSE 'open'
          END
        ) AS row_obj
      FROM app.event_friend_invite i
      JOIN app.event e ON e.id = i.event_id
      WHERE e.origin = 'player'
        AND (
          (e.host_account_id = actor AND i.recipient_id = p_friend_id)
          OR (e.host_account_id = p_friend_id AND i.recipient_id = actor)
        )
      ORDER BY i.created_at DESC
      LIMIT 20
    ) recent
  ), '[]'::jsonb);
END $$;

REVOKE ALL ON FUNCTION app.list_friend_event_invitations(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.list_friend_event_invitations(uuid)
  TO authenticated;

COMMIT;
