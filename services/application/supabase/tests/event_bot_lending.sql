-- Run with psql -v ON_ERROR_STOP=1 on a migrated local database with a
-- populated Commander pool. No match is opened and no controller is started.
BEGIN;
DO $test$
DECLARE
  subject uuid := gen_random_uuid();
  host uuid := gen_random_uuid();
  profile uuid;
  fmt uuid;
  event_key uuid;
  offer uuid;
  offer_rev uuid;
  offered uuid[] := '{}';
  first_seat uuid;
  second_seat uuid;
  room_key uuid;
  outcome jsonb;
  source record;
  before_retry uuid[];
BEGIN
  IF has_function_privilege('anon','app.set_event_lent_decks(uuid,uuid,uuid[])','EXECUTE')
     OR NOT has_function_privilege('authenticated','app.set_event_lent_decks(uuid,uuid,uuid[])','EXECUTE')
     OR has_table_privilege('authenticated','app.ai_system_pool_entry','SELECT')
     OR EXISTS (
       SELECT 1 FROM pg_proc p WHERE p.pronamespace='app'::regnamespace
         AND p.proname IN (
           'provision_event_backing_room',
           'import_ai_pool_deck',
           'import_ai_pool_deck_v2',
           'select_ai_pool_deck',
           'reconcile_ai_system_pool_legality',
           'ai_pool_bracket_rules'
         )
         AND (has_function_privilege('anon',p.oid,'EXECUTE')
              OR has_function_privilege('authenticated',p.oid,'EXECUTE')
              OR NOT has_function_privilege('service_role',p.oid,'EXECUTE')
              OR NOT p.prosecdef OR NOT ('search_path=""' = ANY(p.proconfig)))
     ) THEN RAISE EXCEPTION 'bot privileges changed'; END IF;
  IF app.import_ai_pool_deck('{"formatKey":"commander","cards":[]}',null,null) THEN
    RAISE EXCEPTION 'accepted empty list';
  END IF;
  IF (app.import_ai_pool_deck_v2('{"formatKey":"alchemy","sourceProvider":"mtgtop8","sourceDeckRef":"x","name":"x","cards":[{"name":"Island","quantity":60,"section":"main"}]}',null,null)->>'reason')
     IS DISTINCT FROM 'unsupported_format' THEN
    RAISE EXCEPTION 'failed to report unsupported_format diagnostic';
  END IF;
  IF (app.select_ai_pool_deck('{"formatKey":"commander","targetBracket":3}'::jsonb)->>'found') IS DISTINCT FROM 'true' THEN
    RAISE EXCEPTION 'select_ai_pool_deck failed to find active commander deck';
  END IF;
  -- Verify non-Commander (modern) admission & dynamic query using real modern-legal playable cards.
  PERFORM 1 FROM app.card_legality cl
    JOIN app.format f ON f.id = cl.format_id AND f.key = 'modern'
    JOIN app.card_definition d ON d.id = cl.definition_id
    WHERE cl.status = 'legal' AND d.stage2_playable IS TRUE;
  IF FOUND THEN
    DECLARE
      modern_cards jsonb;
      modern_res jsonb;
    BEGIN
      SELECT jsonb_agg(jsonb_build_object('name', name, 'quantity', 4, 'section', 'main'))
      INTO modern_cards
      FROM (
        SELECT DISTINCT d.name
        FROM app.card_legality cl
        JOIN app.format f ON f.id = cl.format_id AND f.key = 'modern'
        JOIN app.card_definition d ON d.id = cl.definition_id
        WHERE cl.status = 'legal' AND d.stage2_playable IS TRUE
          AND cl.legality_revision_id = (
            SELECT lr.id FROM app.legality_revision lr
            WHERE lr.effective_at <= statement_timestamp()
              AND EXISTS (SELECT 1 FROM app.card_legality c2 WHERE c2.legality_revision_id = lr.id AND c2.format_id = f.id)
            ORDER BY lr.effective_at DESC, lr.id DESC LIMIT 1
          )
        ORDER BY d.name LIMIT 15
      ) picked;
      IF jsonb_array_length(coalesce(modern_cards, '[]'::jsonb)) = 15 THEN
        modern_res := app.import_ai_pool_deck_v2(jsonb_build_object(
          'formatKey', 'modern',
          'sourceProvider', 'mtgtop8',
          'sourceDeckRef', 'test:modern:60-playable',
          'name', 'Modern Playable Test',
          'tier', 'competitive',
          'archetypeTags', jsonb_build_array('modern', 'test'),
          'cards', modern_cards
        ), null, null);
        IF NOT coalesce((modern_res->>'admitted')::boolean, false) THEN
          RAISE EXCEPTION 'failed to admit valid modern deck: %', modern_res;
        END IF;
        IF (app.select_ai_pool_deck('{"formatKey":"modern","tier":"competitive","archetypeTag":"test"}'::jsonb)->>'found')
           IS DISTINCT FROM 'true' THEN
          RAISE EXCEPTION 'select_ai_pool_deck failed to query admitted modern deck';
        END IF;
      END IF;
    END;
  END IF;
  -- Verify Canadian Highlander (Vintage pool, 100-card singleton) admission & dynamic query.
  DECLARE
    canlander_cards jsonb;
    canlander_res jsonb;
  BEGIN
    SELECT jsonb_agg(jsonb_build_object('name', name, 'quantity', 1, 'section', 'main'))
    INTO canlander_cards
    FROM (
      SELECT DISTINCT d.name
      FROM app.card_legality cl
      JOIN app.format f ON f.id = cl.format_id AND f.key = 'vintage'
      JOIN app.card_definition d ON d.id = cl.definition_id
      WHERE cl.status = 'legal' AND d.stage2_playable IS TRUE
        AND cl.legality_revision_id = (
          SELECT lr.id FROM app.legality_revision lr
          WHERE lr.effective_at <= statement_timestamp()
            AND EXISTS (SELECT 1 FROM app.card_legality c2 WHERE c2.legality_revision_id = lr.id AND c2.format_id = f.id)
          ORDER BY lr.effective_at DESC, lr.id DESC LIMIT 1
        )
      ORDER BY d.name LIMIT 100
    ) picked;
    IF jsonb_array_length(coalesce(canlander_cards, '[]'::jsonb)) = 100 THEN
      canlander_res := app.import_ai_pool_deck_v2(jsonb_build_object(
        'formatKey', 'canadian-highlander',
        'sourceProvider', 'mtgtop8',
        'sourceDeckRef', 'test:canlander:100-playable',
        'name', 'CanLander Playable Test',
        'cards', canlander_cards
      ), null, null);
      IF NOT coalesce((canlander_res->>'admitted')::boolean, false) THEN
        RAISE EXCEPTION 'failed to admit valid canadian-highlander deck: %', canlander_res;
      END IF;
      IF (app.select_ai_pool_deck('{"formatKey":"canadian-highlander"}'::jsonb)->>'found') IS DISTINCT FROM 'true' THEN
        RAISE EXCEPTION 'select_ai_pool_deck failed to query admitted canadian-highlander deck';
      END IF;
    END IF;
  END;
  SELECT id INTO STRICT fmt FROM app.format WHERE key='commander';
  SELECT id INTO STRICT profile FROM app.table_profile_revision WHERE key='commander_ffa' AND seat_capacity=4 AND matchmaking_config IS NULL;
  INSERT INTO auth.users(id) VALUES(subject);
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
    VALUES(host,subject,'Host'||left(md5(subject::text),12),'email_code',now(),'active');

  -- Five real, distinct command zones from the qualified pool. Clone their
  -- sealed contents to exercise the normal host-owned revision checks.
  FOR source IN
    SELECT DISTINCT ON (p.commander_name) d.*
    FROM app.ai_system_pool_entry p JOIN app.deck d ON d.id=p.deck_id
    WHERE p.active AND p.stage2_verified AND d.mode='open' AND d.format_id=fmt
    ORDER BY p.commander_name,d.id LIMIT 5
  LOOP
    INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
      VALUES(host,'account','open',fmt,source.name,source.back_id,source.sleeve_id,source.dice_id)
      RETURNING id INTO offer;
    INSERT INTO app.deck_revision(deck_id,revision_number,created_at) VALUES(offer,1,now())
      RETURNING id INTO offer_rev;
    INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
      SELECT offer_rev,definition_id,printing_id,section,quantity FROM app.deck_entry
      WHERE revision_id=source.current_revision_id;
    UPDATE app.deck_revision SET sealed_at=now() WHERE id=offer_rev;
    UPDATE app.deck SET current_revision_id=offer_rev WHERE id=offer;
    offered := array_append(offered,offer_rev);
  END LOOP;
  IF cardinality(offered) <> 5 THEN RAISE EXCEPTION 'seed at least five distinct commanders'; END IF;
  INSERT INTO app.event(origin,host_account_id,play_mode,title,card_source,tournament_structure,
    table_profile_revision_id,format_id,target_seats,min_seats,allow_ai_bots,visibility,state)
  VALUES('player',host,'open','Private pod','constructed','single_match',profile,fmt,4,4,true,'invite_only','running')
    RETURNING id INTO event_key;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,account_id,deck_revision_id,is_ready)
    VALUES(event_key,0,'human',host,offered[1],true);
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,sponsor_account_id,ai_tier)
    VALUES(event_key,1,'ai',host,'advanced') RETURNING id INTO first_seat;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,sponsor_account_id,ai_tier)
    VALUES(event_key,2,'ai',host,'normal') RETURNING id INTO second_seat;
  INSERT INTO app.event_participant(event_id,seat_index,controller_kind,sponsor_account_id,ai_tier)
    VALUES(event_key,3,'ai',host,'normal');
  INSERT INTO app.event_lent_deck(event_id,participant_id,host_account_id,deck_id,deck_revision_id)
    SELECT event_key,seat.id,host,r.deck_id,r.id FROM app.deck_revision r
    CROSS JOIN unnest(ARRAY[first_seat,second_seat]) seat(id)
    WHERE r.id=ANY(offered) AND (seat.id=first_seat OR r.id=offered[1]);
  outcome := app.provision_event_backing_room(event_key,profile);
  IF outcome#>>'{data,phase}' IS DISTINCT FROM 'preparing' THEN RAISE EXCEPTION 'bootstrap failed %',outcome; END IF;
  SELECT id INTO STRICT room_key FROM app.room WHERE launch_event_id=event_key;
  SELECT array_agg(deck_revision_id ORDER BY seat_index) INTO before_retry FROM app.room_slot
    WHERE room_id=room_key AND controller_kind='ai';
  IF NOT coalesce(before_retry[1]=ANY(offered),false) OR before_retry[2] IS DISTINCT FROM offered[1] OR
     NOT EXISTS (SELECT 1 FROM app.deck d JOIN app.ai_system_pool_entry p ON p.deck_id=d.id
       WHERE d.current_revision_id=before_retry[3] AND d.format_id=fmt AND p.active AND p.stage2_verified)
    THEN RAISE EXCEPTION 'expected a deck from each offer and a valid automatic deck'; END IF;
  IF EXISTS (
    SELECT 1 FROM app.deck_entry used JOIN app.deck_entry chosen ON chosen.definition_id=used.definition_id
    WHERE used.revision_id=ANY(before_retry[1:2]) AND chosen.revision_id=before_retry[3]
      AND used.section='commander' AND chosen.section='commander'
  ) AND EXISTS (
    SELECT 1 FROM app.ai_system_pool_entry p JOIN app.deck d ON d.id=p.deck_id
    WHERE p.active AND p.stage2_verified AND d.mode='open' AND d.format_id=fmt AND NOT EXISTS (
      SELECT 1 FROM app.deck_entry used JOIN app.deck_entry candidate ON candidate.definition_id=used.definition_id
      WHERE used.revision_id=ANY(before_retry[1:2]) AND candidate.revision_id=d.current_revision_id
        AND used.section='commander' AND candidate.section='commander'
    )
  ) THEN RAISE EXCEPTION 'unnecessary duplicate commander'; END IF;
  PERFORM app.provision_event_backing_room(event_key,profile);
  IF (SELECT count(*) FROM app.ai_runner_binding b JOIN app.room_slot s ON b.room_slot_id=s.id
      WHERE s.room_id=room_key) <> 3 OR before_retry IS DISTINCT FROM (
      SELECT array_agg(deck_revision_id ORDER BY seat_index) FROM app.room_slot
      WHERE room_id=room_key AND controller_kind='ai')
    THEN RAISE EXCEPTION 'second bootstrap changed a deck or binding'; END IF;
END $test$;
ROLLBACK;
