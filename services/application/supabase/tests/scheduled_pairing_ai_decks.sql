-- A scheduled Collection pairing must bootstrap its assigned preset exactly once.
-- Requires the local ranked release and populated Standard pool. All writes roll back.
BEGIN;
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  actor uuid := gen_random_uuid();
  ev uuid;
  profile uuid;
  pin uuid;
  legality uuid;
  fmt uuid;
  inputs jsonb;
  source app.deck;
  human_deck uuid;
  revision uuid;
  pairing app.event_pairing;
  bot app.room_slot;
  binding app.ai_runner_binding;
  grant_id uuid;
  other_preset uuid;
  result jsonb;
BEGIN
  IF has_function_privilege('authenticated','app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)','EXECUTE')
     OR has_function_privilege('anon','app.room_seat_can_use_deck(uuid,uuid,uuid,text)','EXECUTE')
     OR NOT has_function_privilege('service_role','app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)','EXECUTE') THEN
    RAISE EXCEPTION 'Unexpected pairing privileges';
  END IF;
  SELECT id INTO STRICT fmt FROM app.format WHERE key = 'standard';
  SELECT t.id, q.id INTO STRICT profile, pin FROM app.table_profile_revision t
  JOIN app.qualified_release q ON q.rules_ref = t.rules_ref
  WHERE t.key = 'duel_1v1' AND t.revision_ref LIKE 'standard-collection-bo1-ai-%'
    AND q.release_ref LIKE 'local-ranked-%' AND t.admission_qualification_ref IS NOT NULL LIMIT 1;
  SELECT legality_revision_id INTO STRICT legality FROM app.ai_system_pool_entry
  WHERE active AND stage2_verified AND format_key = 'standard' LIMIT 1;
  result := app.select_ai_pool_deck(jsonb_build_object(
    'formatId',fmt,'legalityRevisionId',legality,'releaseId',pin,'playMode','collection'));
  SELECT d.* INTO STRICT source FROM app.deck d WHERE d.id = (result->>'deckId')::uuid;
  INSERT INTO auth.users(id) VALUES(subject);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(actor,subject,'User'||left(md5(subject::text),12),'email_code',now(),'active');
  INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,dice_id)
    VALUES(actor,'account','collection',source.format_id,'Human',source.back_id,source.dice_id)
    RETURNING id INTO human_deck;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
    VALUES(human_deck,1,now()) RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,body.definition_id,printing.id,'main',60
    FROM app.release_card_program program
    JOIN app.card_definition_revision body ON body.id=program.definition_revision_id
    JOIN app.printing printing ON printing.definition_id=body.definition_id
    JOIN app.card_legality rule ON rule.definition_id=body.definition_id AND rule.format_id=fmt
      AND rule.legality_revision_id=legality AND rule.status='legal'
    WHERE program.release_id=pin AND program.unlimited_basic_land LIMIT 1;
  UPDATE app.deck_revision SET sealed_at=now() WHERE id=revision;
  UPDATE app.deck SET current_revision_id=revision WHERE id=human_deck;
  INSERT INTO app.event(origin,play_mode,visibility,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,limited_ownership,pack_funding_mode,
    target_seats,min_seats,total_rounds,is_ranked,state)
    VALUES('system_scheduled','collection','open','Scheduled pairing','constructed','swiss',
      profile,source.format_id,'open_free','none',2,2,1,true,'lobby') RETURNING id INTO ev;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id,is_ready)
    VALUES(ev,0,'human',actor,revision,true);
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,ai_tier,is_system_ai_fill,deck_revision_id,is_ready)
    VALUES(ev,1,'ai','advanced',true,source.current_revision_id,true);
  UPDATE app.event SET state='running',current_round=1,started_at=now() WHERE id=ev;
  SELECT p.* INTO STRICT pairing FROM app.event_pairing p
  JOIN app.event_participant h ON h.id IN (p.participant_a_id, p.participant_b_id)
  WHERE p.event_id = ev AND h.account_id = actor AND p.round_number = 1;
  -- An ineligible preset leaves the same room available for recovery without
  -- minting a rejected account command on each sweep.
  UPDATE app.ai_system_pool_entry SET active = false WHERE deck_id = source.id;
  result := app.provision_event_pairing_room(ev, pairing.id, NULL, profile, legality, pin, 'bo1');
  IF result#>>'{data,deck}' IS DISTINCT FROM 'unavailable' OR EXISTS (
    SELECT FROM app.command_receipt
    WHERE principal_key = 'human:' || actor::text AND scope = 'ai_bootstrap_v1'
  ) THEN RAISE EXCEPTION 'Invalid preset reached bootstrap'; END IF;
  UPDATE app.ai_system_pool_entry SET active = true WHERE deck_id = source.id;
  FOR attempt IN 1..2 LOOP
    result := app.provision_event_pairing_room(ev, pairing.id, NULL, profile, legality, pin, 'bo1');
    IF result->'data'->>'phase' IS DISTINCT FROM 'preparing' THEN
      RAISE EXCEPTION 'Scheduled AI bootstrap failed: %', result;
    END IF;
  END LOOP;
  SELECT s.* INTO STRICT bot FROM app.room_slot s
  JOIN app.event_pairing p ON p.backing_room_id = s.room_id
  JOIN app.ai_runner_binding b ON b.room_slot_id = s.id AND b.desired_state = 'running'
  WHERE p.id = pairing.id AND s.controller_kind = 'ai';
  SELECT d.current_revision_id INTO STRICT other_preset FROM app.deck d
  JOIN app.ai_system_pool_entry pool ON pool.deck_id = d.id
  WHERE pool.active AND pool.stage2_verified AND pool.format_key = 'standard'
    AND d.current_revision_id <> bot.deck_revision_id LIMIT 1;
  IF NOT app.room_seat_can_use_deck(bot.room_id, actor, bot.deck_revision_id, 'ai')
     OR app.room_seat_can_use_deck(bot.room_id, actor, revision, 'ai')
     OR app.room_seat_can_use_deck(bot.room_id, actor, other_preset, 'ai')
     OR app.room_seat_can_use_deck(bot.room_id, gen_random_uuid(), bot.deck_revision_id, 'ai')
     OR app.room_seat_can_use_deck(bot.room_id, actor, bot.deck_revision_id, 'human') THEN
    RAISE EXCEPTION 'Scheduled AI deck escaped its assigned room, sponsor or controller';
  END IF;
  SELECT * INTO STRICT binding FROM app.ai_runner_binding WHERE room_slot_id = bot.id;
  PERFORM app.observe_ai_provider(binding.id,1,binding.provider_start_receipt_id,'running',
    gen_random_uuid()::text,'provider-proof',gen_random_uuid());
  result := app.issue_ai_grant(binding.id,1,gen_random_uuid()::text,gen_random_uuid());
  grant_id := (result#>>'{data,resourceId}')::uuid;
  PERFORM app.observe_ai_grant_delivery(grant_id,0,'delivered','delivery-proof',gen_random_uuid());
  result := app.commit_ai_ready_confirmation(grant_id,1,bot.deck_revision_id,'qualified','authenticated',
    (SELECT configuration_id FROM app.room WHERE id = bot.room_id),gen_random_uuid());
  IF result->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'AI readiness failed: %', result;
  END IF;
  result := app.provision_event_pairing_room(ev, pairing.id, NULL, profile, legality, pin, 'bo1');
  IF result#>>'{data,phase}' IS DISTINCT FROM 'ready'
     OR result#>>'{data,roomId}' IS DISTINCT FROM bot.room_id::text THEN
    RAISE EXCEPTION 'Scheduled pairing failed to reach countdown: %', result;
  END IF;
  SELECT jsonb_agg(jsonb_build_object('slotId',s.id,'revisionId',s.deck_revision_id,
    'snapshotRef','test/'||s.id) ORDER BY s.seat_index) INTO inputs
  FROM app.room_slot s WHERE s.room_id=bot.room_id;
  result := app.start_room_match(bot.room_id,(result#>>'{data,revision}')::numeric,pin,legality,
    'native-constructed-ffa-candidate-v1/standard/test',inputs,gen_random_uuid());
  IF result->>'status' IS DISTINCT FROM 'success' OR NOT EXISTS (
    SELECT FROM app.match m JOIN app.match_seat s ON s.match_id=m.id
    WHERE m.room_id=bot.room_id AND m.event_id=ev AND m.mode='collection' AND NOT m.competitive
      AND s.controller_kind='ai' AND s.source_revision_id=bot.deck_revision_id
  ) THEN
    RAISE EXCEPTION 'Scheduled AI admission failed: %', result;
  END IF;
END $test$;
ROLLBACK;
