-- Migration: Accept `native-milestone-v1` facts for `native:land-play` daily quests.
--
-- Migration 20261212001000 unified `native:land-play` emission onto the
-- `native-milestone-v1` schema revision, while the seeded `play-lands-*` rows in
-- `app.quest_definition_revision` still reference the legacy `native-land-play-v1`
-- revision. Keep both existing and newly assigned `Play N lands` daily quests
-- compatible with both revisions without mutating immutable definition rows.
BEGIN;

CREATE OR REPLACE FUNCTION app.quest_fact_revision_matches(
  p_fact_kind text,
  p_expected_revision text,
  p_actual_revision text
) RETURNS boolean
LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $$
  SELECT p_expected_revision = p_actual_revision
    OR (
      p_fact_kind = 'native:land-play'
      AND p_expected_revision = 'native-land-play-v1'
      AND p_actual_revision = 'native-milestone-v1'
    );
$$;

REVOKE ALL ON FUNCTION app.quest_fact_revision_matches(text, text, text) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.quest_fact_revision_matches(text, text, text) TO service_role;

CREATE OR REPLACE FUNCTION app.consume_quest_game_activity(p_game uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE source_game app.game; source_match app.match; cursor_row app.activity_consumer_cursor; event_row app.game_event;
 fact app.game_activity_fact; assignment app.quest_assignment; definition app.quest_definition_revision; actors uuid[];
 progress_value numeric; owner uuid; coin uuid; inventory uuid; operation uuid; reward_receipt app.command_receipt; reward_hash text;
 processed integer:=0; rewarded integer:=0; next_sequence numeric;
BEGIN
 IF current_setting('transaction_isolation')<>'read committed' THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='quest consumption requires read committed retry'; END IF;
 IF p_game IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 1000 THEN RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='bounded game activity batch required'; END IF;
 SELECT * INTO source_game FROM app.game WHERE id=p_game;
 IF source_game.id IS NULL THEN RAISE EXCEPTION USING ERRCODE='23503',MESSAGE='game activity source missing'; END IF;
 SELECT array_agg(account_id ORDER BY account_id) INTO actors FROM app.match_seat WHERE match_id=source_game.match_id AND controller_kind='human';
 PERFORM id FROM app.account WHERE id=ANY(actors) ORDER BY id FOR NO KEY UPDATE;
 INSERT INTO app.activity_consumer_cursor(consumer_key,game_id,last_sequence,revision,initialized) VALUES('quests-v1',p_game,0,0,false) ON CONFLICT(consumer_key,game_id) DO NOTHING;
 SELECT * INTO STRICT cursor_row FROM app.activity_consumer_cursor WHERE consumer_key='quests-v1' AND game_id=p_game FOR NO KEY UPDATE;
 SELECT * INTO STRICT source_game FROM app.game WHERE id=p_game FOR SHARE;
 SELECT * INTO STRICT source_match FROM app.match WHERE id=source_game.match_id FOR SHARE;
 IF EXISTS(SELECT 1 FROM app.match_seat WHERE match_id=source_match.id AND controller_kind='human' AND NOT(account_id=ANY(coalesce(actors,'{}'::uuid[])))) THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='quest participant fence changed'; END IF;
 FOR event_row IN SELECT * FROM app.game_event WHERE game_id=p_game AND (NOT cursor_row.initialized OR sequence>cursor_row.last_sequence) ORDER BY sequence LIMIT p_limit LOOP
 IF source_match.mode='collection' THEN
 FOR fact IN SELECT * FROM app.game_activity_fact WHERE source_event_id=event_row.id ORDER BY account_id,kind,fact_revision,id LOOP
 IF NOT EXISTS(SELECT 1 FROM app.account WHERE id=fact.account_id AND state IN ('active','deletion_pending')) THEN CONTINUE; END IF;
 FOR assignment IN SELECT q.* FROM app.quest_assignment q JOIN app.quest_definition_revision d ON d.id=q.definition_id WHERE q.account_id=fact.account_id AND q.completed_at IS NULL AND q.replaced_by_id IS NULL AND q.assigned_at<=event_row.accepted_at AND d.fact_kind=fact.kind AND app.quest_fact_revision_matches(d.fact_kind,d.fact_schema_revision,fact.fact_revision) ORDER BY q.id FOR NO KEY UPDATE OF q LOOP
 SELECT * INTO STRICT definition FROM app.quest_definition_revision WHERE id=assignment.definition_id;
 progress_value:=least(definition.target,assignment.progress+fact.value);
 IF progress_value=assignment.progress THEN CONTINUE; END IF;
 IF progress_value=definition.target THEN
 reward_hash:=app.auth_json_hash(jsonb_build_object('assignment',assignment.id,'definition',definition.id,'fact',fact.id));
 INSERT INTO app.command_receipt(account_id,principal_key,scope,target_ref,request_ref,payload_hash,state,result_ref)
 VALUES(fact.account_id,'quests:'||fact.account_id::text,'quest_reward_v1',assignment.id::text,assignment.id::text,reward_hash,'pending','') RETURNING * INTO reward_receipt;
 SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id=fact.account_id AND state='active';
 PERFORM app.lock_asset_account_for_write(owner);
 SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key='coin';inventory:=app.ensure_inventory(owner,coin);
 INSERT INTO app.ledger_operation(kind,source_ref,source_scope,actor_account_id,created_at,state) VALUES('quest_reward',assignment.id::text,'quest_reward_v1',fact.account_id,clock_timestamp(),'pending') RETURNING id INTO operation;
 INSERT INTO app.ledger_posting(operation_id,inventory_asset_id,direction,quantity,source_kind,source_ref) VALUES(operation,inventory,'credit',definition.reward_coins,'quest_reward_v1',assignment.id::text);
 UPDATE app.ledger_operation SET state='committed' WHERE id=operation;
 UPDATE app.quest_assignment SET progress=progress_value,completed_at=event_row.accepted_at,reward_source_fact_id=fact.id,reward_operation_id=operation WHERE id=assignment.id;
 UPDATE app.command_receipt SET operation_id=operation WHERE id=reward_receipt.id;
 PERFORM app.finish_account_command(reward_receipt.id,true,jsonb_build_object('resourceId',assignment.id,'factId',fact.id,'coins',definition.reward_coins::text));
 rewarded:=rewarded+1;
 ELSE UPDATE app.quest_assignment SET progress=progress_value WHERE id=assignment.id;
 END IF;
 END LOOP;
 END LOOP;
 END IF;
 processed:=processed+1;next_sequence:=event_row.sequence;
 END LOOP;
 IF processed>0 THEN UPDATE app.activity_consumer_cursor SET initialized=true,last_sequence=next_sequence,revision=revision+1 WHERE id=cursor_row.id; END IF;
 RETURN jsonb_build_object('status','success','data',jsonb_build_object('resourceId',cursor_row.id,'events',processed::text,'rewards',rewarded::text));
END $function$;

CREATE OR REPLACE FUNCTION app.check_quest_reward_source()
 RETURNS trigger
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE q app.quest_assignment; definition app.quest_definition_revision; fact app.game_activity_fact; source_time timestamptz; source_mode text; operation app.ledger_operation; credited numeric;
BEGIN
 SELECT * INTO STRICT q FROM app.quest_assignment WHERE id=NEW.id;
 SELECT * INTO STRICT definition FROM app.quest_definition_revision WHERE id=q.definition_id;
 IF definition.fact_kind IS NULL THEN RETURN NULL; END IF;
 IF q.progress>definition.target OR ((q.completed_at IS NOT NULL)<>(q.progress=definition.target)) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='qualified quest completion must match its capped objective progress'; END IF;
 IF q.completed_at IS NULL THEN
 IF q.reward_operation_id IS NOT NULL OR q.reward_source_fact_id IS NOT NULL THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='unfinished quest cannot have a reward'; END IF;
 RETURN NULL;
 END IF;
 SELECT * INTO fact FROM app.game_activity_fact WHERE id=q.reward_source_fact_id;
 SELECT e.accepted_at,m.mode INTO source_time,source_mode FROM app.game_event e JOIN app.game g ON g.id=e.game_id JOIN app.match m ON m.id=g.match_id WHERE e.id=fact.source_event_id;
 SELECT * INTO operation FROM app.ledger_operation WHERE id=q.reward_operation_id;
 IF fact.id IS NULL OR fact.account_id<>q.account_id OR fact.kind<>definition.fact_kind OR NOT app.quest_fact_revision_matches(definition.fact_kind,definition.fact_schema_revision,fact.fact_revision) OR source_mode<>'collection' OR source_time<q.assigned_at OR q.completed_at IS DISTINCT FROM source_time
 OR operation.id IS NULL OR operation.kind<>'quest_reward' OR operation.source_scope<>'quest_reward_v1' OR operation.source_ref<>q.id::text OR operation.actor_account_id IS DISTINCT FROM q.account_id OR operation.state<>'committed'
 OR NOT EXISTS(SELECT 1 FROM app.command_receipt receipt WHERE receipt.principal_key='quests:'||q.account_id::text AND receipt.scope='quest_reward_v1' AND receipt.target_ref=q.id::text AND receipt.operation_id=q.reward_operation_id AND receipt.state='accepted') THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='quest reward requires its objective, collection fact and accepted accounting source'; END IF;
 SELECT coalesce(sum(p.quantity),0) INTO credited FROM app.ledger_posting p JOIN app.inventory_asset i ON i.id=p.inventory_asset_id JOIN app.asset_owner owner ON owner.id=i.owner_id JOIN app.asset_definition asset ON asset.id=i.asset_definition_id WHERE p.operation_id=operation.id AND p.direction='credit' AND owner.account_id=q.account_id AND asset.currency_key='coin';
 IF credited<>definition.reward_coins OR EXISTS(SELECT 1 FROM app.ledger_posting p JOIN app.inventory_asset i ON i.id=p.inventory_asset_id JOIN app.asset_owner owner ON owner.id=i.owner_id JOIN app.asset_definition asset ON asset.id=i.asset_definition_id WHERE p.operation_id=operation.id AND (p.direction<>'credit' OR owner.account_id IS DISTINCT FROM q.account_id OR asset.currency_key IS DISTINCT FROM 'coin')) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='quest coin posting must equal its pinned reward'; END IF;
 RETURN NULL;
END $function$;

COMMIT;
