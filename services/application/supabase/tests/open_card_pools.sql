-- Isolated local database only. The test identity and all fixtures roll back.
BEGIN;
CREATE OR REPLACE FUNCTION app.current_account_id() RETURNS uuid LANGUAGE sql STABLE SECURITY DEFINER SET search_path=''
 AS $$ SELECT current_setting('test.pool_actor')::uuid $$;
CREATE OR REPLACE FUNCTION app.lock_session_account(p_subject uuid,p_session uuid) RETURNS app.account LANGUAGE sql AS $$ SELECT * FROM app.account WHERE auth_subject=p_subject $$;
CREATE OR REPLACE FUNCTION app.has_cosmetic(p_actor uuid,p_cosmetic uuid,p_kind text) RETURNS boolean LANGUAGE sql AS $$ SELECT true $$;
DO $test$
DECLARE
 friend_deck uuid; shared_code text; updated uuid; deck_id uuid; held jsonb; friend uuid:=gen_random_uuid(); friend_subject uuid:=gen_random_uuid();
 actor uuid:=gen_random_uuid(); subject uuid:=gen_random_uuid();
 legality_id uuid; origin_kind text; seat uuid; legalrev uuid; oldset uuid; newset uuid; card uuid; other uuid; pool uuid;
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
 BEGIN
 -- Known bans apply before ranking or counting. An exception
 -- in the custom rules cannot re-enable a card banned by the base format.
 INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
 VALUES('test-pool-legality',now(),now()) RETURNING id INTO legality_id;
 INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
 VALUES(other,(cfg->>'baseFormatId')::uuid,legality_id,'banned'),
       (card,(cfg->>'baseFormatId')::uuid,legality_id,'restricted');
 res:=app.card_pools(jsonb_build_object('action','preview','rules',cfg||'{"allow":["Pool Test Two"]}'));
 IF res#>>'{data,count}' IS DISTINCT FROM '1' THEN RAISE EXCEPTION 'base ban ignored %',res; END IF;
 RAISE SQLSTATE 'ZX004';
 EXCEPTION WHEN SQLSTATE 'ZX004' THEN NULL;
 END;
 IF app.card_pools(jsonb_build_object('action','save','name','Baseless','rules',cfg-'baseFormatId'))->>'status'<>'fail' THEN RAISE EXCEPTION 'missing base'; END IF;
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
 -- Exercise a cached plan with more printings than definitions. Count helper
 -- calls instead of relying on machine-specific timing thresholds.
 BEGIN
   SET LOCAL plan_cache_mode = force_generic_plan;
   SET LOCAL track_functions = 'all';
   INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish,flavor_name)
   SELECT card,oldset,'pool-repeat-'||i,'common','nonfoil','Pool Alias %_ '||i
   FROM generate_series(1,128) i;
   WITH excluded AS (
     INSERT INTO app.card_set(external_set_ref,name,code,set_type,released_at)
     VALUES('pool-test-tokens','Pool Test Tokens','SWPZ','expansion','2013-01-01') RETURNING id
   ), extra AS (
     INSERT INTO app.card_definition(oracle_ref,name)
     VALUES('pool-test-excluded','Pool Test Excluded') RETURNING id
   )
   INSERT INTO app.printing(definition_id,set_id,external_printing_ref,rarity,finish)
   SELECT extra.id,excluded.id,'pool-excluded','common','nonfoil' FROM extra,excluded;
   res:=app.card_pools(jsonb_build_object('action','save','name','Overrides','rules',
     cfg||'{"allow":[" pool test one ","POOL TEST TWO","Pool Test Excluded"],"sets":["SWPX","swpx","SWPY"]}'));
   IF res#>>'{data,count}' IS DISTINCT FROM '2' OR
      (SELECT count(*) FROM app.card_pool_member WHERE revision_id=(res#>>'{data,id}')::uuid)<>2
   THEN RAISE EXCEPTION 'duplicate printing or override %',res; END IF;
   res:=app.card_pools(jsonb_build_object('action','search','id',pool,'query','alias %_ 128'));
   IF jsonb_array_length(res#>'{data,items}') IS DISTINCT FROM 1 OR
      res#>>'{data,items,0,flavorName}' IS DISTINCT FROM 'Pool Alias %_ 128'
   THEN RAISE EXCEPTION 'literal alias search %',res; END IF;
   res:=app.card_pools(jsonb_build_object('action','search','id',pool,'query','pool test'));
   IF jsonb_array_length(res#>'{data,items}') IS DISTINCT FROM 1 OR
      res#>>'{data,items,0,definitionId}' IS DISTINCT FROM card::text
   THEN RAISE EXCEPTION 'search membership or deduplication %',res; END IF;
   IF EXISTS (SELECT FROM pg_stat_xact_user_functions
              WHERE funcid='app.is_unlimited_basic_land_printing(uuid)'::regprocedure AND calls>=128)
   THEN RAISE EXCEPTION 'pool search repeated printing lookups'; END IF;
   RAISE SQLSTATE 'ZX005';
 EXCEPTION WHEN SQLSTATE 'ZX005' THEN NULL;
 END;
 -- Fixture authentication and entitlements are scoped to this transaction.
 INSERT INTO app.profile(account_id,default_back_id,default_dice_id)
 VALUES(actor,(SELECT id FROM app.cosmetic WHERE kind='back' LIMIT 1),(SELECT id FROM app.cosmetic WHERE kind='dice' LIMIT 1));
 res:=app.create_deck(actor,'Format test','collection',pool,gen_random_uuid());
 IF res->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'custom collection deck %',res; END IF;
 res:=app.create_deck(actor,'Format test','open',pool,gen_random_uuid());
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'custom deck %',res; END IF;
 deck_id:=(res#>>'{data,resourceId}')::uuid;
 res:=app.read_my_deck(deck_id);
 IF res#>>'{data,deck,cardPool,id}' IS DISTINCT FROM pool::text OR res#>>'{data,deck,format,id}' IS DISTINCT FROM cfg->>'baseFormatId'
 THEN RAISE EXCEPTION 'deck roundtrip %',res; END IF;
 held:=jsonb_build_object('name','Format test','mode','open','formatId',pool,'appearance',res#>'{data,deck,appearance}');
 res:=app.duplicate_deck_command(subject,gen_random_uuid(),gen_random_uuid(),deck_id,'Second copy');
 IF res->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS(SELECT FROM app.deck WHERE name='Second copy' AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'duplicate %',res; END IF;
 res:=app.change_deck_settings_command(subject,gen_random_uuid(),gen_random_uuid(),deck_id,held,held||jsonb_build_object('formatId',cfg->>'baseFormatId'));
 IF res->>'status' IS DISTINCT FROM 'success' OR EXISTS(SELECT FROM app.deck WHERE id=deck_id AND card_pool_revision_id IS NOT NULL) THEN RAISE EXCEPTION 'clear pool %',res; END IF;
 res:=app.change_deck_settings_command(subject,gen_random_uuid(),gen_random_uuid(),deck_id,held,held);
 IF res->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'stale assignment %',res; END IF;
 res:=app.change_deck_settings_command(subject,gen_random_uuid(),gen_random_uuid(),deck_id,held||jsonb_build_object('formatId',cfg->>'baseFormatId'),held);
 IF res->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS(SELECT FROM app.deck WHERE id=deck_id AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'set pool %',res; END IF;
 res:=app.import_deck(actor,'Imported format','open',pool,
   jsonb_build_array(jsonb_build_object('definitionId',card,'printingId',NULL,'section','main','quantity','1')),gen_random_uuid());
 IF res->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS(SELECT FROM app.deck WHERE name='Imported format' AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'import %',res; END IF;
 res:=app.read_my_deck_library(NULL,100);
 IF NOT (res#>'{data,items}' @> jsonb_build_array(jsonb_build_object('id',deck_id,'cardPool',jsonb_build_object('id',pool)))) THEN RAISE EXCEPTION 'library %',res; END IF;
 INSERT INTO auth.users(id) VALUES(friend_subject);
 INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
 VALUES(friend,friend_subject,'poolfriend','email_code',now(),'active');
 PERFORM set_config('test.pool_actor',friend::text,true);
 PERFORM app.card_pools(jsonb_build_object('action','remember','id',pool));
 PERFORM app.card_pools(jsonb_build_object('action','remember','id',pool));
 res:=app.card_pools('{"action":"list"}');
 IF res#>>'{data,pools,0,owned}' IS DISTINCT FROM 'false' OR jsonb_array_length(res#>'{data,pools}')<>1 THEN RAISE EXCEPTION 'shared membership %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','save','replaceId',pool,'name','No edit','rules',cfg));
 IF res->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'shared edit %',res; END IF;
 INSERT INTO app.profile(account_id,default_back_id,default_dice_id)
 VALUES(friend,(SELECT id FROM app.cosmetic WHERE kind='back' LIMIT 1),(SELECT id FROM app.cosmetic WHERE kind='dice' LIMIT 1));
 friend_deck:=(app.create_deck(friend,'Linked deck','open',pool,gen_random_uuid())#>>'{data,resourceId}')::uuid;
 PERFORM app.card_pools(jsonb_build_object('action','archive','id',pool));
 IF app.card_pools('{"action":"list"}')#>'{data,pools}' IS DISTINCT FROM '[]'::jsonb OR EXISTS(SELECT FROM app.card_pool_revision WHERE id=pool AND archived) OR app.read_my_deck(friend_deck)#>>'{data,deck,cardPool,id}' IS DISTINCT FROM pool::text THEN RAISE EXCEPTION 'shared removal'; END IF;
 PERFORM set_config('test.pool_actor',actor::text,true);
 params:=jsonb_build_object('title','Pool test','cardPoolId',pool,'playMode','open','cardSource','constructed','tournamentStructure','swiss','targetSeats',8,'totalRounds',3,
 'tableProfileRevisionId',(SELECT id FROM app.table_profile_revision WHERE key='duel_1v1' LIMIT 1),
 'formatId',(SELECT id FROM app.format WHERE key='premodern' LIMIT 1));
 -- A stale host dialog cannot create a new table after unlinking.
 PERFORM set_config('test.pool_actor',friend::text,true);
 IF app.create_event_lobby(params)#>>'{data,pool}' IS DISTINCT FROM 'Select an available Open Play format.'
 THEN RAISE EXCEPTION 'unlinked hosting not rejected'; END IF;
 BEGIN
   PERFORM app.card_pools(jsonb_build_object('action','remember','id',pool));
   res:=app.create_event_lobby(params);
   IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'linked hosting failed'; END IF;
   PERFORM app.card_pools(jsonb_build_object('action','archive','id',pool));
   IF NOT EXISTS (SELECT FROM app.event WHERE id=(res#>>'{data,eventId}')::uuid AND card_pool_revision_id=pool)
   THEN RAISE EXCEPTION 'unlink broke hosted event'; END IF;
   RAISE SQLSTATE 'ZX005';
 EXCEPTION WHEN SQLSTATE 'ZX005' THEN NULL;
 END;
 PERFORM set_config('test.pool_actor',actor::text,true);
 BEGIN
   PERFORM app.card_pools(jsonb_build_object('action','archive','id',pool));
   IF app.create_event_lobby(params)#>>'{data,pool}' IS DISTINCT FROM 'Select an available Open Play format.'
   THEN RAISE EXCEPTION 'retired hosting not rejected'; END IF;
   RAISE SQLSTATE 'ZX006';
 EXCEPTION WHEN SQLSTATE 'ZX006' THEN NULL;
 END;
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
 -- Check both Collection paths against the same lobby before the Open Play join.
 FOREACH origin_kind IN ARRAY ARRAY['player','system_scheduled'] LOOP
   BEGIN
     UPDATE app.event SET play_mode='collection',card_pool_revision_id=NULL,
       origin=origin_kind,host_account_id=CASE WHEN origin_kind='player' THEN actor END,
       share_host_decks=false,allow_ai_bots=false,commander_bracket=3 WHERE id=evt;
     PERFORM set_config('test.pool_actor',friend::text,true);
     res:=app.join_event_lobby(evt);
     IF res->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
       SELECT FROM app.event_participant WHERE event_id=evt AND account_id=friend AND deck_revision_id IS NULL
     ) THEN RAISE EXCEPTION 'collection seat % %',origin_kind,res; END IF;
     IF app.set_event_ready(evt,true)->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'collection ready without deck'; END IF;
     RAISE SQLSTATE 'ZX002';
   EXCEPTION WHEN SQLSTATE 'ZX002' THEN NULL;
   END;
 END LOOP;
 -- The guest has no decks. A stale client offering a deck must not select one.
 PERFORM set_config('test.pool_actor',friend::text,true);
 res:=app.read_event_invitation(evt,NULL);
 IF res#>>'{event,card_pool_name}' IS DISTINCT FROM 'Historic commons' OR res#>>'{event,card_pool_revision_id}' IS DISTINCT FROM pool::text THEN RAISE EXCEPTION 'invitation %',res; END IF;
 IF (SELECT app.lobby_bot_ready(e,NULL) FROM app.event e WHERE e.id=evt) THEN RAISE EXCEPTION 'no eligible bot deck'; END IF;
 res:=app.join_event_lobby(evt,NULL,rev);
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'guest join %',res; END IF;
 seat:=(res#>>'{data,participantId}')::uuid;
 IF NOT EXISTS(SELECT FROM app.event_participant WHERE id=seat AND deck_revision_id IS NULL AND NOT is_ready) THEN RAISE EXCEPTION 'unexpected auto selection'; END IF;
 IF app.set_event_ready(evt,true)->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'ready without a deck'; END IF;
 PERFORM set_config('test.pool_actor',actor::text,true);
 BEGIN
   INSERT INTO app.event_lent_deck(event_id,participant_id,host_account_id,deck_id,deck_revision_id) VALUES(evt,seat,actor,lib,rev);
   RAISE EXCEPTION 'bad loan';
 EXCEPTION WHEN check_violation THEN IF SQLERRM <> 'Deck contains cards outside this format' THEN RAISE; END IF;
 END;
 INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(lib,2,now()) RETURNING id INTO legalrev;
 INSERT INTO app.deck_entry(revision_id,definition_id,section,quantity) VALUES(legalrev,card,'main',60);
 UPDATE app.deck_revision SET sealed_at=now() WHERE id=legalrev;
 res:=app.select_event_deck(evt,legalrev);
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'host select %',res; END IF;
 res:=app.set_event_ready(evt,true);
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'host ready %',res; END IF;
 PERFORM app.select_event_deck(evt,NULL);
 IF EXISTS(SELECT FROM app.event_participant WHERE event_id=evt AND account_id=actor AND is_ready) THEN RAISE EXCEPTION 'ready after clearing'; END IF;
 PERFORM app.select_event_deck(evt,legalrev);
 PERFORM app.set_event_ready(evt,true);
 INSERT INTO app.event_lent_deck(event_id,participant_id,host_account_id,deck_id,deck_revision_id) VALUES(evt,seat,actor,lib,legalrev);
 IF NOT (SELECT app.lobby_bot_ready(e,seat) FROM app.event e WHERE e.id=evt) THEN RAISE EXCEPTION 'legal bot loan'; END IF;
 PERFORM set_config('test.pool_actor',friend::text,true);
 res:=app.select_event_deck(evt,legalrev);
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'borrow %',res; END IF;
 res:=app.set_event_ready(evt,true);
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'guest ready %',res; END IF;
 PERFORM set_config('test.pool_actor',actor::text,true);
 res:=app.read_event_participant_handles(evt);
 IF res#>>'{data,card_pool_name}' IS DISTINCT FROM 'Historic commons' THEN RAISE EXCEPTION 'event display %',res; END IF;
 -- The identical two seats can prepare a full single match. Keep the
 -- tournament fixture intact for the directory checks after this subtransaction.
 BEGIN
   UPDATE app.event SET target_seats=2,min_seats=2,tournament_structure='single_match',total_rounds=1,
     countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=evt;
   res:=app.start_event(evt);
   IF res#>>'{data,state}' IS DISTINCT FROM 'preparing' THEN RAISE EXCEPTION 'single start %',res; END IF;
   RAISE SQLSTATE 'ZX001';
 EXCEPTION WHEN SQLSTATE 'ZX001' THEN NULL;
 END;
 BEGIN
   UPDATE app.event SET target_seats=2,min_seats=2,countdown_ends_at=clock_timestamp()-interval '1 second' WHERE id=evt;
   res:=app.start_event(evt);
   IF res#>>'{data,state}' IS DISTINCT FROM 'running' THEN RAISE EXCEPTION 'Swiss launch %',res; END IF;
   PERFORM app.generate_event_round_pairings(evt);
   IF NOT EXISTS(SELECT FROM app.event_pairing WHERE event_id=evt AND NOT is_bye) THEN RAISE EXCEPTION 'no Swiss pairing'; END IF;
   RAISE SQLSTATE 'ZX003';
 EXCEPTION WHEN SQLSTATE 'ZX003' THEN NULL;
 END;
 res:=app.read_tables_directory('open',NULL,50);
 IF NOT (res#>'{data,events}' @> jsonb_build_array(jsonb_build_object('card_pool_revision_id',pool,'card_pool_name','Historic commons'))) THEN RAISE EXCEPTION 'directory %',res; END IF;
 res:=app.card_pools(jsonb_build_object('action','check','id',pool));
 IF res->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'deck check %',res; END IF;
 SELECT share_code INTO shared_code FROM app.card_pool_revision WHERE id=pool;
 PERFORM set_config('test.pool_actor',friend::text,true);
 PERFORM app.card_pools(jsonb_build_object('action','remember','id',pool));
 PERFORM set_config('test.pool_actor',actor::text,true);
 res:=app.card_pools(jsonb_build_object('action','save','name','Updated format','rules',cfg,'replaceId',pool));
 IF res->>'status' IS DISTINCT FROM 'success' OR res#>>'{data,id}'=pool::text OR NOT EXISTS(SELECT FROM app.event WHERE id=evt AND card_pool_revision_id=pool) THEN RAISE EXCEPTION 'revision %',res; END IF;
 updated:=(res#>>'{data,id}')::uuid;
 IF res#>>'{data,code}' IS DISTINCT FROM shared_code OR
    app.card_pools(jsonb_build_object('action','read','id',shared_code))#>>'{data,id}' IS DISTINCT FROM updated::text
 THEN RAISE EXCEPTION 'code changed on edit'; END IF;
 IF app.lookup_format(lower(shared_code))#>>'{version}' IS DISTINCT FROM '2'
    OR app.lookup_format(lower(shared_code))#>>'{code}' IS DISTINCT FROM shared_code
    OR app.lookup_format(shared_code,1,0)#>>'{cards,0}' IS DISTINCT FROM 'Pool Test One'
    OR app.lookup_format(shared_code)#>>'{history,1,name}' IS DISTINCT FROM 'Historic commons'
    OR app.lookup_format('missing') IS NOT NULL
    OR has_function_privilege('anon','app.card_pools(jsonb)','execute')
    OR NOT has_function_privilege('authenticated','app.card_pools(jsonb)','execute')
    OR has_function_privilege('anon','app.card_pool_snapshot(jsonb)','execute')
    OR has_function_privilege('anon','app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean)','execute')
    OR has_function_privilege('authenticated','app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean)','execute')
    OR has_function_privilege('authenticated','app.card_pool_snapshot(jsonb)','execute')
    OR has_function_privilege('anon','app.lookup_format(text,integer,integer)','execute')
    OR has_function_privilege('authenticated','app.lookup_format(text,integer,integer)','execute')
    OR NOT has_function_privilege('service_role','app.lookup_format(text,integer,integer)','execute')
 THEN RAISE EXCEPTION 'lookup or grant failure'; END IF;
 PERFORM set_config('test.pool_actor',friend::text,true);
 IF app.card_pools('{"action":"list"}')#>>'{data,pools,0,id}' IS DISTINCT FROM updated::text
    OR app.card_pools(jsonb_build_object('action','remember','id',pool))->>'status' IS DISTINCT FROM 'fail'
 THEN RAISE EXCEPTION 'link did not follow revision'; END IF;
 PERFORM app.card_pools(jsonb_build_object('action','archive','id',updated));
 IF app.card_pools('{"action":"list"}')#>'{data,pools}' IS DISTINCT FROM '[]'::jsonb OR app.lookup_format(shared_code) IS NULL
 THEN RAISE EXCEPTION 'unlink affected owner'; END IF;
 PERFORM app.card_pools(jsonb_build_object('action','remember','id',updated));
 PERFORM set_config('test.pool_actor',actor::text,true);
 PERFORM app.card_pools(jsonb_build_object('action','archive','id',res#>>'{data,id}'));
 IF app.lookup_format(shared_code) IS NOT NULL OR EXISTS(SELECT FROM app.saved_card_pool WHERE revision_id=updated)
 THEN RAISE EXCEPTION 'removed code still active'; END IF;
 IF app.card_pools('{"action":"list"}')#>'{data,pools}' <> '[]' OR app.card_pools(jsonb_build_object('action','read','id',pool))->>'status'<>'success' THEN RAISE EXCEPTION 'archive broke snapshot'; END IF;
 IF app.card_pools(jsonb_build_object('action','read','id',shared_code))->>'status' IS DISTINCT FROM 'fail'
 OR app.card_pools(jsonb_build_object('action','remember','id',updated))->>'status' IS DISTINCT FROM 'fail'
 OR app.read_my_deck(deck_id)#>>'{data,deck,cardPool,id}' IS DISTINCT FROM pool::text
 OR NOT EXISTS(SELECT FROM app.event WHERE id=evt AND card_pool_revision_id=pool)
 OR NOT app.pool_accepts(pool,legalrev)
 THEN RAISE EXCEPTION 'retired format lifecycle'; END IF;
 -- Keep the fixture independent of any basics in a populated catalogue.
 INSERT INTO app.legality_revision(source_ref,effective_at,imported_at)
 VALUES('test-pool-basics',now(),now()) RETURNING id INTO legality_id;
 INSERT INTO app.card_legality(definition_id,format_id,legality_revision_id,status)
 SELECT id,(cfg->>'baseFormatId')::uuid,legality_id,'banned' FROM app.card_definition
 WHERE name IN ('Plains','Island','Swamp','Mountain','Forest','Wastes');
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
