-- Run on a migrated local database with the authority helpers in tests/bootstrap.sql.
BEGIN;
DO $test$
DECLARE
  kit app.sealed_product;
  w app.collection_wildcard_pool;
  o app.collection_scheduled_occurrence;
  e app.event;
  subject uuid;
  actor uuid;
  result jsonb;
  occ_key text;
  n integer;
  pick record;
  item uuid;
  view_json jsonb;
  tries integer;
  inv uuid;
  owner_id uuid;
  coin uuid;
  op uuid;
BEGIN
  IF has_function_privilege('anon','app.submit_phantom_action(uuid,uuid[],jsonb,uuid)','EXECUTE')
     OR has_function_privilege('authenticated','app.submit_native_ai_draft_pick(uuid,uuid,uuid[],uuid)','EXECUTE')
     OR NOT has_function_privilege('authenticated','app.submit_phantom_action(uuid,uuid[],jsonb,uuid)','EXECUTE')
     OR (SELECT count(*) FROM app.collection_wildcard_pool WHERE enabled AND set_code_mode IN ('chaos','mystery'))<>3
    THEN RAISE EXCEPTION 'unexpected phantom permissions or pool'; END IF;
  -- Replaying an existing calendar after a pool change must not add a
  -- second wildcard to any day, including the paired free flight.
  PERFORM app.materialize_collection_calendar_horizon(60);
  PERFORM app.materialize_collection_calendar_horizon(60);
  IF EXISTS (SELECT FROM app.collection_scheduled_occurrence
    WHERE idempotency_key LIKE 'wildcard:%' AND starts_at > now()
    GROUP BY split_part(idempotency_key,':',3) HAVING count(*) > 1)
    THEN RAISE EXCEPTION 'duplicate weekly wildcard'; END IF;
  IF NOT EXISTS (SELECT FROM app.phantom_prerelease_kits()) OR EXISTS (
    SELECT FROM app.phantom_prerelease_kits() k
    WHERE k.title ILIKE '%set of %' OR k.title NOT ILIKE '%prerelease%' OR NOT k.active
  ) THEN RAISE EXCEPTION 'invalid kit candidates'; END IF;
  -- Exercise every standard kit, including sets whose nominal draft
  -- products also contain toppers, promo packs or specialized boosters.
  FOR kit IN SELECT * FROM app.phantom_prerelease_kits() WHERE authored_contents_json IS NULL LOOP
    SELECT sum((c->>'quantity')::integer) INTO n
    FROM unnest(app.phantom_kit_boosters(kit)) pack
    CROSS JOIN LATERAL jsonb_array_elements(
      app.draw_sealed_product_v1(pack,app.new_pack_seed_v1())->'contents') c;
    IF coalesce(n,0) < 40 OR cardinality(app.phantom_kit_boosters(kit)) <> kit.pack_count THEN
      RAISE EXCEPTION 'invalid prerelease pool for %',kit.sku_key;
    END IF;
    IF kit.set_code='TDM' AND NOT EXISTS (
      SELECT FROM app.sealed_product sp WHERE sp.id=(app.phantom_kit_boosters(kit))[1]
      AND sp.booster_config_json->>'boosterKey' = 'prerelease-'||split_part(kit.sku_key,'-',-1)
    ) THEN RAISE EXCEPTION 'wrong seeded pack for %',kit.sku_key; END IF;
  END LOOP;
  FOR w IN SELECT * FROM app.collection_wildcard_pool WHERE enabled AND set_code_mode IN ('chaos','mystery') LOOP
    IF w.required_product_qty <> 0 OR w.required_product_kind IS NOT NULL THEN RAISE EXCEPTION 'keeper'; END IF;
    occ_key := 'wildcard:'||w.pool_key||':'||gen_random_uuid();
    INSERT INTO app.collection_scheduled_occurrence
      (idempotency_key,event_kind,title,format_key,set_code,starts_at,entry_coins,burn_coins,min_players,max_players,trophy_title)
    VALUES (occ_key,w.event_kind,w.title,w.format_key,app.pick_weekly_limited_set(w.set_code_mode,1,current_date,w.pool_key),
      clock_timestamp()-interval '1 minute',w.entry_coins,0,2,8,w.trophy_title);
    PERFORM app.sweep_collection_event_lifecycle(0);
    IF (SELECT count(*) FROM app.collection_scheduled_occurrence WHERE idempotency_key IN (occ_key,'open:'||occ_key) AND state='open') <> 2
      THEN RAISE EXCEPTION 'missing flight'; END IF;
    FOR o IN SELECT * FROM app.collection_scheduled_occurrence WHERE idempotency_key IN (occ_key,'open:'||occ_key) LOOP
      SELECT * INTO STRICT e FROM app.event WHERE id=o.unified_event_id;
      IF e.required_sealed_product_id IS NOT NULL OR e.required_product_qty <> 0 OR e.origin <> 'system_scheduled'
         OR e.phantom_product_id IS NOT NULL OR e.pack_mix_label IS NOT NULL OR e.play_mode <> o.play_mode
         OR (e.play_mode='open' AND (e.system_entry_coins<>0 OR e.is_ranked OR e.limited_ownership<>'open_free'))
         OR (e.play_mode='collection' AND (e.system_entry_coins<>600 OR e.limited_ownership<>'system_phantom'))
        THEN RAISE EXCEPTION 'incorrect flight %',e.title; END IF;
      FOR n IN 1..2 LOOP
        subject:=gen_random_uuid(); actor:=gen_random_uuid();
        INSERT INTO auth.users(id) VALUES(subject);
        PERFORM test_fixture.seed_auth_authority(subject,gen_random_uuid());
        INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state)
          VALUES(actor,subject,'User'||left(md5(subject::text),12),'email_code',now(),'active');
        PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
        INSERT INTO app.asset_owner(account_id,state) VALUES(actor,'active') RETURNING id INTO owner_id;
        IF e.play_mode='collection' THEN
          SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key='coin';
          inv:=app.ensure_inventory(owner_id,coin);
          op:=gen_random_uuid();
          INSERT INTO app.ledger_operation(id,kind,source_ref,source_scope,actor_account_id,created_at,state)
            VALUES(op,'test',op::text,'test',actor,clock_timestamp(),'pending');
          INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref)
            VALUES(op,inv,'credit',600,'test_seed',op::text);
          UPDATE app.ledger_operation SET state='committed' WHERE id=op;
        END IF;
        result:=app.join_event_lobby(e.id,NULL,NULL);
        IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'join failed % %',e.play_mode,result; END IF;
        IF app.phantom_seat_view(e.id) IS NOT NULL THEN RAISE EXCEPTION 'early reveal'; END IF;
      END LOOP;
      UPDATE app.collection_scheduled_occurrence SET starts_at=now()-interval '31 minutes' WHERE id=o.id;
      UPDATE app.event SET starts_at=now()-interval '31 minutes',lobby_expires_at=now()-interval '1 minute' WHERE id=e.id;
      PERFORM app.sweep_collection_event_lifecycle(0);
      SELECT * INTO STRICT e FROM app.event WHERE id=o.unified_event_id;
      IF e.state NOT IN ('drafting','deckbuilding') THEN RAISE EXCEPTION 'wrong phase % %',e.play_mode,e.state; END IF;
      IF app.read_event_participant_handles(e.id)->'data'->'phantom' IS DISTINCT FROM app.phantom_seat_view(e.id) THEN RAISE EXCEPTION 'seat view missing'; END IF;
      IF w.format_key='draft' THEN
        IF (SELECT count(*) FROM app.event_draft_pack WHERE event_id=e.id) <> 6 OR
           (SELECT count(*) FROM app.event_draft_pack WHERE event_id=e.id AND awaiting_pick) <> 2 OR
           (w.set_code_mode='chaos' AND (SELECT count(DISTINCT phantom_product_id) FROM app.event_draft_pack WHERE event_id=e.id) <> 6) THEN
          RAISE EXCEPTION 'wrong draft packs';
        END IF;
        IF w.set_code_mode='mystery' AND (
          EXISTS (
            SELECT 1 FROM app.event_draft_pack
            WHERE event_id=e.id AND pack_number=1 AND phantom_product_id IS DISTINCT FROM e.phantom_product_id
          ) OR EXISTS (
            SELECT pack_number FROM app.event_draft_pack
            WHERE event_id=e.id
            GROUP BY pack_number
            HAVING count(DISTINCT phantom_product_id) <> 1
          )
        ) THEN
          RAISE EXCEPTION 'draft product mismatch';
        END IF;
      ELSE
        SELECT * INTO STRICT kit FROM app.phantom_prerelease_kits() WHERE id=e.phantom_product_id;
        IF e.pack_mix_label IS DISTINCT FROM kit.title OR EXISTS (
          SELECT FROM app.event_participant ep WHERE ep.event_id=e.id AND
            (SELECT coalesce(sum(quantity),0) FROM app.event_card_pool
             WHERE participant_id=ep.id AND source_kind='sealed') < 40
        ) THEN RAISE EXCEPTION 'missing shared kit or incomplete pool'; END IF;
        FOR pick IN SELECT a.auth_subject FROM app.event_participant ep JOIN app.account a ON a.id=ep.account_id
          WHERE ep.event_id=e.id LOOP
          PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(pick.auth_subject)::text,true);
          IF app.phantom_seat_view(e.id)->>'label' IS DISTINCT FROM kit.title THEN RAISE EXCEPTION 'kit mismatch'; END IF;
        END LOOP;
      END IF;
      view_json := app.phantom_seat_view(e.id);
      IF view_json IS NULL OR app.phantom_seat_view(e.id) IS DISTINCT FROM view_json THEN RAISE EXCEPTION 'unstable view'; END IF;
      IF w.format_key='draft' THEN
        SELECT di.id INTO STRICT item FROM app.event_draft_item di JOIN app.event_draft_pack dp ON dp.id=di.pack_id
          JOIN app.event_participant ep ON ep.id=dp.holder_participant_id
          WHERE dp.event_id=e.id AND dp.awaiting_pick AND ep.account_id<>actor LIMIT 1;
        IF app.submit_phantom_action(e.id,ARRAY[item])->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'cross-seat pick'; END IF;
        tries := 0;
        LOOP
          SELECT a.auth_subject,dp.id INTO pick FROM app.event_draft_pack dp
            JOIN app.event_participant ep ON ep.id=dp.holder_participant_id
            JOIN app.account a ON a.id=ep.account_id
            WHERE dp.event_id=e.id AND dp.awaiting_pick ORDER BY ep.seat_index LIMIT 1;
          EXIT WHEN NOT FOUND;
          tries:=tries+1;
          IF tries>140 THEN RAISE EXCEPTION 'draft stuck'; END IF;
          PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(pick.auth_subject)::text,true);
          item := (app.phantom_seat_view(e.id)->'pack'->0->>'id')::uuid;
          result:=app.submit_phantom_action(e.id,ARRAY[item]);
          IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'pick failed %',result; END IF;
        END LOOP;
        IF (SELECT state FROM app.event WHERE id=e.id) <> 'deckbuilding' OR tries<70 THEN RAISE EXCEPTION 'draft stalled %',tries; END IF;
      END IF;
      IF app.submit_phantom_action(e.id,ARRAY[gen_random_uuid()],'{}')->>'status' IS DISTINCT FROM 'fail' THEN RAISE EXCEPTION 'foreign pool item'; END IF;
      result:=app.submit_phantom_action(e.id,ARRAY(SELECT (c->>'id')::uuid FROM jsonb_array_elements(app.phantom_seat_view(e.id)->'pool') c LIMIT 23),'{"Island":17}');
      IF result->>'status' IS DISTINCT FROM 'success' THEN RAISE EXCEPTION 'submit failed %',result; END IF;
      SELECT a.auth_subject INTO STRICT subject FROM app.event_participant ep JOIN app.account a ON a.id=ep.account_id
        WHERE ep.event_id=e.id AND ep.deck_revision_id IS NULL;
      PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
      result:=app.submit_phantom_action(e.id,ARRAY(SELECT (c->>'id')::uuid FROM jsonb_array_elements(app.phantom_seat_view(e.id)->'pool') c LIMIT 23),'{"Island":17}');
      IF result->>'status' IS DISTINCT FROM 'success' OR (SELECT state FROM app.event WHERE id=e.id)<>'running'
        THEN RAISE EXCEPTION 'failed to start %',result; END IF;

      -- System-pool decks have no library owner. Only the registered human can
      -- rebuild one, after finishing their pairing and before the next round.
      UPDATE app.event_pairing SET state='completed',winner_participant_id=participant_a_id,completed_at=now()
        WHERE event_id=e.id AND round_number=1;
      view_json:=app.read_event_participant_handles(e.id)#>'{data,limitedDeck}';
      IF view_json->>'revisionId' IS NULL OR
        (view_json->>'editMinimum')::int IS DISTINCT FROM 40
        THEN RAISE EXCEPTION 'unexpected phantom editing permission for %',e.title; END IF;
      result:=app.submit_tournament_deck(e.id,1,(view_json->>'revisionId')::uuid,
        ARRAY(SELECT (c->>'id')::uuid FROM jsonb_array_elements(view_json->'cards') c
          WHERE c#>>'{definition,name}' NOT IN ('Island','Plains','Mountain','Swamp','Forest') LIMIT 20),
        '{"Island":40}','{}');
      IF result->>'status' IS DISTINCT FROM 'success' OR result#>>'{data,deckRevisionId}'=view_json->>'revisionId'
        THEN RAISE EXCEPTION 'phantom edit failed %',result; END IF;
      RAISE NOTICE 'verified % % %',w.title,o.play_mode,e.pack_mix_label;
    END LOOP;
  END LOOP;
END $test$;
ROLLBACK;
