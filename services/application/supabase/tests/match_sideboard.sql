-- Rollback-only, on the isolated database created by tests/bootstrap.sql.
BEGIN;
DO $test$
DECLARE
  subject uuid:=gen_random_uuid(); stranger uuid:=gen_random_uuid();
  player uuid:=gen_random_uuid(); opponent uuid:=gen_random_uuid();
  library uuid:=gen_random_uuid(); first_list uuid:=gen_random_uuid(); edited uuid:=gen_random_uuid();
  a uuid:=gen_random_uuid(); b uuid:=gen_random_uuid();
  series uuid:=gen_random_uuid(); seat uuid:=gen_random_uuid(); after_one uuid:=gen_random_uuid();
  choice uuid:=gen_random_uuid(); next_choice uuid:=gen_random_uuid(); after_two uuid:=gen_random_uuid();
  room_key uuid:=gen_random_uuid(); event_id uuid:=gen_random_uuid(); participant uuid:=gen_random_uuid();
  special uuid:=gen_random_uuid(); extras jsonb;
  fmt uuid; profile uuid; pool jsonb; proposal jsonb; selected uuid; other uuid;
BEGIN
  IF has_function_privilege('anon','app.read_match_sideboard(uuid)','EXECUTE')
    OR has_function_privilege('anon','app.prepare_match_sideboard(uuid,uuid,jsonb)','EXECUTE')
    OR NOT has_function_privilege('authenticated','app.prepare_match_sideboard(uuid,uuid,jsonb)','EXECUTE')
    THEN RAISE EXCEPTION 'unexpected sideboard access'; END IF;
  INSERT INTO auth.users(id) VALUES(subject),(stranger);
  PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
  PERFORM test_fixture.seed_auth_authority(stranger,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(player,subject,'SbOwner','email_code',now(),'active'),(opponent,stranger,'SbGuest','email_code',now(),'active');
  SELECT id INTO STRICT fmt FROM app.format WHERE key='standard';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='duel_1v1' LIMIT 1;
  -- Arrange an already-admitted series without replaying the engine or
  -- provisioning an entire cosmetic catalogue. All tested writes run normally.
  SET LOCAL session_replication_role=replica;
  INSERT INTO app.card_definition(id,name,oracle_ref) VALUES(a,'Card A',a::text),(b,'Card B',b::text);
  INSERT INTO app.deck(id,account_id,format_id,mode,name,source_kind,back_id,dice_id,current_revision_id)
    VALUES(library,player,fmt,'open','Original','account',gen_random_uuid(),gen_random_uuid(),edited);
  INSERT INTO app.deck_revision(id,deck_id,revision_number,created_at,sealed_at)
    VALUES(first_list,library,1,now(),now()),(edited,library,2,now(),now());
  INSERT INTO app.deck_entry(revision_id,definition_id,section,quantity)
    VALUES(first_list,a,'main',60),(first_list,b,'sideboard',1),(first_list,b,'considering',2),(edited,b,'main',60);
  INSERT INTO app.match(id,format_id,profile_id,legality_revision_id,mode,competitive,structure,state,revision,host_id)
    VALUES(series,fmt,profile,gen_random_uuid(),'open',false,'bo3','between_games',2,player);
  INSERT INTO app.match_seat(id,match_id,seat_index,controller_kind,account_id,source_revision_id,deck_snapshot_ref,deck_accepted_at)
    VALUES(seat,series,0,'human',player,first_list,'test',now());
  INSERT INTO app.game(id,match_id,game_index,state,accepted_revision) VALUES(after_one,series,1,'completed',1);
  INSERT INTO app.between_game_decision(id,match_id,seat_id,decision_kind,basis_revision,clock_revision,state,after_game_id)
    VALUES(choice,series,seat,'sideboard',2,1,'pending',after_one);
  SET LOCAL session_replication_role=origin;

  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SET LOCAL ROLE authenticated;
  pool:=app.read_match_sideboard(choice);
  IF (pool->>'revisionId')::uuid IS DISTINCT FROM first_list OR jsonb_array_length(pool->'entries')<>2
     OR NOT coalesce((pool->'cardFacts') ?& ARRAY[a::text,b::text],false)
     OR (pool->'cardFacts') - a::text - b::text <> '{}'::jsonb
     OR app.prepare_match_sideboard(choice,first_list,pool->'entries') IS DISTINCT FROM first_list
    THEN RAISE EXCEPTION 'match list did not survive library edit'; END IF;
  proposal:=jsonb_build_array(
    jsonb_build_object('definitionId',a,'printingId',null,'section','main','quantity','59'),
    jsonb_build_object('definitionId',b,'printingId',null,'section','main','quantity','1'),
    jsonb_build_object('definitionId',a,'printingId',null,'section','sideboard','quantity','1'));
  IF app.prepare_match_sideboard(choice,edited,proposal) IS NOT NULL
    OR app.prepare_match_sideboard(choice,first_list,proposal - 2) IS NOT NULL
    OR app.prepare_match_sideboard(choice,first_list,jsonb_set(proposal,'{0,quantity}','"60"')) IS NOT NULL
    OR app.prepare_match_sideboard(choice,first_list,jsonb_set(proposal,'{0,printingId}',to_jsonb(a))) IS NOT NULL
    OR app.prepare_match_sideboard(choice,first_list,jsonb_set(proposal,'{1,section}','"sideboard"')) IS NOT NULL
    THEN RAISE EXCEPTION 'accepted stale source, pool change, printing swap or short deck'; END IF;
  selected:=app.prepare_match_sideboard(choice,first_list,proposal);
  IF selected IS NULL OR selected=edited OR selected=first_list
    OR app.prepare_match_sideboard(choice,first_list,proposal) IS DISTINCT FROM selected
    OR EXISTS(SELECT FROM app.deck_revision WHERE id=selected)
    OR EXISTS(SELECT FROM app.deck_entry WHERE revision_id=selected)
    THEN RAISE EXCEPTION 'missing, duplicated or exposed snapshot'; END IF;
  RESET ROLE;
  IF (SELECT current_revision_id FROM app.deck WHERE id=library) IS DISTINCT FROM edited
    OR (SELECT count(*) FROM app.deck_revision WHERE deck_id=library)<>3
    OR NOT EXISTS(SELECT FROM app.deck_entry WHERE revision_id=selected AND section='considering' AND quantity=2)
    THEN RAISE EXCEPTION 'changed library or lost other sections'; END IF;
  BEGIN
    UPDATE app.deck SET current_revision_id=selected WHERE id=library;
    RAISE EXCEPTION 'published a sideboard snapshot';
  EXCEPTION WHEN check_violation THEN NULL;
  END;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(stranger)::text,true);
  SET LOCAL ROLE authenticated;
  IF app.read_match_sideboard(choice) IS NOT NULL OR app.prepare_match_sideboard(choice,first_list,proposal) IS NOT NULL
    THEN RAISE EXCEPTION 'another player accessed the sideboard'; END IF;
  RESET ROLE;
  -- Advance the fixture to the next decision. Only the previous accepted
  -- selection can become its base. Never use the latest library version.
  SET LOCAL session_replication_role=replica;
  UPDATE app.between_game_decision SET state='answered', selected_deck_revision_id=selected WHERE id=choice;
  INSERT INTO app.game(id,match_id,game_index,state,accepted_revision) VALUES(after_two,series,2,'completed',3);
  INSERT INTO app.between_game_decision(id,match_id,seat_id,decision_kind,basis_revision,clock_revision,state,after_game_id)
    VALUES(next_choice,series,seat,'sideboard',4,1,'pending',after_two);
  SET LOCAL session_replication_role=origin;
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  SET LOCAL ROLE authenticated;
  IF (app.read_match_sideboard(next_choice)->>'revisionId')::uuid IS DISTINCT FROM selected
    OR app.read_match_sideboard(choice) IS NOT NULL THEN RAISE EXCEPTION 'bad series handoff'; END IF;
  other:=app.prepare_match_sideboard(next_choice,selected,pool->'entries');
  IF other IS NULL OR other=selected THEN RAISE EXCEPTION 'could not change again'; END IF;
  RESET ROLE;

  -- Exercise a per-participant loan without global host deck sharing.
  SET LOCAL session_replication_role=replica;
  INSERT INTO app.room(id,host_id,format_id,profile_id,mode,competitive,visibility,state,revision,launch_event_id)
    VALUES(room_key,opponent,fmt,profile,'open',false,'private','started',1,event_id);
  UPDATE app.match SET host_id=opponent,room_id=room_key WHERE id=series;
  UPDATE app.deck SET account_id=opponent WHERE id=library;
  INSERT INTO app.event_participant(id,event_id,account_id,seat_index,controller_kind,deck_revision_id)
    VALUES(participant,event_id,player,0,'human',first_list);
  SET LOCAL session_replication_role=origin;
  IF app.read_match_sideboard(next_choice) IS NOT NULL THEN RAISE EXCEPTION 'read an unloaned deck'; END IF;
  SET LOCAL session_replication_role=replica;
  INSERT INTO app.event_lent_deck(event_id,participant_id,host_account_id,deck_id,deck_revision_id)
    VALUES(event_id,participant,opponent,library,first_list);
  SET LOCAL session_replication_role=origin;
  IF NOT EXISTS(SELECT FROM app.match m JOIN app.match_seat s ON s.match_id=m.id WHERE m.id=series
      AND app.has_sideboard_loan(m,s,first_list) AND app.has_sideboard_loan(m,s,selected)
      AND NOT app.has_sideboard_loan(m,s,edited)) THEN RAISE EXCEPTION 'loan scope mismatch'; END IF;
  SET LOCAL ROLE authenticated;
  IF app.prepare_match_sideboard(next_choice,selected,pool->'entries') IS DISTINCT FROM other
    THEN RAISE EXCEPTION 'loan failed on second decision'; END IF;
  RESET ROLE;

  -- A custom card must keep its revision id when it changes sections.
  SET LOCAL session_replication_role=replica;
  INSERT INTO app.custom_card(id,account_id,current_revision_id) VALUES(special,opponent,special);
  INSERT INTO app.custom_card_revision(id,custom_card_id,revision_number,rules_sha256,name,layout,rarity,
    faces_rules_json,stage1_parsed,stage2_playable,compiler_revision)
    VALUES(special,special,1,repeat('a',64),'Custom','normal','rare','[{}]',true,true,'test');
  INSERT INTO app.deck_custom_entry(revision_id,custom_card_revision_id,section,quantity)
    VALUES(selected,special,'sideboard',1),(first_list,special,'sideboard',1);
  UPDATE app.match SET allow_custom_cards=true WHERE id=series;
  SET LOCAL session_replication_role=origin;
  SET LOCAL ROLE authenticated;
  extras:=app.read_match_sideboard(next_choice);
  IF extras->'customNames'->>special::text IS DISTINCT FROM 'Custom'
    OR app.prepare_match_sideboard(next_choice,selected,extras->'entries') IS DISTINCT FROM selected
    OR app.prepare_match_sideboard(next_choice,selected,proposal) IS NOT NULL
    THEN RAISE EXCEPTION 'lost custom card or accepted omission'; END IF;
  proposal:=proposal || jsonb_build_object('customCardRevisionId',special,'quantity','1','section','main');
  other:=app.prepare_match_sideboard(next_choice,selected,proposal);
  RESET ROLE;
  IF NOT EXISTS(SELECT FROM app.deck_custom_entry WHERE revision_id=other AND custom_card_revision_id=special AND section='main')
    THEN RAISE EXCEPTION 'lost custom card revision on move'; END IF;
  SET LOCAL session_replication_role=replica;
  UPDATE app.match SET format_id=(SELECT id FROM app.format WHERE key='tlr') WHERE id=series;
  SET LOCAL session_replication_role=origin;
  IF app.prepare_match_sideboard(next_choice,selected,proposal) IS NOT NULL
    THEN RAISE EXCEPTION 'accepted extra main deck card in fixed-size format'; END IF;
END $test$;
ROLLBACK;
