BEGIN;

-- Inviting a player by name wrote a notification and nothing else, so the
-- invited player could not enter a private room. A named invitation is now an
-- ordinary invitation row: issued by the host, released with the room's other
-- invitations and revoked the same way. Its hash is derived from the room and
-- the invited account, so no capability text is stored and only that account's
-- own verified join can present it.
DO $$ BEGIN
  IF pg_catalog.encode(pg_catalog.sha256(pg_catalog.convert_to(
       (SELECT prosrc FROM pg_catalog.pg_proc WHERE oid='app.join_room(uuid,uuid,text,uuid)'::regprocedure),
       'UTF8')),'hex') IS DISTINCT FROM '6918ac35d4e4db6a24a47120dc5148e6df5dd4bf6cab03c9bf5e51458d3c2fdc' THEN
    RAISE EXCEPTION 'named invitation join predecessor differs';
  END IF;
  IF pg_catalog.encode(pg_catalog.sha256(pg_catalog.convert_to(
       (SELECT prosrc FROM pg_catalog.pg_proc WHERE oid='app.invite_room_player_by_username(uuid,text,uuid)'::regprocedure),
       'UTF8')),'hex') IS DISTINCT FROM '049d56c33253b04c84e378750f1d25f54fd55df1c410774b4104de4eabde1dbc' THEN
    RAISE EXCEPTION 'named invitation issue predecessor differs';
  END IF;
END $$;

-- A delivered link's hash is the SHA-256 of 32 secret bytes. This preimage is
-- always longer than that, so no link token can be made to match it.
CREATE FUNCTION app.named_room_invitation_hash(p_room uuid, p_account uuid) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE SET search_path = '' AS $$
  SELECT pg_catalog.encode(pg_catalog.sha256(pg_catalog.convert_to(
    'spellwake-room-named-invitation-v1:' || p_room::text || ':' || p_account::text, 'UTF8')), 'hex')
$$;

CREATE OR REPLACE FUNCTION app.invite_room_player_by_username(
  p_room uuid,
  p_username text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  r app.room;
  target app.account;
  named_hash text;
  existing app.invitation;
  notif_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  -- The host account, then the room: the order every invitation source takes,
  -- so a room that is starting either sees this invitation or refuses it.
  PERFORM id FROM app.account WHERE id = actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO r FROM app.room WHERE id = p_room AND host_id = actor AND state = 'lobby' FOR NO KEY UPDATE;
  IF r.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'unavailable'));
  END IF;
  SELECT * INTO target FROM app.account WHERE lower(username) = lower(btrim(COALESCE(p_username, ''))) AND state = 'active' AND id <> actor;
  IF target.id IS NULL OR EXISTS (
    SELECT 1 FROM app.block WHERE (blocker_id = target.id AND blocked_id = actor) OR (blocker_id = actor AND blocked_id = target.id)
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('player', 'unavailable'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM app.room_slot WHERE room_id = p_room AND account_id = target.id AND retired_at IS NULL
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('player', 'present'));
  END IF;

  -- One invitation per room and player. A released hash is never issued again,
  -- so a player whose invitation the host revoked stays uninvited by name.
  named_hash := app.named_room_invitation_hash(p_room, target.id);
  SELECT * INTO existing FROM app.invitation WHERE token_hash = named_hash;
  IF existing.id IS NULL THEN
    INSERT INTO app.invitation(room_id, issuer_id, token_hash, state) VALUES (p_room, actor, named_hash, 'active');
  ELSIF existing.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('invitation', 'revoked'));
  END IF;

  -- One update per room for each player; inviting again brings it back as new.
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (
    target.id,
    'room_invite',
    p_room::text,
    jsonb_build_object('roomId', p_room, 'invitedBy', actor)::text
  )
  ON CONFLICT (recipient_id, source_kind, source_ref) DO UPDATE SET body = EXCLUDED.body, read_at = NULL
  RETURNING id INTO notif_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('notificationId', notif_id, 'roomId', p_room, 'invitedAccountId', target.id)
  );
END $$;

CREATE OR REPLACE FUNCTION app.join_room(p_actor uuid, p_room uuid, p_token_hash text, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE receipt app.command_receipt; lobby app.room; original_host uuid; profile app.table_profile_revision; slot app.room_slot; chosen bigint;
BEGIN
 IF p_request IS NULL OR p_request='00000000-0000-0000-0000-000000000000'::uuid THEN RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid lobby source request'; END IF;
 IF current_setting('transaction_isolation')<>'read committed' THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='lobby and queue sources require read committed retry'; END IF;
 receipt:=app.begin_account_command(p_actor,p_request,'room_join',coalesce(p_room::text,''),jsonb_build_object('tokenHash',p_token_hash));
 IF receipt.state<>'pending' THEN RETURN receipt.response_payload; END IF;
 SELECT host_id INTO original_host FROM app.room WHERE id=p_room;
 PERFORM id FROM app.account WHERE id IN (p_actor,original_host) ORDER BY id FOR NO KEY UPDATE;
 IF NOT EXISTS(SELECT 1 FROM app.account WHERE id=p_actor AND state='active') OR NOT EXISTS(SELECT 1 FROM app.account WHERE id=original_host AND state='active') THEN
  RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('room','unavailable')); END IF;
 SELECT * INTO lobby FROM app.room WHERE id=p_room FOR NO KEY UPDATE;
 IF EXISTS (
   SELECT 1 FROM app.private_pilot_profile pilot WHERE pilot.profile_id=lobby.profile_id
   AND NOT app.lock_private_pilot_grant(pilot.release_id,p_actor,pilot.commander)
 ) THEN RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('room','unavailable')); END IF;
 IF lobby.id IS NULL OR lobby.state NOT IN ('lobby','countdown') THEN RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('room','unavailable')); END IF;
 IF lobby.host_id<>original_host THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='room host changed before account fence'; END IF;
 SELECT * INTO slot FROM app.room_slot WHERE retired_at IS NULL AND room_id=p_room AND account_id=p_actor AND controller_kind='human';
 IF slot.id IS NOT NULL THEN RETURN app.finish_account_command(receipt.id,true,jsonb_build_object('resourceId',p_room,'slotId',slot.id)); END IF;
 -- A private room admits a delivered link, or the invitation issued to this account by name.
 IF lobby.visibility<>'public' AND NOT EXISTS(SELECT 1 FROM app.invitation WHERE room_id=p_room AND state='active'
   AND (token_hash=p_token_hash OR token_hash=app.named_room_invitation_hash(p_room,p_actor))) THEN
  RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('invitation','unavailable')); END IF;
 SELECT * INTO STRICT profile FROM app.table_profile_revision WHERE id=lobby.profile_id;
 IF profile.admission_qualification_ref IS NULL THEN RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('profile','unqualified')); END IF;
 SELECT * INTO slot FROM app.room_slot WHERE retired_at IS NULL AND room_id=p_room AND controller_kind='human' AND account_id IS NULL ORDER BY seat_index LIMIT 1 FOR NO KEY UPDATE;
 IF slot.id IS NULL THEN
  SELECT min(candidate) INTO chosen FROM (SELECT 0::bigint candidate UNION SELECT seat_index+1 FROM app.room_slot WHERE retired_at IS NULL AND room_id=p_room AND seat_index<profile.seat_capacity-1) candidates
   WHERE candidate<profile.seat_capacity AND NOT EXISTS(SELECT 1 FROM app.room_slot WHERE retired_at IS NULL AND room_id=p_room AND seat_index=candidate);
  IF chosen IS NULL THEN RETURN app.finish_account_command(receipt.id,false,jsonb_build_object('capacity','full')); END IF;
  INSERT INTO app.room_slot(room_id,account_id,seat_index,controller_kind,ready) VALUES(p_room,p_actor,chosen,'human',false) RETURNING * INTO slot;
 ELSE UPDATE app.room_slot SET account_id=p_actor,sponsor_id=NULL,deck_revision_id=NULL,ready=false WHERE id=slot.id;
 END IF;
 UPDATE app.room SET state='lobby',countdown_at=NULL,revision=revision+1 WHERE id=p_room;
 RETURN app.finish_account_command(receipt.id,true,jsonb_build_object('resourceId',p_room,'slotId',slot.id));
END $function$;

REVOKE ALL ON FUNCTION app.named_room_invitation_hash(uuid, uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
