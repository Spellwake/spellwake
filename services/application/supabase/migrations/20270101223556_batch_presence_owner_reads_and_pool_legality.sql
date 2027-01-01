BEGIN;
SET LOCAL lock_timeout = '2s';

-- Retain the last observation even on sign-out. A DELETE would allow an
-- in-flight batch on another machine to resurrect an older status.
ALTER TABLE app.account_presence
  DROP CONSTRAINT account_presence_status_check,
  ADD CONSTRAINT account_presence_status_check CHECK (status IN ('online','away','offline')) NOT VALID;
-- Existing rows satisfied the stricter constraint. Keep the table closed to
-- runtime roles, including the worker (which can only call the bounded RPC).
ALTER TABLE app.account_presence ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_presence FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_presence FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.report_my_presence(p_status text)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
BEGIN
  IF p_status IS NULL OR p_status NOT IN ('online','away','offline') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('status','invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  INSERT INTO app.account_presence AS old (account_id,status,updated_at)
  VALUES (actor,p_status,statement_timestamp())
  ON CONFLICT (account_id) DO UPDATE
    SET status=excluded.status, updated_at=excluded.updated_at
    WHERE old.updated_at < excluded.updated_at
       OR (old.updated_at = excluded.updated_at AND excluded.status = 'offline');
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('accountId',actor,'status',p_status));
END $$;

-- A read for normal heartbeats. Obtain the observation time from the same
-- clock as legacy callers and synchronous offline writes, never from a client.
CREATE FUNCTION app.check_my_presence(p_offline boolean)
RETURNS jsonb LANGUAGE plpgsql VOLATILE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  ack jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  IF p_offline AND authority->'data'->>'accountId' IS NOT NULL THEN
    ack := app.report_my_presence('offline');
    IF ack->>'status' IS DISTINCT FROM 'success' THEN RETURN ack; END IF;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','observed_at',statement_timestamp()));
END $$;

-- Only the backend can test a local candidate against the private watermark.
-- Validate the original session again, including retirement, grant, refresh
-- revocation and JWT expiry. A replacement session cannot revive an old one.
CREATE FUNCTION app.live_presence_updates(p_updates jsonb)
RETURNS TABLE(account_id uuid,status text,observed_at timestamptz)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF jsonb_typeof(p_updates) IS DISTINCT FROM 'array' OR jsonb_array_length(p_updates) > 512 THEN
    RAISE EXCEPTION 'invalid presence batch' USING ERRCODE = '22023';
  END IF;
  RETURN QUERY
  SELECT DISTINCT ON (u.account_id) u.account_id,u.status,u.observed_at
  FROM jsonb_to_recordset(p_updates) AS u(account_id uuid,status text,observed_at timestamptz,
                                         session_id uuid,expires_at bigint)
  JOIN app.account a ON a.id=u.account_id AND a.state='active'
  LEFT JOIN app.account_presence old ON old.account_id=u.account_id
  WHERE u.status IN ('online','away')
    AND u.observed_at BETWEEN statement_timestamp()-interval '90 seconds' AND statement_timestamp()
    AND (old.updated_at IS NULL OR old.updated_at < u.observed_at)
    AND u.expires_at > extract(epoch FROM clock_timestamp())
    AND app.read_auth_session_authority(a.auth_subject,u.session_id)->>'method'=a.sign_in_method
  ORDER BY u.account_id,u.observed_at DESC;
END $$;

CREATE FUNCTION app.flush_account_presence(p_updates jsonb)
RETURNS integer LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET lock_timeout = '1s' AS $$
DECLARE written integer;
BEGIN
  INSERT INTO app.account_presence AS old (account_id,status,updated_at)
  SELECT account_id,status,observed_at FROM app.live_presence_updates(p_updates) ORDER BY account_id
  ON CONFLICT (account_id) DO UPDATE
    SET status=excluded.status, updated_at=excluded.updated_at
    WHERE old.updated_at < excluded.updated_at;
  GET DIAGNOSTICS written = ROW_COUNT;
  RETURN written;
END $$;

REVOKE ALL ON FUNCTION app.check_my_presence(boolean),app.flush_account_presence(jsonb),app.live_presence_updates(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.check_my_presence(boolean) TO authenticated;
GRANT EXECUTE ON FUNCTION app.flush_account_presence(jsonb),app.live_presence_updates(jsonb) TO service_role;

-- Hash only rows on the requested page, with exactly the caller's RLS and
-- filters. xmin is an equality marker for a short-lived entry, never an
-- ordering key. Validation and an optional fill share a single snapshot.
CREATE FUNCTION app.read_my_page_projection(p_page text,p_after uuid,p_limit integer,
  p_format uuid,p_season uuid,p_fill boolean)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid;
  today text;
  dependencies jsonb;
  context jsonb;
  result jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  actor := (authority->'data'->>'accountId')::uuid;
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_page IS NULL
     OR p_page NOT IN ('inventory','cosmetics','quests','ranks') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));
  END IF;
  CASE p_page
  WHEN 'inventory' THEN
    -- Posting, hold-line and hold-state fences already advance the asset
    -- revision. Include definition and visible sealed-product edits as well.
    WITH page AS MATERIALIZED (
      SELECT i.id,i.xmin::text AS stamp,i.revision,i.asset_definition_id
      FROM app.asset_owner o JOIN app.inventory_asset i ON i.owner_id=o.id
      WHERE o.account_id=actor AND i.owned_quantity>0 AND (p_after IS NULL OR i.id>p_after)
      ORDER BY i.id LIMIT p_limit
    )
    SELECT jsonb_agg(jsonb_build_array(i.id,i.stamp,i.revision,d.xmin::text,
      sp.title,sp.set_code,sp.product_line,sp.physical_model_kind) ORDER BY i.id)
    INTO dependencies FROM page i JOIN app.asset_definition d ON d.id=i.asset_definition_id
    LEFT JOIN app.sealed_product sp ON sp.id=d.sealed_product_id;
  WHEN 'cosmetics' THEN
    SELECT jsonb_agg(jsonb_build_array(c.id,c.stamp,
      EXISTS(SELECT FROM app.cosmetic_grant g WHERE g.account_id=actor AND g.cosmetic_id=c.id AND g.state='active'),
      EXISTS(SELECT FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id)) ORDER BY c.id)
    INTO dependencies FROM (
      SELECT id,xmin::text AS stamp FROM app.cosmetic
      WHERE state='active' AND display_name IS NOT NULL AND (p_after IS NULL OR id>p_after)
      ORDER BY id LIMIT p_limit
    ) c;
  WHEN 'quests' THEN
    today := to_char(statement_timestamp() AT TIME ZONE 'UTC','YYYY-MM-DD');
    SELECT jsonb_build_array(today,
      (SELECT s.xmin::text FROM app.daily_quest_state s WHERE s.account_id=actor AND s.utc_day=today),
      jsonb_agg(jsonb_build_array(q.id,q.definition_id,q.source_day,q.assigned_at,q.progress,
        q.completed_at,q.replaced_by_id,d.id,d.definition_key,d.revision,d.objective_ref,d.target,d.reward_coins) ORDER BY q.id))
    INTO dependencies FROM (
      SELECT id,definition_id,source_day,assigned_at,progress,completed_at,replaced_by_id
      FROM app.quest_assignment
      WHERE account_id=actor AND (p_after IS NULL OR id>p_after) ORDER BY id LIMIT p_limit
    ) q LEFT JOIN app.quest_definition_revision d ON d.id=q.definition_id;
  WHEN 'ranks' THEN
    SELECT jsonb_agg(jsonb_build_array(r.id,r.format_id,r.season_id,r.tier,r.rating,r.revision,r.finalized) ORDER BY r.id) INTO dependencies
    FROM (
      SELECT id,format_id,season_id,tier,rating,revision,finalized FROM app.rank
      WHERE account_id=actor AND (p_after IS NULL OR id>p_after)
        AND (p_format IS NULL OR format_id=p_format) AND (p_season IS NULL OR season_id=p_season)
      ORDER BY id LIMIT p_limit
    ) r;
  END CASE;
  context := jsonb_build_object('session',authority->'data','version',
    encode(sha256(convert_to(coalesce(dependencies,'[]'::jsonb)::text,'UTF8')),'hex'));
  IF p_fill THEN
    result := CASE p_page
      WHEN 'inventory' THEN app.read_my_inventory_page(p_after,p_limit)
      WHEN 'cosmetics' THEN app.read_my_cosmetic_catalogue(p_after,p_limit)
      WHEN 'quests' THEN app.read_my_quests(p_after,p_limit)
      WHEN 'ranks' THEN app.read_my_ranks(p_after,p_limit,p_format,p_season)
    END;
    IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
    context := context || jsonb_build_object('projection',result->'data');
  END IF;
  RETURN jsonb_build_object('status','success','data',context);
END $$;
REVOKE ALL ON FUNCTION app.read_my_page_projection(text,uuid,integer,uuid,uuid,boolean)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_page_projection(text,uuid,integer,uuid,uuid,boolean) TO authenticated;

-- A private checkpoint doubles as a shadow pool. Only the final statement
-- publishes changes. Cancellation, timeout and lost HTTP replies can never
-- expose an incomplete page or require the client to remember a cursor.
CREATE TABLE app.ai_pool_reconcile_stage (
  LIKE app.ai_system_pool_entry,
  PRIMARY KEY (deck_id),
  source_version text NOT NULL,
  deck_version text NOT NULL,
  rule_version jsonb NOT NULL
);
CREATE TABLE app.ai_pool_rule_generation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  generation bigint NOT NULL
);
ALTER TABLE app.ai_pool_reconcile_stage ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_pool_reconcile_stage FORCE ROW LEVEL SECURITY;
ALTER TABLE app.ai_pool_rule_generation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_pool_rule_generation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.ai_pool_reconcile_stage,app.ai_pool_rule_generation
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- Never wait on another publisher's generation row while holding card locks.
-- A transaction that cannot reuse a counter contributes a new summand.
CREATE FUNCTION app.advance_ai_pool_rule_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  UPDATE app.ai_pool_rule_generation SET generation=generation+1
  WHERE id=(SELECT id FROM app.ai_pool_rule_generation LIMIT 1 FOR UPDATE SKIP LOCKED);
  IF NOT FOUND THEN
    INSERT INTO app.ai_pool_rule_generation(generation) VALUES(1);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_ai_pool_rule_generation()
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE TRIGGER ai_pool_card_generation
  AFTER INSERT OR DELETE OR TRUNCATE OR UPDATE OF stage2_playable,name,is_game_changer ON app.card_definition
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_ai_pool_rule_generation();
DO $triggers$
DECLARE source text;
BEGIN
  FOREACH source IN ARRAY ARRAY['card_legality','legality_revision','format_card_points',
      'canlander_points_sync_run','commander_bracket_manifest','format']
  LOOP
    EXECUTE format('CREATE TRIGGER ai_pool_rule_generation AFTER INSERT OR UPDATE OR DELETE OR TRUNCATE
      ON app.%I FOR EACH STATEMENT EXECUTE FUNCTION app.advance_ai_pool_rule_generation()',source);
  END LOOP;
END $triggers$;

-- Also fence a scheduled revision becoming effective without a write.
CREATE FUNCTION app.ai_pool_rule_version(p_commander_legality uuid)
RETURNS jsonb LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  SELECT jsonb_build_array(p_commander_legality,
    (SELECT coalesce(sum(generation),0) FROM app.ai_pool_rule_generation),
    (SELECT extract(epoch FROM max(effective_at)) FROM app.legality_revision
     WHERE effective_at<=statement_timestamp()))
$$;
REVOKE ALL ON FUNCTION app.ai_pool_rule_version(uuid)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- Reuse the deployed Commander manifest, stage-2 and format-specific
-- rules. Scope every pool scan (including both prune updates) to one set
-- of deck IDs. Fail the migration if the expected query shapes change.
DO $migration$
DECLARE
  prune text := (SELECT prosrc FROM pg_proc WHERE oid='app.prune_illegal_ai_system_pool_decks(uuid,uuid)'::regprocedure);
  reconcile text := (SELECT prosrc FROM pg_proc WHERE oid='app.reconcile_ai_system_pool_legality(uuid)'::regprocedure);
  call_site text := 'app.prune_illegal_ai_system_pool_decks(fmt.id, latest_rev)';
BEGIN
  IF cardinality(string_to_array(prune,'e.active')) <> 3
     OR cardinality(string_to_array(reconcile,'e.active')) <> 4
     OR cardinality(string_to_array(reconcile,call_site)) <> 2 THEN
    RAISE EXCEPTION 'unexpected pool reconciliation query';
  END IF;
  prune := replace(prune,'app.ai_system_pool_entry','app.ai_pool_reconcile_stage');
  reconcile := replace(reconcile,'app.ai_system_pool_entry','app.ai_pool_reconcile_stage');
  prune := replace(prune,'e.active','e.active AND e.deck_id = ANY(p_decks)');
  reconcile := replace(reconcile,'e.active','e.active AND e.deck_id = ANY(p_decks)');
  reconcile := replace(reconcile,call_site,'app.prune_ai_pool_page(fmt.id,latest_rev,p_decks)');
  EXECUTE format('CREATE FUNCTION app.prune_ai_pool_page(p_format_id uuid,p_legality_revision_id uuid,p_decks uuid[])
    RETURNS integer LANGUAGE plpgsql SECURITY INVOKER SET search_path = %L AS %L','',prune);
  EXECUTE format('CREATE FUNCTION app.reconcile_ai_pool_page(p_commander_legality uuid,p_decks uuid[])
    RETURNS jsonb LANGUAGE plpgsql SECURITY INVOKER SET search_path = %L AS %L','',reconcile);
END $migration$;
REVOKE ALL ON FUNCTION app.prune_ai_pool_page(uuid,uuid,uuid[]),app.reconcile_ai_pool_page(uuid,uuid[])
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- One short transaction per page. Only a fresh invocation (NULL cursor)
-- can resume a lost response or restart after the pinned inputs have changed.
CREATE FUNCTION app.reconcile_ai_system_pool_legality_page(p_commander_legality uuid,p_after uuid,p_limit integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET lock_timeout = '2s' AS $$
DECLARE
  decks uuid[];
  checkpoint uuid;
  pinned jsonb;
  current_rules jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 32 THEN
    RAISE EXCEPTION 'invalid reconciliation limit' USING ERRCODE = '22023';
  END IF;
  IF NOT pg_try_advisory_xact_lock(183025276,1) THEN
    RAISE EXCEPTION 'pool reconciliation busy' USING ERRCODE = '55P03';
  END IF;
  current_rules := app.ai_pool_rule_version(p_commander_legality);
  SELECT deck_id,rule_version INTO checkpoint,pinned
    FROM app.ai_pool_reconcile_stage ORDER BY deck_id DESC LIMIT 1;
  IF p_after IS NOT NULL AND (checkpoint IS DISTINCT FROM p_after OR pinned IS DISTINCT FROM current_rules) THEN
    RAISE EXCEPTION 'pool checkpoint changed' USING ERRCODE = '40001';
  END IF;
  IF p_after IS NULL AND checkpoint IS NOT NULL AND (pinned IS DISTINCT FROM current_rules OR EXISTS (
    SELECT FROM app.ai_pool_reconcile_stage s
    FULL JOIN (SELECT e.deck_id,e.xmin::text AS source_version,d.xmin::text AS deck_version
               FROM app.ai_system_pool_entry e JOIN app.deck d ON d.id=e.deck_id
               WHERE e.active AND e.deck_id<=checkpoint) live USING(deck_id)
    WHERE s.source_version IS DISTINCT FROM live.source_version OR s.deck_version IS DISTINCT FROM live.deck_version
  )) THEN
    DELETE FROM app.ai_pool_reconcile_stage;
    checkpoint := NULL;
  END IF;

  WITH staged AS (
    INSERT INTO app.ai_pool_reconcile_stage
    SELECT e.*,e.xmin::text,d.xmin::text,current_rules
    FROM app.ai_system_pool_entry e JOIN app.deck d ON d.id=e.deck_id
    WHERE e.active AND (checkpoint IS NULL OR e.deck_id>checkpoint)
    ORDER BY e.deck_id LIMIT p_limit
    RETURNING deck_id
  ) SELECT array_agg(deck_id ORDER BY deck_id) INTO decks FROM staged;
  IF decks IS NOT NULL THEN
    PERFORM app.reconcile_ai_pool_page(p_commander_legality,decks);
    checkpoint := decks[cardinality(decks)];
  END IF;
  IF cardinality(decks)=p_limit THEN
    RETURN jsonb_build_object('nextCursor',checkpoint);
  END IF;

  -- Sealed deck entries are immutable. Fence changes of the selected deck
  -- revision and every live pool row before the single atomic publication.
  PERFORM e.deck_id FROM app.ai_system_pool_entry e JOIN app.deck d ON d.id=e.deck_id
    WHERE e.active ORDER BY e.deck_id FOR UPDATE OF e NOWAIT FOR SHARE OF d NOWAIT;
  IF EXISTS (
    SELECT FROM app.ai_pool_reconcile_stage s
    FULL JOIN (SELECT e.deck_id,e.xmin::text AS source_version,d.xmin::text AS deck_version
               FROM app.ai_system_pool_entry e JOIN app.deck d ON d.id=e.deck_id WHERE e.active) live USING(deck_id)
    WHERE s.source_version IS DISTINCT FROM live.source_version OR s.deck_version IS DISTINCT FROM live.deck_version
  ) THEN
    RAISE EXCEPTION 'pool changed during reconciliation' USING ERRCODE = '40001';
  END IF;
  UPDATE app.ai_system_pool_entry e
    SET active=s.active,stage2_verified=s.stage2_verified,deactivation_reason=s.deactivation_reason,
        legality_revision_id=s.legality_revision_id,points_total=s.points_total,
        game_changer_count=s.game_changer_count,commander_bracket=s.commander_bracket,
        tier=s.tier,updated_at=s.updated_at
    FROM app.ai_pool_reconcile_stage s
    WHERE e.deck_id=s.deck_id AND
      (e.active,e.stage2_verified,e.deactivation_reason,e.legality_revision_id,e.points_total,
       e.game_changer_count,e.commander_bracket,e.tier) IS DISTINCT FROM
      (s.active,s.stage2_verified,s.deactivation_reason,s.legality_revision_id,s.points_total,
       s.game_changer_count,s.commander_bracket,s.tier);
  IF app.ai_pool_rule_version(p_commander_legality) IS DISTINCT FROM current_rules THEN
    RAISE EXCEPTION 'pool rules changed during reconciliation' USING ERRCODE = '40001';
  END IF;
  DELETE FROM app.ai_pool_reconcile_stage;
  RETURN jsonb_build_object('nextCursor',NULL);
END $$;
REVOKE ALL ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer) TO service_role;
COMMIT;
