BEGIN;

-- Direct invitations are recipient-scoped. The inbox is a delivery surface,
-- never the grant itself. No invite codes go into notifications.
CREATE TABLE app.event_friend_invite (
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE CASCADE,
  recipient_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  PRIMARY KEY (event_id,recipient_id)
);
ALTER TABLE app.event_friend_invite ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_friend_invite FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_friend_invite FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- Rotate when entering Private, even if the table was initially public.
CREATE FUNCTION app.refresh_event_invites() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF TG_OP='UPDATE' THEN
    IF NEW.visibility IS DISTINCT FROM OLD.visibility AND OLD.countdown_ends_at IS NOT NULL
        AND OLD.state='lobby' THEN
      RAISE EXCEPTION 'Cancel the countdown before changing visibility';
    END IF;
    IF NEW.state <> 'lobby' OR NEW.visibility IS DISTINCT FROM OLD.visibility THEN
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
REVOKE ALL ON FUNCTION app.refresh_event_invites() FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE TRIGGER event_refresh_invites BEFORE INSERT OR UPDATE OF visibility,state ON app.event
  FOR EACH ROW EXECUTE FUNCTION app.refresh_event_invites();
UPDATE app.event SET invite_code=replace(gen_random_uuid()::text,'-','')
  WHERE visibility='invite_only' AND state='lobby' AND invite_code IS NULL;

-- Preview only the fields needed for a join confirmation. The existing
-- join_event_lobby command still checks seats, funds, format and visibility.
CREATE FUNCTION app.read_event_invitation(p_event_id uuid,p_invite_code text)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  is_friend boolean;
  invited boolean;
  seats integer;
BEGIN
  IF actor IS NULL THEN RETURN NULL; END IF;
  SELECT * INTO ev FROM app.event WHERE id=p_event_id AND origin='player';
  IF NOT FOUND OR ev.host_account_id IS NULL THEN RETURN NULL; END IF;
  IF actor=ev.host_account_id OR app.is_event_participant(ev.id) THEN
    RETURN jsonb_build_object('state','seated',
      'visibility',ev.visibility,
      'inviteCode', CASE WHEN actor=ev.host_account_id AND ev.visibility='invite_only'
        AND ev.state='lobby' THEN ev.invite_code END,
      'invited',CASE WHEN actor=ev.host_account_id THEN coalesce((
        SELECT jsonb_agg(recipient_id ORDER BY recipient_id)
        FROM app.event_friend_invite WHERE event_id=ev.id),'[]'::jsonb) ELSE '[]'::jsonb END);
  END IF;
  IF ev.state<>'lobby' OR ev.countdown_ends_at IS NOT NULL
      OR ev.lobby_expires_at<=statement_timestamp()
      OR EXISTS (SELECT FROM app.block WHERE (blocker_id=actor AND blocked_id=ev.host_account_id)
        OR (blocker_id=ev.host_account_id AND blocked_id=actor)) THEN RETURN NULL; END IF;
  SELECT EXISTS(SELECT FROM app.friendship WHERE account_low_id=least(actor,ev.host_account_id)
    AND account_high_id=greatest(actor,ev.host_account_id) AND state='accepted') INTO is_friend;
  SELECT is_friend AND EXISTS(SELECT FROM app.event_friend_invite
    WHERE event_id=ev.id AND recipient_id=actor) INTO invited;
  IF ev.visibility='friends_only' AND NOT is_friend THEN RETURN NULL; END IF;
  IF ev.visibility='invite_only' AND (ev.invite_code IS NULL OR
      (NOT invited AND p_invite_code IS DISTINCT FROM ev.invite_code)) THEN RETURN NULL; END IF;
  SELECT count(*) INTO seats FROM app.event_participant WHERE event_id=ev.id AND NOT dropped;
  IF seats>=ev.target_seats THEN RETURN jsonb_build_object('state','full'); END IF;
  RETURN jsonb_build_object('state','available',
    'inviteCode', CASE WHEN ev.visibility='invite_only' AND NOT invited THEN ev.invite_code END,
    'event',jsonb_build_object(
      'id',ev.id,'title',ev.title,'origin',ev.origin,'state',ev.state,'visibility',ev.visibility,
      'play_mode',ev.play_mode,'card_source',ev.card_source,'format_id',ev.format_id,
      'tournament_structure',ev.tournament_structure,'target_seats',ev.target_seats,
      'filled_seats',seats,'total_rounds',ev.total_rounds,'limited_ownership',ev.limited_ownership,
      'required_sealed_product_id',ev.required_sealed_product_id,'required_product_qty',ev.required_product_qty,
      'pack_mix_label',ev.pack_mix_label,'entry_product_unit_coins',ev.entry_product_unit_coins,
      'prize_fee_per_player_coins',ev.prize_fee_per_player_coins,'host_extra_fee_coins',ev.host_extra_fee_coins,
      'system_entry_coins',ev.system_entry_coins,'system_burn_coins',ev.system_burn_coins,
      'commander_bracket',ev.commander_bracket,'pack_funding_mode',ev.pack_funding_mode));
END $$;

CREATE FUNCTION app.invite_event_friend(p_event_id uuid,p_recipient_id uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
BEGIN
  IF actor IS NULL OR actor=p_recipient_id THEN RETURN false; END IF;
  SELECT * INTO ev FROM app.event WHERE id=p_event_id AND origin='player'
    AND state='lobby' AND host_account_id=actor FOR UPDATE;
  IF NOT FOUND OR ev.countdown_ends_at IS NOT NULL OR ev.lobby_expires_at<=clock_timestamp()
    OR NOT EXISTS (SELECT FROM app.account WHERE id=p_recipient_id AND state='active')
    OR NOT EXISTS (SELECT FROM app.friendship WHERE state='accepted'
      AND account_low_id=least(actor,p_recipient_id) AND account_high_id=greatest(actor,p_recipient_id))
    OR EXISTS (SELECT FROM app.block WHERE (blocker_id=actor AND blocked_id=p_recipient_id)
      OR (blocker_id=p_recipient_id AND blocked_id=actor))
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id=ev.id AND account_id=p_recipient_id)
    OR (SELECT count(*) FROM app.event_participant WHERE event_id=ev.id AND NOT dropped)>=ev.target_seats
  THEN RETURN false; END IF;
  INSERT INTO app.event_friend_invite(event_id,recipient_id) VALUES (ev.id,p_recipient_id)
    ON CONFLICT DO NOTHING;
  IF FOUND THEN
    INSERT INTO app.notification(recipient_id,source_kind,source_ref,body)
    VALUES (p_recipient_id,'event_invite',ev.id::text,
      jsonb_build_object('eventId',ev.id,'invitedBy',actor)::text)
    ON CONFLICT (recipient_id,source_kind,source_ref)
      DO UPDATE SET body=excluded.body,read_at=NULL,created_at=clock_timestamp();
  END IF;
  RETURN true;
END $$;
REVOKE ALL ON FUNCTION app.read_event_invitation(uuid,text),app.invite_event_friend(uuid,uuid)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_event_invitation(uuid,text),app.invite_event_friend(uuid,uuid)
  TO authenticated;

-- Keep admission atomic with the existing event lock, fees, seat and inventory
-- checks. A named invitation never needs to disclose the host's shareable link.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.join_event_lobby(uuid,text,uuid,smallint,uuid,text)'::regprocedure);
  access_marker text := '-- Enforce event visibility access control.';
  team_marker text := 'IF clean_team IS NULL AND ev.origin = ''system_scheduled'' THEN';
BEGIN
  IF position(access_marker in source)=0 OR position(team_marker in source)=0 THEN
    RAISE EXCEPTION 'Unexpected join_event_lobby definition';
  END IF;
  source := replace(source,access_marker,$access$
  IF ev.origin='player' THEN
    IF ev.countdown_ends_at IS NOT NULL OR EXISTS (
      SELECT FROM app.block WHERE (blocker_id=actor AND blocked_id=ev.host_account_id)
        OR (blocker_id=ev.host_account_id AND blocked_id=actor)
    ) THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Table unavailable.'));
    END IF;
    IF ev.visibility='invite_only' AND EXISTS (
      SELECT FROM app.event_friend_invite i
      JOIN app.friendship f ON f.account_low_id=least(actor,ev.host_account_id)
        AND f.account_high_id=greatest(actor,ev.host_account_id) AND f.state='accepted'
      WHERE i.event_id=ev.id AND i.recipient_id=actor
    ) THEN
      p_invite_code := ev.invite_code;
    END IF;
    IF p_deck_revision_id IS NOT NULL AND (ev.card_source<>'constructed' OR NOT EXISTS (
      SELECT FROM app.deck d JOIN app.deck_revision r ON r.deck_id=d.id
      WHERE r.id=p_deck_revision_id AND d.account_id=actor AND r.sealed_at IS NOT NULL
        AND d.mode=ev.play_mode AND (ev.format_id IS NULL OR d.format_id=ev.format_id)
    )) THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Choose an eligible deck.'));
    END IF;
  END IF;
  $access$ || access_marker);
  -- Invites do not prescribe a team. Use the same team keys as the lobby and
  -- assign the first open team, respecting explicit choices and scheduled play.
  EXECUTE replace(source,team_marker,$teams$
    IF clean_team IS NULL AND ev.origin='player' THEN
      SELECT 'team_' || chr(97+n) INTO clean_team
      FROM generate_series(0,ceil(ev.target_seats::numeric/team_cap)::int-1) AS n
      WHERE (SELECT count(*) FROM app.event_participant ep
        WHERE ep.event_id=ev.id AND ep.team_ref='team_' || chr(97+n)) < team_cap
      ORDER BY n LIMIT 1;
    END IF;
    $teams$ || team_marker);
END $migration$;

-- Close the race between a player choosing a replacement and the host's
-- countdown. Preserve the existing clear-deck path that cancels readiness.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.select_event_deck(uuid,uuid)'::regprocedure);
  marker text := 'IF ev.card_source <> ''constructed'' THEN';
BEGIN
  IF position(marker in source)=0 THEN RAISE EXCEPTION 'Unexpected select_event_deck definition'; END IF;
  EXECUTE replace(source,marker,$guard$
  IF ev.countdown_ends_at IS NOT NULL AND p_deck_revision_id IS NOT NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Countdown in progress.'));
  END IF;
  $guard$ || marker);
END $migration$;
NOTIFY pgrst,'reload schema';
COMMIT;
