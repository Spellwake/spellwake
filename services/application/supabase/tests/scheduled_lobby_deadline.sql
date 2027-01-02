-- Run against a migrated local DB with the authority helpers in tests/bootstrap.sql
-- and the qualified Standard bot pool. No live API, worker or timer is required.
BEGIN;
DO $test$
DECLARE
  run record;
  occurrence app.collection_scheduled_occurrence;
  source app.deck;
  pack uuid;
  pack_code text := 'Q' || upper(left(md5(gen_random_uuid()::text), 5));
  printing uuid;
  ev uuid;
  subject uuid;
  actor uuid;
  owner_id uuid;
  inv uuid;
  coin uuid;
  op uuid;
  deck_id uuid;
  revision uuid;
  result jsonb;
  holds uuid[];
  inventories uuid[];
  n integer;
BEGIN
  IF has_function_privilege('authenticated', 'app.sweep_collection_event_lifecycle(integer)', 'EXECUTE')
     OR has_function_privilege('authenticated', 'app.backfill_system_event_advanced_ai(uuid,uuid,uuid,integer,boolean)', 'EXECUTE')
     OR has_function_privilege('anon', 'app.read_event_participant_handles(uuid)', 'EXECUTE')
     OR NOT has_function_privilege('authenticated', 'app.read_event_participant_handles(uuid)', 'EXECUTE')
    THEN RAISE EXCEPTION 'Scheduled event capabilities changed'; END IF;
  result := app.select_ai_pool_deck('{"formatKey":"standard","playMode":"collection"}'::jsonb);
  SELECT d.* INTO STRICT source FROM app.deck d
  WHERE d.current_revision_id = (result->>'deckRevisionId')::uuid;
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin';
  -- Give the phantom flight a complete draft mix even on a sparse catalogue.
  SELECT printing_id INTO STRICT printing FROM app.deck_entry
    WHERE revision_id=source.current_revision_id AND printing_id IS NOT NULL LIMIT 1;
  INSERT INTO app.sealed_product(sku_key,set_code,title,product_line,physical_model_kind,
    pack_count,card_count,is_container,msrp_usd_cents,base_price_coins,pack_equivalent_units,recipe_json)
  VALUES ('fixture-'||lower(pack_code),pack_code,'Draft fixture','play_booster','booster_pack',
    1,14,false,500,1000,1,'[{"kind":"fixed_set"}]') RETURNING id INTO pack;
  PERFORM app.upsert_sealed_product_collation(jsonb_build_object(
    'sealedProductId',pack,
    'boosterConfig','{"boosterKey":"play","variants":[{"weight":1,"slots":[{"sheetKey":"common","count":14}]}]}'::jsonb,
    'sheets',jsonb_build_array(jsonb_build_object('sheetKey','common','totalWeight',1,'allowDuplicates',true,
      'entries',jsonb_build_array(jsonb_build_object('printingId',printing,'weight',1))))));
  FOR run IN SELECT * FROM (VALUES
    ('holes', 8, 2, 2, 'running'),
    ('alone', 1, 1, 3, 'running'),
    ('none ready', 2, 0, 0, 'canceled'),
    ('empty', 0, 0, 0, 'canceled'),
    ('organic', 5, 5, 0, 'running'),
    ('limited', 1, 1, 3, 'drafting'),
    ('no pool', 1, 1, 0, 'canceled')
  ) cases(label, entrants, ready, bots, expected) LOOP
    holds := '{}';
    inventories := '{}';
    INSERT INTO app.collection_scheduled_occurrence(
      idempotency_key, event_kind, title, format_key, starts_at,
      entry_coins, burn_coins, min_players, max_players, trophy_title, set_code
    ) VALUES (
      'deadline:' || gen_random_uuid(), CASE WHEN run.label = 'limited' THEN 'friday_night_draft' ELSE 'weekly_swiss' END,
      'Deadline fixture', CASE WHEN run.label = 'limited' THEN 'draft' ELSE 'standard' END,
      clock_timestamp() - interval '1 minute', 50, 10, 4, 8, 'Deadline fixture',
      CASE WHEN run.label = 'limited' THEN pack_code END
    ) RETURNING * INTO occurrence;
    PERFORM app.sweep_collection_event_lifecycle(0);
    SELECT unified_event_id INTO STRICT ev FROM app.collection_scheduled_occurrence
    WHERE id = occurrence.id AND state = 'open' AND unified_event_id IS NOT NULL;

    FOR n IN 1..run.entrants LOOP
      subject := gen_random_uuid();
      actor := gen_random_uuid();
      INSERT INTO auth.users(id) VALUES(subject);
      PERFORM test_fixture.seed_auth_authority(subject, gen_random_uuid());
      INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
        VALUES(actor,subject,'User'||left(md5(subject::text),12),'email_code',now(),'active');
      PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
      INSERT INTO app.asset_owner(account_id,state) VALUES(actor,'active') RETURNING id INTO owner_id;
      inv := app.ensure_inventory(owner_id, coin);
      inventories := array_append(inventories, inv);
      op := gen_random_uuid();
      INSERT INTO app.ledger_operation(id,kind,source_ref,source_scope,actor_account_id,created_at,state)
        VALUES(op,'test',op::text,'test',actor,clock_timestamp(),'pending');
      INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref)
        VALUES(op,inv,'credit',100,'test_seed',op::text);
      UPDATE app.ledger_operation SET state = 'committed' WHERE id = op;
      revision := NULL;
      IF run.label <> 'limited' THEN
        INSERT INTO app.deck(account_id,source_kind,mode,format_id,name,back_id,sleeve_id,dice_id)
          VALUES(actor,'account','collection',source.format_id,source.name,source.back_id,source.sleeve_id,source.dice_id)
          RETURNING id INTO deck_id;
        INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
          VALUES(deck_id,1,now()) RETURNING id INTO revision;
        INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
          SELECT revision,definition_id,printing_id,section,quantity FROM app.deck_entry
          WHERE revision_id = source.current_revision_id;
        UPDATE app.deck_revision SET sealed_at = now() WHERE id = revision;
        UPDATE app.deck SET current_revision_id = revision WHERE id = deck_id;
      END IF;
      result := app.join_event_lobby(ev);
      IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Join failed %',result; END IF;
      IF revision IS NOT NULL THEN
        result := app.select_event_deck(ev, revision);
        IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Deck selection failed %',result; END IF;
      END IF;
      holds := array_append(holds, (SELECT entry_hold_id FROM app.event_participant WHERE event_id = ev AND account_id = actor));
      IF n > run.entrants - run.ready THEN
        result := app.set_event_ready(ev,true);
        IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'Ready failed %',result; END IF;
      END IF;
    END LOOP;

    PERFORM app.read_event_participant_handles(ev);
    PERFORM app.sweep_collection_event_lifecycle(0);
    IF NOT EXISTS (SELECT FROM app.event WHERE id = ev AND state = 'lobby' AND countdown_ends_at IS NULL)
       OR (SELECT count(*) FROM app.asset_hold WHERE id = ANY(holds) AND state = 'held') <> run.entrants
       OR (SELECT count(*) FROM app.event_participant WHERE event_id = ev) <> run.entrants
      THEN RAISE EXCEPTION 'Premature start or settlement %',run.label; END IF;

    IF run.label = 'no pool' THEN
      UPDATE app.ai_system_pool_entry SET active = false WHERE format_key = 'standard' AND active;
    END IF;
    UPDATE app.collection_scheduled_occurrence SET starts_at = now() - interval '31 minutes' WHERE id = occurrence.id;
    UPDATE app.event SET starts_at = now() - interval '31 minutes', lobby_expires_at = now() - interval '1 minute' WHERE id = ev;
    IF run.entrants > 0 AND run.label <> 'limited' THEN
      result := app.set_event_ready(ev,run.ready=0);
      IF result->>'status' IS DISTINCT FROM 'fail' OR app.trigger_event_countdown(ev,true)->>'status' IS DISTINCT FROM 'fail'
        THEN RAISE EXCEPTION 'Late change altered the scheduled roster %',result; END IF;
    END IF;
    -- Reading handles cannot settle a lobby. The lifecycle worker owns the deadline.
    PERFORM app.read_event_participant_handles(ev);
    IF NOT EXISTS (SELECT FROM app.event WHERE id = ev AND state = 'lobby')
      THEN RAISE EXCEPTION 'Read changed scheduled lobby %',run.label; END IF;
    PERFORM app.sweep_collection_event_lifecycle(0);
    IF NOT EXISTS (SELECT FROM app.event WHERE id = ev AND state = run.expected)
      THEN RAISE EXCEPTION 'Wrong state for %: %',run.label,(SELECT state FROM app.event WHERE id = ev); END IF;
    PERFORM app.sweep_collection_event_lifecycle(0);
    SELECT * INTO STRICT occurrence FROM app.collection_scheduled_occurrence WHERE unified_event_id = ev;
    IF occurrence.system_ai_fill_count <> run.bots OR occurrence.human_entrants_at_start <> run.ready
      OR occurrence.unready_kicked_count <> run.entrants - run.ready
      OR occurrence.canceled_zero_humans <> (run.ready = 0)
      OR (SELECT count(*) FROM app.event_participant WHERE event_id = ev AND controller_kind = 'human') <> run.ready
      OR (SELECT count(*) FROM app.event_participant WHERE event_id = ev AND is_system_ai_fill AND ai_tier = 'advanced'
          AND sponsor_account_id IS NULL AND entry_hold_id IS NULL AND is_ready AND seat_index BETWEEN 0 AND 7) <> run.bots
      THEN RAISE EXCEPTION 'Wrong roster or attendance %: %',run.label,occurrence; END IF;
    IF run.label <> 'limited' AND EXISTS (
      SELECT FROM app.event_participant ep WHERE ep.event_id = ev AND ep.is_system_ai_fill
        AND NOT EXISTS (SELECT FROM app.deck d JOIN app.ai_system_pool_entry p ON p.deck_id = d.id
          WHERE d.current_revision_id = ep.deck_revision_id AND p.active AND p.stage2_verified AND p.format_key = 'standard')
    ) THEN RAISE EXCEPTION 'Unqualified bot in %',run.label; END IF;
    IF EXISTS (
      SELECT FROM unnest(holds) WITH ORDINALITY held(id,idx) LEFT JOIN app.asset_hold h ON h.id = held.id
      WHERE h.state IS DISTINCT FROM CASE WHEN run.expected = 'canceled' OR held.idx <= run.entrants - run.ready
        THEN 'released' ELSE 'consumed' END
    ) THEN RAISE EXCEPTION 'Incorrect hold settlement %',run.label; END IF;
    IF EXISTS (
      SELECT FROM unnest(inventories) WITH ORDINALITY a(id,idx) JOIN app.inventory_asset i ON i.id = a.id
      WHERE i.owned_quantity <> CASE WHEN run.expected = 'canceled' OR a.idx <= run.entrants - run.ready
        THEN 100 ELSE 50 END
    ) THEN RAISE EXCEPTION 'Incorrect debit after repeated sweep %',run.label; END IF;
    IF run.expected = 'drafting' AND (SELECT count(*) FROM app.limited_enrollment
        WHERE event_id = occurrence.limited_event_id AND NOT dropped) <> run.ready + run.bots
      THEN RAISE EXCEPTION 'Limited roster differs %',run.label; END IF;
    IF run.expected = 'running' AND (SELECT count(*) FROM app.swiss_registration
        WHERE tournament_id = occurrence.swiss_tournament_id AND NOT dropped) <> run.ready + run.bots
      THEN RAISE EXCEPTION 'Swiss roster differs %',run.label; END IF;
    RAISE NOTICE '%: %, % humans, % AI, % removed',run.label,run.expected,run.ready,run.bots,occurrence.unready_kicked_count;
  END LOOP;
END $test$;
ROLLBACK;
