BEGIN;

-- The first revision owns the share code. Decks and events keep their exact
-- revision. A library link follows the current revision of the same format.
ALTER TABLE app.card_pool_revision
  ADD COLUMN first_revision uuid REFERENCES app.card_pool_revision(id),
  ADD COLUMN version integer NOT NULL DEFAULT 1 CHECK (version > 0);
UPDATE app.card_pool_revision SET first_revision=id;
CREATE UNIQUE INDEX format_version ON app.card_pool_revision(first_revision,version);
CREATE UNIQUE INDEX format_current ON app.card_pool_revision(first_revision) WHERE NOT archived;
CREATE INDEX linked_format_accounts ON app.saved_card_pool(revision_id);

-- Keep the original card validation and deck eligibility implementation private.
ALTER FUNCTION app.card_pools(jsonb) RENAME TO card_pool_snapshot;
REVOKE ALL ON FUNCTION app.card_pool_snapshot(jsonb) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.card_pools(p_params jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  actor uuid := app.current_account_id();
  op text := p_params->>'action';
  target uuid;
  prior app.card_pool_revision;
  result jsonb;
  code text;
BEGIN
  IF actor IS NULL OR NOT EXISTS (SELECT FROM app.account WHERE id=actor AND state='active')
     OR length(p_params::text)>32000 THEN
    RETURN app.card_pool_snapshot(p_params);
  END IF;
  IF op='list' THEN
    SELECT coalesce(jsonb_agg(jsonb_build_object(
      'id',r.id,'code',root.share_code,'name',r.name,'rules',r.rules,
      'owned',r.owner_id=actor AND NOT r.archived,'count',r.card_count
    ) ORDER BY r.created_at DESC),'[]'::jsonb) INTO result
    FROM app.card_pool_revision r JOIN app.card_pool_revision root ON root.id=r.first_revision
    WHERE (r.owner_id=actor AND NOT r.archived) OR EXISTS (
      SELECT FROM app.saved_card_pool s WHERE s.account_id=actor AND s.revision_id=r.id);
    RETURN jsonb_build_object('status','success','data',jsonb_build_object('pools',result));
  ELSIF op='read' AND length(btrim(p_params->>'id'))<>36 THEN
    SELECT r.id INTO target FROM app.card_pool_revision root
    JOIN app.card_pool_revision r ON r.first_revision=root.id AND NOT r.archived
    WHERE root.share_code=upper(btrim(p_params->>'id'));
    p_params := p_params || jsonb_build_object('id',target);
  ELSIF op IN ('remember','archive','save') THEN
    -- Serialize changes to one account's library, then lock the revision so
    -- a simultaneous link cannot land on a superseded version.
    PERFORM pg_advisory_xact_lock(hashtextextended('card-pools:'||actor::text,0));
    target := (CASE WHEN op='save' THEN p_params->>'replaceId' ELSE p_params->>'id' END)::uuid;
    IF target IS NOT NULL THEN
      SELECT * INTO prior FROM app.card_pool_revision WHERE id=target FOR UPDATE;
      IF op='remember' AND (NOT FOUND OR prior.archived) THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Format changed. Preview the code again.'));
      END IF;
    END IF;
  END IF;

  result := app.card_pool_snapshot(p_params);
  IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
  IF op='archive' AND prior.owner_id=actor AND NOT prior.archived THEN
    DELETE FROM app.saved_card_pool WHERE revision_id=target;
  ELSIF op='save' THEN
    target := (result#>>'{data,id}')::uuid;
    UPDATE app.card_pool_revision SET first_revision=coalesce(prior.first_revision,target),
      version=coalesce(prior.version,0)+1 WHERE id=target;
    UPDATE app.saved_card_pool SET revision_id=target WHERE revision_id=prior.id;
  END IF;
  IF op IN ('read','save') THEN
    SELECT root.share_code INTO code FROM app.card_pool_revision r
      JOIN app.card_pool_revision root ON root.id=r.first_revision
      WHERE r.id=(result#>>'{data,id}')::uuid;
    result := jsonb_set(result,'{data,code}',to_jsonb(code));
  END IF;
  RETURN result;
EXCEPTION WHEN data_exception THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Check the format code.'));
END $$;
REVOKE ALL ON FUNCTION app.card_pools(jsonb) FROM PUBLIC, anon, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.card_pools(jsonb) TO authenticated;

-- Read-only service lookup backed by GET /v1/formats/custom/{code}.
-- A code grants read-only access to the format only. No account IDs, deck
-- information, or list of other codes is exposed.
CREATE FUNCTION app.lookup_format(code text, version_number integer DEFAULT NULL,
  card_offset integer DEFAULT NULL) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
  SELECT jsonb_build_object('code',root.share_code,'name',r.name,'version',r.version,'rules',r.rules,
    'count',r.card_count,'createdAt',r.created_at,'history',(
      SELECT jsonb_agg(jsonb_build_object('version',v.version,'name',v.name,
        'count',v.card_count,'rules',v.rules,'createdAt',v.created_at) ORDER BY v.version DESC)
      FROM app.card_pool_revision v WHERE v.first_revision=root.id
    ),'cards',CASE WHEN card_offset IS NOT NULL THEN (
      SELECT coalesce(jsonb_agg(page.name ORDER BY page.name),'[]'::jsonb)
      FROM (SELECT d.name FROM app.card_pool_member m
        JOIN app.card_definition d ON d.id=m.definition_id
        WHERE m.revision_id=r.id ORDER BY d.name LIMIT 500 OFFSET greatest(0,card_offset)) page
    ) END)
  FROM app.card_pool_revision root
  JOIN app.card_pool_revision current_format ON current_format.first_revision=root.id AND NOT current_format.archived
  JOIN app.card_pool_revision r ON r.first_revision=root.id AND r.version=coalesce(version_number,current_format.version)
  WHERE root.share_code=upper(btrim(code)) AND length(code)<=64;
$$;
REVOKE ALL ON FUNCTION app.lookup_format(text,integer,integer) FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.lookup_format(text,integer,integer) TO service_role;
COMMIT;
