BEGIN;
-- A host can only attach a revision to an unranked
-- Open Play constructed event. A revision is never edited in place.
CREATE TABLE app.card_pool_revision (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  share_code text UNIQUE NOT NULL DEFAULT upper(left(gen_random_uuid()::text, 13)),
  owner_id uuid NOT NULL REFERENCES app.account(id),
  name text NOT NULL CHECK (length(name) BETWEEN 1 AND 60),
  rules jsonb NOT NULL,
  card_count integer NOT NULL CHECK (card_count > 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  archived boolean NOT NULL DEFAULT false
);
CREATE INDEX card_pool_library ON app.card_pool_revision(owner_id, created_at DESC);
CREATE TABLE app.saved_card_pool (
 account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
 revision_id uuid NOT NULL REFERENCES app.card_pool_revision(id),
 PRIMARY KEY(account_id,revision_id)
);
ALTER TABLE app.saved_card_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.saved_card_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.saved_card_pool FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TABLE app.card_pool_member (
  revision_id uuid NOT NULL REFERENCES app.card_pool_revision(id),
  definition_id uuid NOT NULL REFERENCES app.card_definition(id),
  PRIMARY KEY(revision_id,definition_id)
);
ALTER TABLE app.card_pool_revision ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.card_pool_revision FORCE ROW LEVEL SECURITY;
ALTER TABLE app.card_pool_member ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.card_pool_member FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.card_pool_revision, app.card_pool_member FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
ALTER TABLE app.event ADD COLUMN card_pool_revision_id uuid REFERENCES app.card_pool_revision(id),
  ADD CONSTRAINT open_pool_only CHECK (card_pool_revision_id IS NULL OR
    (origin='player' AND play_mode='open' AND card_source='constructed' AND NOT is_ranked AND NOT allow_custom_cards));
GRANT SELECT (card_pool_revision_id) ON app.event TO authenticated, service_role;

CREATE FUNCTION app.pool_accepts(pool uuid, revision uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
 SELECT pool IS NULL OR revision IS NULL OR (
  NOT EXISTS (SELECT FROM app.deck_custom_entry e WHERE e.revision_id=revision AND e.section <> 'considering')
  AND NOT EXISTS (
    SELECT FROM app.deck_entry e WHERE e.revision_id=revision AND e.section <> 'considering'
    AND NOT EXISTS (SELECT FROM app.card_pool_member m WHERE m.revision_id=pool AND m.definition_id=e.definition_id)
  ))
$$;
REVOKE ALL ON FUNCTION app.pool_accepts(uuid,uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Restrict catalogue search before ranking and pagination. Preserve the normal
-- rich search contract including alternate printings and format checks.
DO $$
DECLARE src text := pg_get_functiondef('app.search_cards_rich(text,uuid,text,uuid,uuid,integer,boolean)'::regprocedure);
BEGIN
 src := replace(src,'app.search_cards_rich(p_query','app.search_pool_cards(p_pool uuid, p_query');
 src := replace(src,'WHERE d.stage2_playable IS DISTINCT FROM false',
 'WHERE EXISTS (SELECT FROM app.card_pool_member pm WHERE pm.revision_id=p_pool AND pm.definition_id=d.id)
 AND d.stage2_playable IS DISTINCT FROM false');
 IF position('pm.revision_id' in src)=0 OR position('app.search_pool_cards' in src)=0 THEN RAISE EXCEPTION 'search shape changed'; END IF;
 EXECUTE src;
END $$;
REVOKE ALL ON FUNCTION app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.card_pools(p_params jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
 actor uuid := app.current_account_id();
 op text := p_params->>'action';
 pool uuid;
 r jsonb := p_params->'rules';
 title text := btrim(p_params->>'name');
 sets text[]; bans text[]; allowed text[]; ids uuid[]; missing text;
 data jsonb; cutoff date; beginning date;
BEGIN
 IF actor IS NULL OR NOT EXISTS(SELECT FROM app.account WHERE id=actor AND state='active') THEN
   RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
 END IF;
 IF length(p_params::text)>32000 THEN RAISE invalid_parameter_value; END IF;
 IF op='read' AND length(btrim(p_params->>'id'))<>36 THEN
   SELECT id INTO pool FROM app.card_pool_revision WHERE share_code=upper(btrim(p_params->>'id'));
 ELSE
   pool := (p_params->>'id')::uuid;
 END IF;
 IF op IN ('search','check','outside','browse') AND NOT EXISTS(SELECT FROM app.card_pool_revision WHERE id=pool) THEN RAISE invalid_parameter_value; END IF;
 IF op='list' THEN
   SELECT jsonb_build_object('pools',coalesce(jsonb_agg(jsonb_build_object('id',id,'code',share_code,'owned',owner_id=actor AND NOT archived,'name',name,'count',card_count,'rules',rules) ORDER BY created_at DESC),'[]'))
   INTO data FROM app.card_pool_revision r1 WHERE (owner_id=actor AND NOT archived)
     OR EXISTS (SELECT FROM app.saved_card_pool s WHERE s.account_id=actor AND s.revision_id=r1.id);
 ELSIF op='remember' THEN
   PERFORM pg_advisory_xact_lock(hashtextextended('card-pools:'||actor::text,0));
   IF NOT EXISTS (SELECT FROM app.card_pool_revision WHERE id=pool) THEN RAISE invalid_parameter_value; END IF;
   IF NOT EXISTS (SELECT FROM app.card_pool_revision WHERE id=pool AND owner_id=actor AND NOT archived) THEN
     IF (SELECT count(*) FROM app.saved_card_pool WHERE account_id=actor)>=100 AND NOT EXISTS
       (SELECT FROM app.saved_card_pool WHERE account_id=actor AND revision_id=pool) THEN
       RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Remove a saved format first.'));
     END IF;
     INSERT INTO app.saved_card_pool VALUES(actor,pool) ON CONFLICT DO NOTHING;
   END IF;
   data := '{}';
 ELSIF op='browse' THEN
   SELECT jsonb_build_object('names',coalesce(jsonb_agg(name ORDER BY name),'[]')) INTO data
   FROM (SELECT d.name FROM app.card_pool_member m JOIN app.card_definition d ON d.id=m.definition_id
     WHERE m.revision_id=pool AND position(lower(coalesce(p_params->>'query','')) in lower(d.name))>0
     ORDER BY d.name LIMIT 51 OFFSET least(100000,greatest(0,(p_params->>'offset')::int))) matches;
 ELSIF op='archive' THEN
   DELETE FROM app.saved_card_pool WHERE account_id=actor AND revision_id=pool;
   IF NOT FOUND THEN UPDATE app.card_pool_revision SET archived=true WHERE id=pool AND owner_id=actor AND NOT archived; END IF;
   IF NOT FOUND THEN RAISE invalid_parameter_value; END IF;
   data := '{}';
 ELSIF op='read' THEN
   SELECT jsonb_build_object('id',id,'code',share_code,'owned',owner_id=actor AND NOT archived,'name',name,'count',card_count,'rules',rules)
   INTO data FROM app.card_pool_revision WHERE id=pool;
   IF NOT FOUND THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Format not found.')); END IF;
 ELSIF op='search' THEN
   RETURN app.search_pool_cards(pool,p_params->>'query',null,null,null,null,60,true);
 ELSIF op='check' THEN
   -- Only expose compatibility of decks belonging to the viewer.
   SELECT jsonb_build_object('eligible',coalesce(jsonb_agg(d.current_revision_id),'[]')) INTO data
   FROM app.deck d WHERE d.account_id=actor AND d.mode='open' AND d.current_revision_id IS NOT NULL
   AND app.pool_accepts(pool,d.current_revision_id);
 ELSIF op='outside' THEN
   SELECT jsonb_build_object('outside',coalesce(jsonb_agg(v.id),'[]')) INTO data
   FROM jsonb_array_elements_text(p_params->'cards') v(id)
   WHERE NOT EXISTS(SELECT FROM app.card_pool_member m WHERE m.revision_id=pool AND m.definition_id=v.id::uuid);
 ELSIF op IN ('preview','save') THEN
   IF jsonb_typeof(r) IS DISTINCT FROM 'object' OR NOT (r ?& ARRAY['sets','bans','allow','noUB','noCommander','from','until','rarities'])
    OR jsonb_typeof(r->'noUB') <> 'boolean' OR jsonb_typeof(r->'noCommander') <> 'boolean'
    OR jsonb_typeof(r->'from') <> 'string' OR jsonb_typeof(r->'until') <> 'string'
    OR jsonb_typeof(r->'rarities') <> 'array' OR length(r::text)>8000 THEN RAISE invalid_parameter_value; END IF;
   IF EXISTS(SELECT FROM jsonb_array_elements((r->'sets')||(r->'bans')||(r->'allow')||(r->'rarities')) e
      WHERE jsonb_typeof(e) <> 'string') OR NOT (r->'rarities' <@ '["common","uncommon","rare","mythic"]'::jsonb)
      THEN RAISE invalid_parameter_value; END IF;
   IF r ? 'basicLands' AND jsonb_typeof(r->'basicLands') <> 'boolean' THEN RAISE invalid_parameter_value; END IF;
   IF nullif(r->>'baseFormatId','') IS NULL THEN RAISE invalid_parameter_value; END IF;
   IF r ? 'baseFormatId' THEN
     SELECT jsonb_set(r,'{baseName}',to_jsonb(f.name)) INTO r FROM app.format f
       WHERE f.id=(r->>'baseFormatId')::uuid AND f.key NOT IN ('draft','sealed');
     IF NOT FOUND THEN RAISE invalid_parameter_value; END IF;
   END IF;
   cutoff := nullif(r->>'until','')::date;
   beginning := nullif(r->>'from','')::date;
   IF beginning>cutoff THEN RAISE invalid_parameter_value; END IF;
   sets := ARRAY(SELECT lower(btrim(value)) FROM jsonb_array_elements_text(r->'sets'));
   bans := ARRAY(SELECT lower(btrim(value)) FROM jsonb_array_elements_text(r->'bans'));
   allowed := ARRAY(SELECT lower(btrim(value)) FROM jsonb_array_elements_text(r->'allow'));
   SELECT x.code INTO missing FROM unnest(sets) x(code) WHERE NOT EXISTS(SELECT FROM app.card_set s WHERE lower(s.code)=x.code) LIMIT 1;
   IF FOUND THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Unknown set code '||missing)); END IF;
   SELECT n INTO missing FROM unnest(bans||allowed) n WHERE NOT EXISTS(SELECT FROM app.card_definition d WHERE lower(d.name)=n) LIMIT 1;
   IF FOUND THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Unknown card '||missing)); END IF;
   -- All filters apply to one printing. Any qualifying printing admits the
   -- definition. Exclude known base bans before counting or ranking search hits.
   SELECT ARRAY(
    SELECT DISTINCT d.id FROM app.card_definition d
    JOIN app.printing p ON p.definition_id=d.id JOIN app.card_set s ON s.id=p.set_id
    WHERE d.stage2_playable IS DISTINCT FROM false AND NOT app.is_excluded_non_product_set(s.code,s.name)
      AND NOT EXISTS (
        SELECT FROM app.card_legality cl
        WHERE cl.definition_id=d.id AND cl.format_id=(r->>'baseFormatId')::uuid
          AND cl.legality_revision_id=(SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1)
          AND cl.status NOT IN ('legal','restricted')
      )
      AND NOT (lower(d.name)=ANY(bans)) AND (
      lower(d.name)=ANY(allowed) OR
      -- Spellwake's six unlimited basics bypass set, date and rarity restrictions.
      ((r->>'basicLands')::boolean AND d.name IN ('Plains','Island','Swamp','Mountain','Forest','Wastes')) OR (
      (cardinality(sets)=0 OR lower(s.code)=ANY(sets))
      AND (cutoff IS NULL OR s.released_at<=cutoff)
      AND (beginning IS NULL OR s.released_at>=beginning)
      AND (NOT (r->>'noUB')::boolean OR NOT coalesce(p.is_universes_beyond,false) AND NOT coalesce(d.ub_only_oracle,false))
      AND (NOT (r->>'noCommander')::boolean OR s.set_type IS DISTINCT FROM 'commander')
      AND (jsonb_array_length(r->'rarities')=0 OR (r->'rarities') ? p.rarity::text)
    ))) INTO ids;
   IF op='save' THEN
     IF title IS NULL OR length(title) NOT BETWEEN 1 AND 60 OR cardinality(ids)=0 THEN RAISE invalid_parameter_value; END IF;
     PERFORM pg_advisory_xact_lock(hashtextextended('card-pools:'||actor::text,0));
     IF p_params->>'replaceId' IS NOT NULL AND NOT EXISTS(
        SELECT FROM app.card_pool_revision WHERE id=(p_params->>'replaceId')::uuid AND owner_id=actor AND NOT archived
     ) THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Format has changed. Reopen it to edit.')); END IF;
     IF (p_params->>'replaceId' IS NULL AND (SELECT count(*) FROM app.card_pool_revision WHERE owner_id=actor AND NOT archived)>=40) OR
        (SELECT count(*) FROM app.card_pool_revision WHERE owner_id=actor AND created_at>now()-interval '1 day')>=50
     THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Format limit reached. Remove an old format or try again tomorrow.')); END IF;
     UPDATE app.card_pool_revision SET archived=true WHERE id=(p_params->>'replaceId')::uuid AND owner_id=actor;
     INSERT INTO app.card_pool_revision(owner_id,name,rules,card_count) VALUES(actor,title,r,cardinality(ids)) RETURNING id INTO pool;
     INSERT INTO app.card_pool_member SELECT pool,unnest(ids);
   END IF;
   data := jsonb_build_object('id',pool,'code',(SELECT share_code FROM app.card_pool_revision WHERE id=pool),'name',title,'rules',r,'count',cardinality(ids));
 ELSE RAISE invalid_parameter_value;
 END IF;
 RETURN jsonb_build_object('status','success','data',data);
EXCEPTION WHEN data_exception THEN
 RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Check the format code, dates and card list.'));
END $$;
REVOKE ALL ON FUNCTION app.card_pools(jsonb) FROM PUBLIC, anon, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.card_pools(jsonb) TO authenticated;

-- Cover loans, tournament submissions and seat changes, even if a client
-- skips the normal selector. All sections except the scratchpad count.
CREATE FUNCTION app.enforce_event_pool() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE pool uuid;
BEGIN
 IF NEW.deck_revision_id IS NOT NULL THEN
   SELECT card_pool_revision_id INTO pool FROM app.event WHERE id=NEW.event_id;
   IF pool IS NOT NULL AND NOT app.pool_accepts(pool,NEW.deck_revision_id) THEN
     RAISE EXCEPTION 'Deck contains cards outside this format' USING ERRCODE='23514';
   END IF;
 END IF;
 RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.enforce_event_pool() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER participant_pool BEFORE INSERT OR UPDATE OF event_id,deck_revision_id ON app.event_participant
 FOR EACH ROW EXECUTE FUNCTION app.enforce_event_pool();
CREATE TRIGGER loan_pool BEFORE INSERT OR UPDATE OF event_id,deck_revision_id ON app.event_lent_deck
 FOR EACH ROW EXECUTE FUNCTION app.enforce_event_pool();

-- Extend the live RPCs without reverting intervening launch, team and fee patches.
DO $patch$
DECLARE src text; f regprocedure; needle text;
BEGIN
 src := pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure);
 src := replace(src,'format_id, commander_bracket, cube_revision_id,','format_id, commander_bracket, card_pool_revision_id, cube_revision_id,');
 src := replace(src,'v_format_id, v_commander_bracket, v_cube_rev_id,',
   $s$v_format_id, v_commander_bracket, (p_params->>'cardPoolId')::uuid, v_cube_rev_id,$s$);
 src := replace(src,'  INSERT INTO app.event (',$s$
  IF p_params->>'cardPoolId' IS NOT NULL AND (
    v_play_mode <> 'open' OR v_card_source <> 'constructed' OR v_allow_custom OR
    NOT EXISTS(SELECT FROM app.card_pool_revision WHERE id=(p_params->>'cardPoolId')::uuid AND (rules->>'baseFormatId')::uuid=v_format_id)) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','Select an available Open Play format.'));
  END IF;
  INSERT INTO app.event ($s$);
 IF position('card_pool_revision_id' in src)=0 OR position('cardPoolId' in src)=0 THEN RAISE EXCEPTION 'create event changed'; END IF;
 EXECUTE src;
 FOREACH f IN ARRAY ARRAY['app.read_tables_directory(text,text,integer)'::regprocedure,'app.read_event_invitation(uuid,text)'::regprocedure] LOOP
   src := pg_get_functiondef(f);
   src := regexp_replace(src, $s$'commander_bracket', (e|ev)\.commander_bracket,$s$,
      $s$'commander_bracket', \1.commander_bracket) || jsonb_build_object('card_pool_revision_id', \1.card_pool_revision_id, 'card_pool_name', (SELECT cp.name FROM app.card_pool_revision cp WHERE cp.id=\1.card_pool_revision_id),$s$);
   IF position('card_pool_revision_id' in src)=0 THEN RAISE EXCEPTION 'directory changed %',f; END IF;
   EXECUTE src;
 END LOOP;
 src := pg_get_functiondef('app.lobby_deck_issue(app.event,uuid)'::regprocedure);
 src := replace(src,E'BEGIN\n  IF NOT EXISTS (',$s$BEGIN
  IF NOT app.pool_accepts(ev.card_pool_revision_id,revision) THEN RETURN 'Deck contains cards outside this format.'; END IF;
  IF NOT EXISTS ($s$);
 IF position('pool_accepts' in src)=0 THEN RAISE EXCEPTION 'lobby check changed'; END IF;
 EXECUTE src;
 FOREACH f IN ARRAY ARRAY['app.lobby_bot_ready(app.event,uuid)'::regprocedure,
 'app.provision_event_backing_room(uuid,uuid,uuid,uuid)'::regprocedure,
 'app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure] LOOP
   src := pg_get_functiondef(f);
   needle := 'app.select_ai_pool_deck(jsonb_build_object(';
   IF position(needle in src)=0 THEN RAISE EXCEPTION 'bot selection changed %',f; END IF;
   EXECUTE replace(src,needle,needle||$s$'cardPoolId',ev.card_pool_revision_id,$s$);
 END LOOP;
 src := pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure);
 needle := 'WHERE d.format_id = fmt_id';
 IF position(needle in src)=0 THEN RAISE EXCEPTION 'AI candidate query changed'; END IF;
 EXECUTE replace(src,needle,needle||$s$ AND (p_query->>'cardPoolId' IS NULL OR app.pool_accepts((p_query->>'cardPoolId')::uuid,r.id))$s$);
END $patch$;
-- A deck selects an immutable format revision. Keep format_id as the base
-- rules engine key for legality, matchmaking and ordinary deck consumers.
ALTER TABLE app.deck ADD COLUMN card_pool_revision_id uuid REFERENCES app.card_pool_revision(id),
  ADD CONSTRAINT deck_pool_open CHECK (card_pool_revision_id IS NULL OR mode='open');
GRANT SELECT(card_pool_revision_id) ON app.deck TO authenticated, service_role;
CREATE FUNCTION app.deck_pool_info(p_revision uuid, p_deck uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
 SELECT jsonb_build_object('id',p.id,'name',p.name,'eligible',app.pool_accepts(p.id,d.current_revision_id))
 FROM app.card_pool_revision p JOIN app.deck d ON d.card_pool_revision_id=p.id
 WHERE p.id=p_revision AND d.id=p_deck AND d.account_id=app.current_account_id()
$$;
REVOKE ALL ON FUNCTION app.deck_pool_info(uuid,uuid) FROM PUBLIC, anon, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.deck_pool_info(uuid,uuid) TO authenticated;

-- Commands use the selected UUID in their existing request and receipt.
-- Resolve it only after replay checks, inside the same write transaction.
CREATE FUNCTION app.deck_base_format(selected uuid, play_mode text) RETURNS uuid
LANGUAGE sql STABLE SET search_path='' AS $$
 SELECT coalesce((SELECT id FROM app.format WHERE id=selected),
   (SELECT (rules->>'baseFormatId')::uuid FROM app.card_pool_revision
    WHERE id=selected AND play_mode='open'))
$$;
REVOKE ALL ON FUNCTION app.deck_base_format(uuid,text) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
DO $migration$
DECLARE src text; f regprocedure;
BEGIN
 src:=pg_get_functiondef('app.create_deck(uuid,text,text,uuid,uuid)'::regprocedure);
 src:=replace(src,'NOT EXISTS(SELECT 1 FROM app.format WHERE id=p_format)','app.deck_base_format(p_format,p_mode) IS NULL');
 src:=replace(src,'mode,format_id,name,','mode,format_id,card_pool_revision_id,name,');
 src:=replace(src,'p_mode,p_format,btrim(p_name)','p_mode,app.deck_base_format(p_format,p_mode),nullif(p_format,app.deck_base_format(p_format,p_mode)),btrim(p_name)');
 IF position('card_pool_revision_id' in src)=0 OR position('nullif(p_format' in src)=0 THEN RAISE EXCEPTION 'deck create shape changed'; END IF;
 EXECUTE src;
 src:=pg_get_functiondef('app.change_deck_settings_command(uuid,uuid,uuid,uuid,jsonb,jsonb)'::regprocedure);
 src:=replace(src,'saved.format_id,','coalesce(saved.card_pool_revision_id,saved.format_id),');
 src:=replace(src,$s$NOT EXISTS (SELECT 1 FROM app.format WHERE id = (p_settings->>'formatId')::uuid)$s$,
 $s$app.deck_base_format((p_settings->>'formatId')::uuid,p_settings->>'mode') IS NULL$s$);
 src:=replace(src,$s$format_id = (p_settings->>'formatId')::uuid,$s$,
 $s$format_id = app.deck_base_format((p_settings->>'formatId')::uuid,p_settings->>'mode'),
      card_pool_revision_id = nullif((p_settings->>'formatId')::uuid,app.deck_base_format((p_settings->>'formatId')::uuid,p_settings->>'mode')),$s$);
 IF position('saved.card_pool_revision_id' in src)=0 OR position('card_pool_revision_id = nullif' in src)=0 THEN RAISE EXCEPTION 'settings shape changed'; END IF;
 EXECUTE src;
 src:=pg_get_functiondef('app.duplicate_deck_command(uuid,uuid,uuid,uuid,text)'::regprocedure);
 src:=replace(src,'mode, format_id, name,','mode, format_id, card_pool_revision_id, name,');
 src:=replace(src,'source.format_id, clean_name,','source.format_id, source.card_pool_revision_id, clean_name,');
 -- Empty decks have no revision. Receipts permit only string-valued fields.
 src:=replace(src,$s$jsonb_build_object('resourceId', new_deck_id, 'revisionId', new_rev_id)$s$,
   $s$jsonb_strip_nulls(jsonb_build_object('resourceId', new_deck_id, 'revisionId', new_rev_id))$s$);
 IF position('source.card_pool_revision_id' in src)=0 THEN RAISE EXCEPTION 'duplicate shape changed'; END IF;
 EXECUTE src;
 FOREACH f IN ARRAY ARRAY['app.read_my_deck(uuid)'::regprocedure,'app.read_my_deck_library(uuid,integer)'::regprocedure] LOOP
   src:=replace(pg_get_functiondef(f),$s$'currentRevisionId', d.current_revision_id,$s$,
     $s$'currentRevisionId', d.current_revision_id) ||
      CASE WHEN d.card_pool_revision_id IS NOT NULL THEN jsonb_build_object('cardPool',app.deck_pool_info(d.card_pool_revision_id,d.id)) ELSE '{}'::jsonb END ||
      jsonb_build_object($s$);
   IF position('app.deck_pool_info' in src)=0 THEN RAISE EXCEPTION 'deck read shape changed'; END IF;
   EXECUTE src;
 END LOOP;
END $migration$;

COMMIT;
