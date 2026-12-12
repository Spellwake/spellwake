BEGIN;
-- A loan is a grant for one participant and one sealed revision. Keep the
-- host's other decks private throughout selection, room setup and admission.
CREATE FUNCTION app.has_room_deck_loan(room_id uuid, borrower uuid, revision_id uuid)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT FROM app.room r
    JOIN app.event_participant p ON p.event_id=r.launch_event_id AND p.account_id=borrower
    JOIN app.event_lent_deck l ON l.event_id=p.event_id AND l.participant_id=p.id
    WHERE r.id=room_id AND r.mode='open' AND NOT r.competitive
      AND NOT p.dropped AND p.controller_kind='human' AND p.deck_revision_id=revision_id
      AND l.host_account_id=r.host_id AND l.deck_revision_id=revision_id
  )
$$;
REVOKE ALL ON FUNCTION app.has_room_deck_loan(uuid,uuid,uuid) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

DO $migration$
DECLARE
  src text;
  marker text;
BEGIN
  src := pg_get_functiondef('app.guard_event_participant_integrity()'::regprocedure);
  marker := 'AND NOT (coalesce(ev_share_host_decks, false) AND deck_owner = ev_host_account_id)';
  IF position(marker IN src)=0 THEN RAISE EXCEPTION 'Unknown event deck ownership guard'; END IF;
  EXECUTE replace(src,marker,marker || $loan$
       AND NOT EXISTS (
         SELECT FROM app.event_lent_deck l WHERE ev_play_mode='open'
           AND l.event_id=NEW.event_id AND l.participant_id=NEW.id
           AND l.host_account_id=ev_host_account_id AND l.host_account_id=deck_owner
           AND l.deck_revision_id=NEW.deck_revision_id
       )$loan$);

  src := pg_get_functiondef('app.room_seat_can_use_deck(uuid,uuid,uuid,text)'::regprocedure);
  marker := 'AND lobby.share_host_decks';
  IF position(marker IN src)=0 THEN RAISE EXCEPTION 'Unknown room loan guard'; END IF;
  EXECUTE replace(src,marker,'AND (lobby.share_host_decks OR (p_controller_kind=''human'' AND app.has_room_deck_loan(lobby.id,p_actor,rev.id)))');

  src := pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure);
  marker := 'AND source_match.share_host_decks AND library.account_id = source_match.host_id';
  IF position(marker IN src)=0 THEN RAISE EXCEPTION 'Unknown match loan guard'; END IF;
  EXECUTE replace(src,marker,$loan$AND (source_match.share_host_decks OR
                  (seat.controller_kind='human' AND app.has_room_deck_loan(source_match.room_id,seat.account_id,revision.id)))
                AND library.account_id = source_match.host_id$loan$);

  -- Stop uses the same atomic personal transition as Unready. Its existing
  -- strict wire contract returns only the event and countdown fields.
  src := pg_get_functiondef('app.trigger_event_countdown(uuid,boolean)'::regprocedure);
  marker := 'RETURN app.set_event_ready(ev.id,false);';
  IF position(marker IN src)=0 THEN RAISE EXCEPTION 'Unknown countdown cancellation'; END IF;
  EXECUTE replace(src,marker,$stop$RETURN app.set_event_ready(ev.id,false) #- '{data,isReady}';$stop$);
END $migration$;
COMMIT;
