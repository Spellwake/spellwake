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

CREATE FUNCTION app.flush_account_presence(p_updates jsonb)
RETURNS integer LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET lock_timeout = '1s' AS $$
DECLARE written integer;
BEGIN
  IF jsonb_typeof(p_updates) IS DISTINCT FROM 'array' OR jsonb_array_length(p_updates) > 512 THEN
    RAISE EXCEPTION 'invalid presence batch' USING ERRCODE = '22023';
  END IF;
  INSERT INTO app.account_presence AS old (account_id,status,updated_at)
  SELECT DISTINCT ON (u.account_id) u.account_id,u.status,u.observed_at
  FROM jsonb_to_recordset(p_updates) AS u(account_id uuid,status text,observed_at timestamptz)
  JOIN app.account a ON a.id=u.account_id AND a.state='active'
  WHERE u.status IN ('online','away')
    AND u.observed_at BETWEEN statement_timestamp()-interval '90 seconds' AND statement_timestamp()
  ORDER BY u.account_id,u.observed_at DESC
  ON CONFLICT (account_id) DO UPDATE
    SET status=excluded.status, updated_at=excluded.updated_at
    WHERE old.updated_at < excluded.updated_at;
  GET DIAGNOSTICS written = ROW_COUNT;
  RETURN written;
END $$;

REVOKE ALL ON FUNCTION app.check_my_presence(boolean),app.flush_account_presence(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.check_my_presence(boolean) TO authenticated;
GRANT EXECUTE ON FUNCTION app.flush_account_presence(jsonb) TO service_role;

-- Only opted-in readers need a watermark for the local RAM overlay. Restrict
-- it to the same mutual, unblocked friends and 90-second window as presence.
CREATE OR REPLACE FUNCTION app.social_person_snapshot(p_actor uuid, p_peer uuid, p_at timestamptz)
RETURNS jsonb
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT app.account_identity_json(a) || jsonb_build_object(
    'relationship', CASE
      WHEN a.state = 'deleted' THEN 'none'
      WHEN f.state = 'accepted' THEN 'friend'
      WHEN f.state = 'pending' AND f.requested_by_id = p_actor THEN 'outgoing_request'
      WHEN f.state = 'pending' THEN 'incoming_request'
      ELSE 'none'
    END,
    'friendshipId', CASE
      WHEN a.state <> 'deleted' AND f.state IN ('pending', 'accepted') THEN f.id
    END,
    'isBlocked', EXISTS(
      SELECT 1 FROM app.block b
      WHERE b.blocker_id = p_actor AND b.blocked_id = a.id
    ),
    'canContact', app.contact_allowed_at(p_actor, a.id, p_at),
    'conversationId', c.id,
    'unreadMessages', (
      SELECT count(*)::text
      FROM app.notification n
      JOIN app.message m
        ON n.source_ref ~ '^[0-9a-fA-F-]{36}$'
       AND m.id = n.source_ref::uuid
       AND m.conversation_id = c.id
       AND m.sender_id <> p_actor
      WHERE n.recipient_id = p_actor
        AND n.source_kind = 'dm_message'
        AND n.read_at IS NULL
    ),
    'supporter', app.active_supporter_tier(a.id) IS NOT NULL,
    'presence', CASE WHEN visibility.allowed
      THEN CASE
        WHEN ap.updated_at IS NOT NULL AND ap.updated_at >= p_at - interval '90 seconds'
        THEN ap.status
        ELSE 'offline'
      END
      ELSE NULL
    END
  ) || CASE WHEN visibility.allowed
    AND nullif(current_setting('request.headers',true),'')::jsonb->>'x-presence-watermark' = '1'
    AND ap.updated_at >= p_at - interval '90 seconds'
    THEN jsonb_build_object('presenceAt',ap.updated_at) ELSE '{}'::jsonb END
  FROM app.account a
  LEFT JOIN app.friendship f
    ON f.account_low_id = least(p_actor, a.id)
   AND f.account_high_id = greatest(p_actor, a.id)
  LEFT JOIN app.conversation c
    ON c.kind = 'dm'
   AND c.dm_low_account_id = least(p_actor, a.id)
   AND c.dm_high_account_id = greatest(p_actor, a.id)
   AND EXISTS(
     SELECT 1 FROM app.conversation_member cm
     WHERE cm.conversation_id = c.id AND cm.account_id = p_actor
   )
  LEFT JOIN app.account_presence ap ON ap.account_id = a.id
  CROSS JOIN LATERAL (SELECT a.state <> 'deleted'
       AND f.state = 'accepted'
       AND NOT EXISTS(
         SELECT 1 FROM app.block b
         WHERE (b.blocker_id = p_actor AND b.blocked_id = a.id)
            OR (b.blocker_id = a.id AND b.blocked_id = p_actor)
       ) AS allowed) visibility
  WHERE a.id = p_peer AND a.id <> p_actor
$$;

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

-- Each page runs as its own PostgREST statement, releasing row locks between
-- calls. A keyset cursor still advances when the page deactivates every deck.
CREATE FUNCTION app.reconcile_ai_system_pool_legality_page(p_commander_legality uuid,p_after uuid,p_limit integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET lock_timeout = '2s' AS $$
DECLARE
  decks uuid[];
  result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 32 THEN
    RAISE EXCEPTION 'invalid reconciliation limit' USING ERRCODE = '22023';
  END IF;
  SELECT array_agg(deck_id ORDER BY deck_id) INTO decks FROM (
    SELECT deck_id FROM app.ai_system_pool_entry
    WHERE active AND (p_after IS NULL OR deck_id>p_after) ORDER BY deck_id LIMIT p_limit
  ) page;
  IF decks IS NULL THEN RETURN jsonb_build_object('nextCursor',NULL); END IF;
  result := app.reconcile_ai_pool_page(p_commander_legality,decks);
  RETURN result || jsonb_build_object('nextCursor',CASE WHEN cardinality(decks)=p_limit THEN decks[p_limit] END);
END $$;
REVOKE ALL ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer) TO service_role;
COMMIT;
