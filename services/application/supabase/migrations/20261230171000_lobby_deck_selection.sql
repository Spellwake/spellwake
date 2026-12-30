BEGIN;

-- Keep the old RPC signature for existing clients. Joining reserves only a
-- seat. The existing select_event_deck command is the sole human choice.
DO $patch$
DECLARE src text; start_at integer; stop_at integer;
BEGIN
 src:=pg_get_functiondef('app.join_event_lobby(uuid,text,uuid,smallint,uuid,text,jsonb)'::regprocedure);
 start_at:=strpos(src,'-- Scheduled Collection Play eligibility:');
 stop_at:=strpos(src,'SELECT * INTO STRICT prof FROM app.table_profile_revision');
 IF start_at=0 OR stop_at<=start_at THEN RAISE EXCEPTION 'unexpected admission definition'; END IF;
 src:=left(src,start_at-1)||substr(src,stop_at);
 src:=replace(src,'BEGIN'||chr(10)||'  IF actor IS NOT NULL','BEGIN'||chr(10)||'  p_deck_revision_id := NULL;'||chr(10)||'  IF actor IS NOT NULL');
 IF strpos(src,'p_deck_revision_id := NULL;')=0 THEN RAISE EXCEPTION 'admission entry changed'; END IF;
 EXECUTE src;
 src:=pg_get_functiondef('app.select_event_deck(uuid,uuid)'::regprocedure);
 src:=replace(src,'is_ready = CASE WHEN p_deck_revision_id IS NULL THEN false ELSE is_ready END',
  'is_ready = is_ready AND deck_revision_id IS NOT DISTINCT FROM p_deck_revision_id');
 IF strpos(src,'is_ready = is_ready AND')=0 THEN RAISE EXCEPTION 'deck change shape'; END IF;
 EXECUTE src;

 -- Player tournaments also go through lobby_readiness_issue on launch.
 -- Scheduled events perform the same human check before releasing unready seats.
 src:=pg_get_functiondef('app.set_event_ready(uuid,boolean)'::regprocedure);
 src:=replace(src,'ELSIF app.lobby_deck_checks_apply(ev) THEN','ELSE');
 IF strpos(src,'ELSIF app.lobby_deck_checks_apply')>0 THEN RAISE EXCEPTION 'readiness shape'; END IF;
 EXECUTE src;
 src:=pg_get_functiondef('app.lobby_deck_issue(app.event,uuid)'::regprocedure);
 src:=replace(src,'  SELECT key = ''commander'' INTO commander', $body$
  IF ev.origin='system_scheduled' AND ev.play_mode='collection' AND ev.commander_bracket IS NOT NULL AND NOT EXISTS (
    SELECT FROM app.deck_bracket_assessment a JOIN app.deck_revision r ON r.id=a.deck_revision_id
    JOIN app.deck d ON d.id=r.deck_id AND d.account_id=a.owner_account_id
    WHERE a.deck_revision_id=revision AND a.assessed_bracket=ev.commander_bracket
  ) THEN RETURN format('Select a deck assessed in Commander Bracket %s.',ev.commander_bracket); END IF;
  SELECT key = 'commander' INTO commander$body$);
 IF strpos(src,'deck_bracket_assessment')=0 THEN RAISE EXCEPTION 'bracket check shape'; END IF;
 EXECUTE src;
 src:=pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure);
 src:=replace(src,'kicked_unready := app.kick_unready_event_participants(', $body$
        UPDATE app.event_participant ep SET is_ready=false FROM app.event e
        WHERE e.id=occ.unified_event_id AND ep.event_id=e.id AND e.card_source='constructed'
          AND ep.controller_kind='human' AND NOT ep.dropped AND ep.is_ready
          AND app.lobby_deck_issue(e,ep.deck_revision_id) IS NOT NULL;
        kicked_unready := app.kick_unready_event_participants($body$);
 IF strpos(src,'app.lobby_deck_issue(e,ep.deck_revision_id)')=0 THEN RAISE EXCEPTION 'schedule shape'; END IF;
 EXECUTE src;
END $patch$;

CREATE OR REPLACE FUNCTION app.lobby_deck_checks_apply(ev app.event)
 RETURNS boolean LANGUAGE sql IMMUTABLE SET search_path='' AS $$
 SELECT ev.origin='player' AND ev.state='lobby' AND ev.play_mode IN ('open','collection')
    AND ev.card_source='constructed'
$$;

-- Project the pinned title through already authorized reads. Do not require
-- a new PostgREST column in a client deployed ahead of this migration.
DO $patch$
DECLARE src text; f regprocedure;
BEGIN
 src:=pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
 src:=replace(src,'''hostUsername'', (SELECT a.username', $body$
      'card_pool_revision_id', ev.card_pool_revision_id,
      'card_pool_name', (SELECT name FROM app.card_pool_revision WHERE id=ev.card_pool_revision_id),
      'hostUsername', (SELECT a.username$body$);
 IF strpos(src,'card_pool_name')=0 THEN RAISE EXCEPTION 'event handles projection'; END IF;
 EXECUTE src;
 FOREACH f IN ARRAY ARRAY['app.read_match_metadata(uuid)'::regprocedure,'app.read_my_matches(uuid,integer)'::regprocedure] LOOP
   src:=replace(pg_get_functiondef(f),$body$'formatId', m.format_id,$body$,
     $body$'formatId', m.format_id) || coalesce((
       SELECT jsonb_build_object('customFormatName',p.name)
       FROM app.event e JOIN app.card_pool_revision p ON p.id=e.card_pool_revision_id
       WHERE e.id=coalesce(m.event_id,(SELECT r.launch_event_id FROM app.room r WHERE r.id=m.room_id))
     ),'{}'::jsonb) || jsonb_build_object($body$);
   IF strpos(src,'customFormatName')=0 THEN RAISE EXCEPTION 'match projection %',f; END IF;
   EXECUTE src;
 END LOOP;
END $patch$;
COMMIT;
