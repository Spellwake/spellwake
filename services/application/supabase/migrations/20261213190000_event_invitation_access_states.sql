CREATE OR REPLACE FUNCTION app.read_event_invitation(p_event_id uuid, p_invite_code text)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
  IF ev.visibility='friends_only' AND NOT is_friend THEN
    RETURN jsonb_build_object('state','friends_only');
  END IF;
  IF ev.visibility='invite_only' AND (ev.invite_code IS NULL OR
      (NOT invited AND p_invite_code IS DISTINCT FROM ev.invite_code)) THEN
    RETURN jsonb_build_object('state','private');
  END IF;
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
END $function$;
