-- Local, rollback only. No external HTTP request is committed.
BEGIN;
DO $test$
DECLARE
  actor text;
  item uuid;
  token uuid;
  payload jsonb;
  i integer;
BEGIN
  FOREACH actor IN ARRAY ARRAY['anon','authenticated','service_role','supabase_auth_admin'] LOOP
    IF has_table_privilege(actor,'app.discord_announcement_channel','SELECT,INSERT,UPDATE,DELETE')
       OR has_table_privilege(actor,'app.discord_announcement_delivery','SELECT,INSERT,UPDATE,DELETE')
       OR has_function_privilege(actor,'app.next_discord_announcement()','EXECUTE')
       OR has_function_privilege(actor,'app.enqueue_discord_announcement_wake()','EXECUTE')
       OR has_function_privilege(actor,'app.claim_discord_announcement()','EXECUTE') <> (actor='service_role')
       OR has_function_privilege(actor,'app.finish_discord_announcement(uuid,integer,integer)','EXECUTE') <> (actor='service_role')
    THEN RAISE EXCEPTION 'unexpected Discord access for %',actor; END IF;
  END LOOP;

  DELETE FROM app.discord_announcement_channel;
  DELETE FROM app.system_announcement;
  PERFORM app.publish_system_announcement('prior-news','Old','Still visible in app',
    p_publish_at=>statement_timestamp()-interval '2 days');
  IF app.enqueue_discord_announcement_wake() IS NOT NULL OR
     app.claim_discord_announcement() <> '{"notice":null}'::jsonb THEN
    RAISE EXCEPTION 'disabled channel processed news';
  END IF;

  INSERT INTO app.discord_announcement_channel(enabled_at) VALUES(statement_timestamp()-interval '1 day');
  PERFORM app.publish_system_announcement('expired','Old','Expired',
    p_publish_at=>statement_timestamp()-interval '3 hours',p_expires_at=>statement_timestamp()-interval '1 hour');
  item := app.publish_system_announcement('planned','Draft','Private',
    p_publish_at=>statement_timestamp()+interval '1 week');
  PERFORM app.upsert_crucible_scheduled_release('discord-muted','ban_update','Silent','Hidden',NULL,
    now()-interval '1 hour',now()-interval '1 hour','{}',false);
  IF app.next_discord_announcement() IS NOT NULL THEN RAISE EXCEPTION 'ineligible notice'; END IF;

  SET LOCAL ROLE service_role;
  PERFORM app.publish_system_announcement('planned','Site update','New today');
  payload := app.claim_discord_announcement()->'notice';
  token := (payload->>'claim')::uuid;
  IF token IS NULL OR payload <> jsonb_build_object('claim',token,'title','Site update',
      'summary','New today','effectiveAt',NULL,'closesAt',NULL) THEN
    RAISE EXCEPTION 'unexpected public payload';
  END IF;
  IF app.finish_discord_announcement(token,200,NULL) <> 'sent' OR
     app.finish_discord_announcement(token,503,NULL) <> 'stale' THEN
    RAISE EXCEPTION 'delivery result overwritten';
  END IF;
  RESET ROLE;
  UPDATE app.discord_announcement_channel SET available_at=statement_timestamp();
  IF app.next_discord_announcement() IS NOT NULL OR
     EXISTS (SELECT FROM app.system_announcement_seen WHERE announcement_id=item) THEN
    RAISE EXCEPTION 'duplicate delivery or consumed player receipt';
  END IF;

  INSERT INTO app.system_announcement(event_key,kind,title,summary,expires_at)
    VALUES ('supply-vote:delivery-test','supply_vote','Voting','Vote now',statement_timestamp()+interval '2 hours')
    RETURNING id INTO item;
  payload := app.claim_discord_announcement()->'notice';
  token := (payload->>'claim')::uuid;
  IF (payload->>'closesAt')::bigint IS DISTINCT FROM floor(extract(epoch FROM statement_timestamp()+interval '2 hours'))::bigint
     OR app.finish_discord_announcement(token,429,145) <> 'retry' THEN RAISE EXCEPTION 'ballot delivery'; END IF;
  PERFORM app.publish_system_announcement('next-news','Next','More');
  IF app.next_discord_announcement() IS NOT NULL OR
     (SELECT available_at FROM app.discord_announcement_channel) <> statement_timestamp()+interval '145 seconds'
    THEN RAISE EXCEPTION 'channel rate limit'; END IF;
  UPDATE app.discord_announcement_channel SET available_at=statement_timestamp();
  UPDATE app.discord_announcement_delivery SET retry_at=statement_timestamp() WHERE announcement_id=item;
  DELETE FROM app.system_announcement WHERE id=item;
  payload := app.claim_discord_announcement()->'notice';
  IF payload->>'title' IS DISTINCT FROM 'Next' THEN RAISE EXCEPTION 'canceled retry'; END IF;
  UPDATE app.discord_announcement_channel SET available_at=statement_timestamp();
  IF app.next_discord_announcement() IS NOT NULL THEN RAISE EXCEPTION 'unconfirmed attempt replayed'; END IF;

  item := app.publish_system_announcement('retry-news','Retry','Network failure');
  FOR i IN 1..6 LOOP
    token := (app.claim_discord_announcement()#>>'{notice,claim}')::uuid;
    IF token IS NULL OR app.finish_discord_announcement(token,503,NULL) <>
        (CASE WHEN i=6 THEN 'failed' ELSE 'retry' END) THEN RAISE EXCEPTION 'retry %',i; END IF;
    UPDATE app.discord_announcement_channel SET available_at=statement_timestamp();
    IF app.next_discord_announcement() IS NOT NULL THEN RAISE EXCEPTION 'missing backoff'; END IF;
    UPDATE app.discord_announcement_delivery SET retry_at=statement_timestamp()
      WHERE announcement_id=item AND state='retry';
  END LOOP;
  IF app.next_discord_announcement() IS NOT NULL THEN RAISE EXCEPTION 'retry limit bypassed'; END IF;
END $test$;
ROLLBACK;
