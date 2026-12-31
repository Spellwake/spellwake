BEGIN;

-- Allow seated human participants in open player tables and open system events
-- (scheduled flights / queues) to invite their friends, while keeping
-- friends_only and invite_only player tables strictly host-controlled.
ALTER TABLE app.event_friend_invite
  ADD COLUMN IF NOT EXISTS sender_id uuid REFERENCES app.account(id) ON DELETE CASCADE;

UPDATE app.event_friend_invite i
SET sender_id = e.host_account_id
FROM app.event e
WHERE e.id = i.event_id
  AND i.sender_id IS NULL;

DELETE FROM app.event_friend_invite
WHERE sender_id IS NULL;

ALTER TABLE app.event_friend_invite
  ALTER COLUMN sender_id SET NOT NULL;

ALTER TABLE app.event_friend_invite
  DROP CONSTRAINT IF EXISTS event_friend_invite_pkey;

ALTER TABLE app.event_friend_invite
  ADD CONSTRAINT event_friend_invite_pkey PRIMARY KEY (event_id, sender_id, recipient_id);

CREATE INDEX IF NOT EXISTS event_friend_invite_event_recipient_idx
  ON app.event_friend_invite (event_id, recipient_id);

CREATE OR REPLACE FUNCTION app.read_event_invitation(p_event_id uuid, p_invite_code text)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  is_friend boolean;
  invited boolean;
  seats integer;
BEGIN
  IF actor IS NULL THEN RETURN NULL; END IF;
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
    AND origin IN ('player', 'system_scheduled', 'system_queue');
  IF NOT FOUND THEN RETURN NULL; END IF;
  IF ev.origin = 'player' AND ev.host_account_id IS NULL THEN RETURN NULL; END IF;

  IF (ev.host_account_id IS NOT NULL AND actor = ev.host_account_id)
     OR app.is_event_participant(ev.id) THEN
    RETURN jsonb_build_object(
      'state', 'seated',
      'visibility', ev.visibility,
      'inviteCode', CASE
        WHEN ev.host_account_id IS NOT NULL AND actor = ev.host_account_id
          AND ev.visibility = 'invite_only' AND ev.state = 'lobby'
        THEN ev.invite_code
      END,
      'invited', CASE
        WHEN (ev.host_account_id IS NOT NULL AND actor = ev.host_account_id)
          OR ev.visibility = 'open' THEN coalesce((
          SELECT jsonb_agg(recipient_id ORDER BY recipient_id)
          FROM app.event_friend_invite
          WHERE event_id = ev.id AND sender_id = actor
        ), '[]'::jsonb)
        ELSE '[]'::jsonb
      END
    );
  END IF;

  IF ev.state <> 'lobby' OR ev.countdown_ends_at IS NOT NULL
     OR ev.lobby_expires_at <= statement_timestamp() THEN
    RETURN NULL;
  END IF;

  IF ev.origin = 'player' THEN
    IF EXISTS (
      SELECT FROM app.block
      WHERE (blocker_id = actor AND blocked_id = ev.host_account_id)
         OR (blocker_id = ev.host_account_id AND blocked_id = actor)
    ) THEN
      RETURN NULL;
    END IF;
    SELECT EXISTS(
      SELECT FROM app.friendship
      WHERE account_low_id = least(actor, ev.host_account_id)
        AND account_high_id = greatest(actor, ev.host_account_id)
        AND state = 'accepted'
    ) INTO is_friend;
    SELECT is_friend AND EXISTS(
      SELECT FROM app.event_friend_invite
      WHERE event_id = ev.id
        AND sender_id = ev.host_account_id
        AND recipient_id = actor
    ) INTO invited;
    IF ev.visibility = 'friends_only' AND NOT is_friend THEN
      RETURN jsonb_build_object('state', 'friends_only');
    END IF;
    IF ev.visibility = 'invite_only' AND (ev.invite_code IS NULL OR
        (NOT invited AND p_invite_code IS DISTINCT FROM ev.invite_code)) THEN
      RETURN jsonb_build_object('state', 'private');
    END IF;
  END IF;

  SELECT count(*) INTO seats FROM app.event_participant WHERE event_id = ev.id AND NOT dropped;
  IF seats >= ev.target_seats THEN
    RETURN jsonb_build_object('state', 'full');
  END IF;

  RETURN jsonb_build_object(
    'state', 'available',
    'inviteCode', CASE
      WHEN ev.origin = 'player' AND ev.visibility = 'invite_only' AND NOT coalesce(invited, false)
      THEN ev.invite_code
    END,
    'event', jsonb_build_object(
      'id', ev.id, 'title', ev.title, 'origin', ev.origin, 'state', ev.state, 'visibility', ev.visibility,
      'play_mode', ev.play_mode, 'card_source', ev.card_source, 'format_id', ev.format_id,
      'tournament_structure', ev.tournament_structure, 'target_seats', ev.target_seats,
      'filled_seats', seats, 'total_rounds', ev.total_rounds, 'limited_ownership', ev.limited_ownership,
      'required_sealed_product_id', ev.required_sealed_product_id, 'required_product_qty', ev.required_product_qty,
      'pack_mix_label', ev.pack_mix_label, 'entry_product_unit_coins', ev.entry_product_unit_coins,
      'prize_fee_per_player_coins', ev.prize_fee_per_player_coins, 'host_extra_fee_coins', ev.host_extra_fee_coins,
      'system_entry_coins', ev.system_entry_coins, 'system_burn_coins', ev.system_burn_coins,
      'commander_bracket', ev.commander_bracket
    ) || jsonb_build_object(
      'card_pool_revision_id', ev.card_pool_revision_id,
      'card_pool_name', (SELECT cp.name FROM app.card_pool_revision cp WHERE cp.id = ev.card_pool_revision_id),
      'pack_funding_mode', ev.pack_funding_mode
    )
  );
END
$fn$;

CREATE OR REPLACE FUNCTION app.invite_event_friend(p_event_id uuid, p_recipient_id uuid)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $fn$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  can_invite boolean;
BEGIN
  IF actor IS NULL OR actor = p_recipient_id THEN RETURN false; END IF;
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
    AND origin IN ('player', 'system_scheduled', 'system_queue')
    AND state = 'lobby'
  FOR UPDATE;
  IF NOT FOUND THEN RETURN false; END IF;

  can_invite := (ev.origin = 'player' AND ev.host_account_id = actor)
    OR (ev.visibility = 'open' AND app.is_event_participant(ev.id));

  IF NOT can_invite
    OR ev.countdown_ends_at IS NOT NULL
    OR ev.lobby_expires_at <= clock_timestamp()
    OR NOT EXISTS (SELECT FROM app.account WHERE id = p_recipient_id AND state = 'active')
    OR NOT EXISTS (
      SELECT FROM app.friendship
      WHERE state = 'accepted'
        AND account_low_id = least(actor, p_recipient_id)
        AND account_high_id = greatest(actor, p_recipient_id)
    )
    OR EXISTS (
      SELECT FROM app.block
      WHERE (blocker_id = actor AND blocked_id = p_recipient_id)
         OR (blocker_id = p_recipient_id AND blocked_id = actor)
    )
    OR (ev.host_account_id IS NOT NULL AND EXISTS (
      SELECT FROM app.block
      WHERE (blocker_id = ev.host_account_id AND blocked_id = p_recipient_id)
         OR (blocker_id = p_recipient_id AND blocked_id = ev.host_account_id)
    ))
    OR EXISTS (
      SELECT FROM app.event_participant
      WHERE event_id = ev.id AND account_id = p_recipient_id AND NOT dropped
    )
    OR (SELECT count(*) FROM app.event_participant WHERE event_id = ev.id AND NOT dropped) >= ev.target_seats
  THEN
    RETURN false;
  END IF;

  INSERT INTO app.event_friend_invite(event_id, sender_id, recipient_id)
  VALUES (ev.id, actor, p_recipient_id)
  ON CONFLICT (event_id, sender_id, recipient_id) DO NOTHING;

  IF FOUND THEN
    INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
    VALUES (
      p_recipient_id,
      'event_invite',
      ev.id::text,
      jsonb_build_object('eventId', ev.id, 'invitedBy', actor)::text
    )
    ON CONFLICT (recipient_id, source_kind, source_ref)
      DO UPDATE SET body = excluded.body, read_at = NULL, created_at = clock_timestamp();
  END IF;
  RETURN true;
END
$fn$;

CREATE OR REPLACE FUNCTION app.list_friend_event_invitations(p_friend_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $fn$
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
          'senderId', i.sender_id,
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
      WHERE e.origin IN ('player', 'system_scheduled', 'system_queue')
        AND (
          (i.sender_id = actor AND i.recipient_id = p_friend_id)
          OR (i.sender_id = p_friend_id AND i.recipient_id = actor)
        )
      ORDER BY i.created_at DESC
      LIMIT 20
    ) recent
  ), '[]'::jsonb);
END
$fn$;

NOTIFY pgrst, 'reload schema';

COMMIT;
