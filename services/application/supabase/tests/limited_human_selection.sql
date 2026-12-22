-- Rollback-only. Requires the authority helpers from tests/bootstrap.sql and
-- a migrated database with the standard format, printing and cosmetic seeds.
BEGIN;
DO $test$
DECLARE
  subjects uuid[];
  accounts uuid[];
  seats uuid[];
  ev uuid;
  kind text;
  profile uuid;
  print_row app.printing;
  pack uuid;
  i integer;
  j integer;
  held jsonb;
  foreign_item uuid;
  own_items uuid[];
  result jsonb;
  submitted uuid;
BEGIN
  IF has_function_privilege('anon','app.submit_phantom_action(uuid,uuid[],jsonb,uuid)','EXECUTE')
     OR NOT has_function_privilege('authenticated','app.submit_phantom_action(uuid,uuid[],jsonb,uuid)','EXECUTE')
     OR has_function_privilege('authenticated','app.submit_native_ai_draft_pick(uuid,uuid,uuid[],uuid)','EXECUTE')
  THEN RAISE EXCEPTION 'unexpected draft permissions'; END IF;
  SELECT id INTO STRICT profile FROM app.table_profile_revision
    WHERE key='duel_1v1' AND admission_qualification_ref IS NOT NULL ORDER BY id LIMIT 1;
  SELECT p.* INTO STRICT print_row FROM app.printing p JOIN app.card_definition c ON c.id=p.definition_id
    WHERE c.name='Island' AND app.is_unlimited_basic_land_printing(p.id) ORDER BY p.id LIMIT 1;

  FOREACH kind IN ARRAY ARRAY['booster_draft','sealed_deck'] LOOP
    subjects := ARRAY[gen_random_uuid(),gen_random_uuid(),gen_random_uuid()];
    accounts := ARRAY[gen_random_uuid(),gen_random_uuid(),gen_random_uuid()];
    seats := ARRAY[gen_random_uuid(),gen_random_uuid()];
    FOR i IN 1..3 LOOP
      INSERT INTO auth.users(id) VALUES(subjects[i]);
      PERFORM test_fixture.seed_auth_authority(subjects[i],gen_random_uuid());
      INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
        VALUES(accounts[i],subjects[i],'User'||left(md5(accounts[i]::text),12),'email_code',now(),'active');
    END LOOP;
    INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
      table_profile_revision_id,format_id,limited_ownership,target_seats,min_seats,total_rounds,state,
      draft_pick_mode,draft_picks_per_pack)
    VALUES('player',accounts[1],'open','Selection test',kind,'swiss',profile,
      (SELECT id FROM app.format WHERE key=CASE WHEN kind='booster_draft' THEN 'draft' ELSE 'sealed' END),
      'open_free',2,2,1,CASE WHEN kind='booster_draft' THEN 'drafting' ELSE 'deckbuilding' END,
      'pick_and_burn',2) RETURNING id INTO ev;
    FOR i IN 1..2 LOOP
      INSERT INTO app.event_participant(id,event_id,seat_index,controller_kind,account_id,is_ready)
        VALUES(seats[i],ev,i-1,'human',accounts[i],true);
      IF kind='booster_draft' THEN
        INSERT INTO app.event_draft_pack(event_id,pack_number,origin_seat_index,holder_participant_id)
          VALUES(ev,1,i-1,seats[i]) RETURNING id INTO pack;
        INSERT INTO app.event_draft_item(pack_id,slot_index,card_definition_id,printing_id)
          SELECT pack,n,print_row.definition_id,print_row.id FROM generate_series(0,3) n;
      ELSE
        INSERT INTO app.event_card_pool(event_id,participant_id,card_definition_id,printing_id,quantity,source_kind)
          VALUES(ev,seats[i],print_row.definition_id,print_row.id,3,'sealed');
      END IF;
    END LOOP;
    PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subjects[3])::text,true);
    IF app.phantom_seat_view(ev) IS NOT NULL OR
       app.submit_phantom_action(ev,ARRAY[]::uuid[],'{"Island":40}')->>'status' IS DISTINCT FROM 'fail'
    THEN RAISE EXCEPTION 'nonparticipant accessed a seat'; END IF;

    IF kind='booster_draft' THEN
      FOR j IN 1..2 LOOP
        FOR i IN 1..2 LOOP
          PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subjects[i])::text,true);
          held := app.read_event_participant_handles(ev)#>'{data,phantom}';
          IF held IS NULL OR held IS DISTINCT FROM app.phantom_seat_view(ev) THEN
            RAISE EXCEPTION 'event detail did not expose the authorized pack';
          END IF;
          own_items := ARRAY(SELECT (c->>'id')::uuid FROM jsonb_array_elements(held->'pack') c);
          IF j=1 THEN
            SELECT di.id INTO STRICT foreign_item FROM app.event_draft_item di
              JOIN app.event_draft_pack dp ON dp.id=di.pack_id
              WHERE dp.event_id=ev AND dp.origin_seat_index=2-i AND di.slot_index=3;
            IF NOT held @> '{"picksRequired":2,"burnRequired":true,"packCount":1,"pickNumber":1}'
               OR cardinality(own_items)<>4 OR foreign_item=ANY(own_items) THEN
              RAISE EXCEPTION 'unexpected first pack %',held;
            END IF;
            IF app.submit_phantom_action(ev,own_items[1:2])->>'status' IS DISTINCT FROM 'fail'
               OR app.submit_phantom_action(ev,own_items[1:1],NULL,own_items[3])->>'status' IS DISTINCT FROM 'fail'
               OR app.submit_phantom_action(ev,own_items[1:2],NULL,own_items[1])->>'status' IS DISTINCT FROM 'fail'
               OR app.submit_phantom_action(ev,own_items[1:2],NULL,foreign_item)->>'status' IS DISTINCT FROM 'fail'
               OR app.submit_phantom_action(ev,ARRAY[foreign_item,own_items[1]],NULL,own_items[3])->>'status' IS DISTINCT FROM 'fail'
               OR app.submit_phantom_action(ev,ARRAY[own_items[1],own_items[1]],NULL,own_items[3])->>'status' IS DISTINCT FROM 'fail'
            THEN RAISE EXCEPTION 'accepted an invalid pick'; END IF;
            IF app.phantom_seat_view(ev) IS DISTINCT FROM held THEN RAISE EXCEPTION 'rejected pick changed state'; END IF;
            result := app.submit_phantom_action(ev,ARRAY[own_items[2],own_items[1]],NULL,own_items[3]);
            IF NOT result @> '{"status":"success","data":{"pickedCount":2,"burnedCount":1}}'
               OR NOT (SELECT was_burned FROM app.event_draft_item WHERE id=own_items[3])
               OR jsonb_array_length(app.phantom_seat_view(ev)->'pool')<>2
            THEN RAISE EXCEPTION 'compound pick failed %',result; END IF;
          ELSE
            IF NOT held @> '{"picksRequired":1,"burnRequired":false,"pickNumber":2}'
               OR cardinality(own_items)<>1 OR NOT EXISTS (
                 SELECT FROM app.event_draft_item di JOIN app.event_draft_pack dp ON dp.id=di.pack_id
                 WHERE di.id=own_items[1] AND dp.origin_seat_index=2-i AND di.slot_index=3
               ) THEN RAISE EXCEPTION 'short pack not passed correctly %',held; END IF;
            IF app.submit_phantom_action(ev,own_items)->>'status' IS DISTINCT FROM 'success'
            THEN RAISE EXCEPTION 'could not finish short pack'; END IF;
          END IF;
        END LOOP;
      END LOOP;
    END IF;

    FOR i IN 1..2 LOOP
      IF (SELECT state FROM app.event WHERE id=ev)<>'deckbuilding' THEN RAISE EXCEPTION 'wrong deckbuilding transition'; END IF;
      PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subjects[i])::text,true);
      held := app.phantom_seat_view(ev);
      own_items := ARRAY(SELECT (c->>'id')::uuid FROM jsonb_array_elements(held->'pool') c,
        LATERAL generate_series(1,(c->>'quantity')::integer));
      SELECT id INTO STRICT foreign_item FROM app.event_card_pool
        WHERE event_id=ev AND participant_id=seats[3-i] LIMIT 1;
      IF cardinality(own_items)<>3 OR foreign_item=ANY(own_items)
         OR app.submit_phantom_action(ev,ARRAY[foreign_item],'{"Plains":39}')->>'status' IS DISTINCT FROM 'fail'
         OR app.submit_phantom_action(ev,own_items||own_items[1],'{"Plains":36}')->>'status' IS DISTINCT FROM 'fail'
         OR app.submit_phantom_action(ev,own_items,'{"Plains":36}')->>'status' IS DISTINCT FROM 'fail'
         OR app.submit_phantom_action(ev,own_items,'{"Plains":100}')->>'status' IS DISTINCT FROM 'fail'
         OR app.submit_phantom_action(ev,own_items,'{"Plains":37}',foreign_item)->>'status' IS DISTINCT FROM 'fail'
      THEN RAISE EXCEPTION 'incorrect pool or deck validation'; END IF;
      IF app.phantom_seat_view(ev) IS DISTINCT FROM held
         OR (SELECT deck_revision_id FROM app.event_participant WHERE id=seats[i]) IS NOT NULL
      THEN RAISE EXCEPTION 'rejected deck changed state'; END IF;
      result := app.submit_phantom_action(ev,own_items[1:2],'{"Plains":38}');
      submitted := (result#>>'{data,deckRevisionId}')::uuid;
      IF submitted IS NULL OR submitted IS DISTINCT FROM (SELECT deck_revision_id FROM app.event_participant WHERE id=seats[i])
        OR (SELECT sum(quantity) FROM app.deck_entry WHERE revision_id=submitted AND section='main') IS DISTINCT FROM 40
        OR (SELECT sum(quantity) FROM app.deck_entry WHERE revision_id=submitted AND section='sideboard') IS DISTINCT FROM 1
      THEN RAISE EXCEPTION 'incorrect registered deck %',result; END IF;
      IF i=1 AND (
        app.submit_phantom_action(ev,own_items,'{"Plains":37}')->>'status' IS DISTINCT FROM 'fail'
        OR (SELECT deck_revision_id FROM app.event_participant WHERE id=seats[i]) IS DISTINCT FROM submitted
      ) THEN RAISE EXCEPTION 'the first registration was replaced before deckbuilding ended'; END IF;
    END LOOP;
    IF (SELECT state FROM app.event WHERE id=ev)<>'running'
       OR (SELECT count(*) FROM app.event_pairing WHERE event_id=ev AND round_number=1)<>1
       OR app.phantom_seat_view(ev) IS NOT NULL
    THEN RAISE EXCEPTION 'wrong match handoff'; END IF;
  END LOOP;
END $test$;
ROLLBACK;
