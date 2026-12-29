-- Isolated local database only. The test identity and all fixtures roll back.
BEGIN;
CREATE OR REPLACE FUNCTION app.current_account_id() RETURNS uuid LANGUAGE sql STABLE SECURITY DEFINER SET search_path=''
 AS $$ SELECT current_setting('test.pool_actor')::uuid $$;
DO $test$
DECLARE
 actor uuid:=gen_random_uuid(); subject uuid:=gen_random_uuid();
 oldset uuid; newset uuid; card uuid; other uuid; pool uuid;
 cfg jsonb := '{"sets":["swpx","swpy"],"from":"","until":"2015-12-31","bans":[],"allow":[],"rarities":["common"],"noUB":true,"noCommander":true}';
 res jsonb; params jsonb; evt uuid; lib uuid; rev uuid;
BEGIN
 PERFORM set_config('test.pool_actor',actor::text,true);
 INSERT INTO auth.users(id) VALUES(subject);
 INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
 VALUES(actor,subject,'pooltestuser','email_code',now(),'active');
 INSERT INTO app.card_set(external_set_ref,name,code,set_type,released_at) VALUES
 ('pool-test-x','Old set','SWPX','expansion','2013-01-01') RETURNING id INTO oldset;
 INSERT INTO app.card_set(external_set_ref,name,code,set_type,released_at) VALUES
 ('pool-test-y','New set','SWPY','expansion','2024-01-01') RETURNING id INTO newset;
 INSERT INTO app.card_definition(oracle_ref,name) VALUES('pool-test-card','Pool Test One') RETURNING id INTO card;
 INSERT INTO app.card_definition(oracle_ref,name) VALUES('pool-test-second','Pool Test Two') RETURNING id INTO other;
 INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,is_universes_beyond) VALUES
 (card,oldset,'pool-print-a','common','nonfoil',false),
 (card,newset,'pool-print-b','rare','nonfoil',true),
 (other,oldset,'pool-print-c','rare','nonfoil',false),
 (other,newset,'pool-print-d','common','nonfoil',false);
 cfg:=cfg||jsonb_build_object('baseFormatId',(SELECT id FROM app.format WHERE key='premodern' LIMIT 1),'basicLands',false);
 res:=app.card_pools(jsonb_build_object('action','save','name','Historic commons','rules',cfg));
 pool:=(res#>>'{data,id}')::uuid;
 IF pool IS NULL OR (res#>>'{data,count}')::int<>1 OR NOT EXISTS(SELECT FROM app.card_pool_member WHERE revision_id=pool AND definition_id=card) THEN RAISE EXCEPTION 'wrong pool %',res; END IF;
 IF app.card_pools(jsonb_build_object('action','read','id',lower(res#>>'{data,code}')))#>>'{data,id}' IS DISTINCT FROM pool::text THEN RAISE EXCEPTION 'share code lookup %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg||'{"sets":["notaset"]}'));
 IF res->>'status'<>'fail' THEN RAISE EXCEPTION 'unknown set accepted'; END IF;
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg||'{"allow":["Pool Test Two"],"bans":["Pool Test One","Pool Test Two"]}'));
 IF res#>>'{data,count}' IS DISTINCT FROM '0' THEN RAISE EXCEPTION 'ban precedence %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','outside','id',pool,'cards',jsonb_build_array(card,other)));
 IF res#>'{data,outside}' IS DISTINCT FROM jsonb_build_array(other) THEN RAISE EXCEPTION 'wrong violations %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','browse','id',pool,'query','One','offset',0));
 IF res#>'{data,names}' IS DISTINCT FROM '["Pool Test One"]'::jsonb THEN RAISE EXCEPTION 'browse %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg||'{"sets":["SWPY"],"until":"","rarities":[]}'));
 IF res#>>'{data,count}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'crossover exclusion %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','search','id',pool,'query','Pool Test'));
 IF res->>'status'<>'success' OR jsonb_array_length(res#>'{data,items}')<>1 THEN RAISE EXCEPTION 'wrong search %',res; END IF;
 params:=jsonb_build_object('title','Pool test','cardPoolId',pool,'playMode','open','cardSource','constructed','tournamentStructure','swiss','targetSeats',8,'totalRounds',3,
 'tableProfileRevisionId',(SELECT id FROM app.table_profile_revision WHERE key='duel_1v1' LIMIT 1),
 'formatId',(SELECT id FROM app.format WHERE key='premodern' LIMIT 1));
 res:=app.create_event_lobby(params||'{"playMode":"collection"}');
 IF res->>'status'<>'fail' THEN RAISE EXCEPTION 'collection accepted pool %',res; END IF;
 res:=app.create_event_lobby(params||jsonb_build_object('formatId',(SELECT id FROM app.format WHERE key='pauper' LIMIT 1)));
 IF res->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'wrong base accepted %',res; END IF;
 res:=app.execute_event_write(gen_random_uuid(),'create_event_lobby',jsonb_build_object('p_params',params));
 evt:=(res#>>'{data,eventId}')::uuid;
 IF NOT EXISTS(SELECT FROM app.event WHERE id=evt AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'event %',res; END IF;
 INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,dice_id)
 VALUES(actor,'account','open',(params->>'formatId')::uuid,'Pool test',
 (SELECT id FROM app.cosmetic WHERE kind='back' LIMIT 1),(SELECT id FROM app.cosmetic WHERE kind='dice' LIMIT 1)) RETURNING id INTO lib;
 INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(lib,1,now()) RETURNING id INTO rev;
 INSERT INTO app.deck_entry(revision_id,definition_id,section,quantity) VALUES(rev,card,'main',1),(rev,other,'considering',1);
 IF NOT app.pool_accepts(pool,rev) THEN RAISE EXCEPTION 'scratchpad counted'; END IF;
 INSERT INTO app.deck_entry(revision_id,definition_id,section,quantity) VALUES(rev,other,'sideboard',1);
 IF app.pool_accepts(pool,rev) THEN RAISE EXCEPTION 'sideboard bypass'; END IF;
 BEGIN
   UPDATE app.event_participant SET deck_revision_id=rev WHERE event_id=evt;
   RAISE EXCEPTION 'seat bypass';
 EXCEPTION WHEN check_violation THEN
   IF SQLERRM <> 'Deck contains cards outside this format' THEN RAISE; END IF;
 END;
 res:=app.read_tables_directory('open',NULL,50);
 IF NOT (res#>'{data,events}' @> jsonb_build_array(jsonb_build_object('card_pool_revision_id',pool,'card_pool_name','Historic commons'))) THEN RAISE EXCEPTION 'directory %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','check','id',pool));
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'deck check %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','save','name','Updated format','rules',cfg,'replaceId',pool));
 IF res->>'status' IS DISTINCT FROM 'success' OR res#>>'{data,id}'=pool::text OR NOT EXISTS(SELECT FROM app.event WHERE id=evt AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'revision %',res; END IF;
 PERFORM app.card_pools(jsonb_build_object('action','archive','id',res#>>'{data,id}'));
 IF app.card_pools('{"action":"list"}')#>'{data,pools}' <> '[]' OR app.card_pools(jsonb_build_object('action','read','id',pool))->>'status'<>'success' THEN RAISE EXCEPTION 'archive broke snapshot'; END IF;
 INSERT INTO app.card_definition(oracle_ref,name) VALUES('pool-test-basic','Plains') RETURNING id INTO card;
 INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,is_universes_beyond)
 VALUES(card,newset,'pool-print-basic','rare','nonfoil',false);
 cfg:=cfg||'{"basicLands":true,"sets":["SWPX"]}';
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg));
 IF res#>>'{data,count}' IS DISTINCT FROM '2' THEN RAISE EXCEPTION 'basic land missing %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg||'{"bans":["Plains"]}'));
 IF res#>>'{data,count}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'basic land ban ignored %',res; END IF;
END $test$;
ROLLBACK;
