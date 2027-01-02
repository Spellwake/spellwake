BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE INDEX deck_visible_formats ON app.deck(account_id,format_id) WHERE source_kind='account';

CREATE FUNCTION app.advance_deck_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_OP <> 'DELETE' AND NEW.source_kind='account' THEN
    PERFORM app.bump_read_generation('deck:'||NEW.format_id::text, NEW.account_id);
  END IF;
  IF TG_OP <> 'INSERT' AND OLD.source_kind='account' AND
     (TG_OP='DELETE' OR (OLD.format_id,OLD.account_id) IS DISTINCT FROM (NEW.format_id,NEW.account_id)) THEN
    PERFORM app.bump_read_generation('deck:'||OLD.format_id::text, OLD.account_id);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_deck_generation() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.deck
  FOR EACH ROW EXECUTE FUNCTION app.advance_deck_generation();
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.custom_card
  FOR EACH ROW EXECUTE FUNCTION app.advance_read_generation('custom');
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.game_participation
  FOR EACH ROW EXECUTE FUNCTION app.advance_read_generation('participation');
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.deck
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('deck');
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.custom_card
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('custom');
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.game_participation
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('participation');

CREATE OR REPLACE FUNCTION app.read_my_projection_version(p_library boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid;
  dependencies jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  actor := (authority->'data'->>'accountId')::uuid;
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;

  -- Row versions are equality markers for a 15-second cache, never sequence
  -- numbers. Both projections use profile defaults (including the deck pet).
  SELECT jsonb_build_array(a.xmin::text, p.xmin::text,
    CASE WHEN p_library THEN
      -- Sealed revisions, their entries and pool rules are immutable. Edits
      -- replace the deck's current revision. Include custom vault changes too.
      jsonb_build_array(
        (SELECT sum(generation) FROM app.catalogue_projection_generation),
        -- This definer bypasses format_catalogue_read. Apply its caller-bound
        -- visibility predicates once per owned format, including Cube grants.
        -- A hidden format contributes neither descriptors nor deck versions.
        (SELECT jsonb_agg(jsonb_build_array(f.id, f.key, f.name,
            (SELECT sum(generation) FROM app.read_generation
             WHERE scope='deck:'||f.id::text AND owner_id=actor)) ORDER BY f.id)
         FROM (
           -- Walk one index entry per distinct owned format, even for large libraries.
           WITH RECURSIVE owned(id) AS (
             (SELECT format_id FROM app.deck WHERE account_id=actor AND source_kind='account'
              ORDER BY format_id LIMIT 1)
             UNION ALL
             SELECT next.id FROM owned CROSS JOIN LATERAL (
               SELECT format_id AS id FROM app.deck
               WHERE account_id=actor AND source_kind='account' AND format_id>owned.id
               ORDER BY format_id LIMIT 1
             ) next
           )
           SELECT id FROM owned
         ) visible JOIN app.format f ON f.id=visible.id
         WHERE (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
           AND app.private_pilot_format_visible(f.id)),
        (SELECT sum(generation) FROM app.read_generation WHERE scope='custom' AND owner_id=actor),
        (SELECT sum(generation) FROM app.read_generation WHERE scope IN ('deck','custom') AND owner_id IS NULL))
    ELSE
      -- Posting and hold-line/state triggers already advance the coin row.
      -- Completed participation is append-only. Trade eligibility also has
      -- a seven-day boundary independent of writes.
      jsonb_build_array(
        (SELECT jsonb_build_array(i.id,i.revision,i.xmin::text)
         FROM app.asset_owner o
         JOIN app.inventory_asset i ON i.owner_id = o.id
         WHERE o.account_id = actor AND i.asset_definition_id = (
           SELECT id FROM app.asset_definition WHERE kind='coin' AND currency_key='coin')),
        (SELECT sum(generation) FROM app.read_generation WHERE scope='participation' AND (owner_id=actor OR owner_id IS NULL)),
        statement_timestamp() >= a.created_at + interval '168 hours')
    END)
  INTO STRICT dependencies
  FROM app.account a JOIN app.profile p ON p.account_id = a.id WHERE a.id = actor;

  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data',
    'version',encode(sha256(convert_to(dependencies::text,'UTF8')),'hex')));
END $function$;

CREATE OR REPLACE FUNCTION app.read_my_page_projection(p_page text, p_after uuid, p_limit integer, p_format uuid, p_season uuid, p_fill boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path TO ''
AS $function$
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
      FROM app.inventory_asset i
      WHERE i.owner_id=(SELECT app.current_asset_owner_id()) AND i.owned_quantity>0
        AND i.id >= coalesce(p_after,'00000000-0000-0000-0000-000000000000'::uuid)
        AND i.id IS DISTINCT FROM p_after
      ORDER BY i.id LIMIT p_limit
    )
    SELECT jsonb_agg(jsonb_build_array(i.id,i.stamp,i.revision,d.xmin::text,
      sp.title,sp.set_code,sp.product_line,sp.physical_model_kind) ORDER BY i.id)
    INTO dependencies FROM page i
    JOIN LATERAL (SELECT ad.id,ad.xmin,ad.sealed_product_id FROM app.asset_definition ad
                  WHERE ad.id=i.asset_definition_id LIMIT 1) d ON true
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
END $function$;
COMMIT;
