BEGIN;

-- Keep snapshot validation, ownership, limits and writes intact. The linked
-- format wrapper still serializes replacements and moves saved links.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.card_pool_snapshot(jsonb)'::regprocedure);
  first_pos integer := strpos(src, '-- All filters apply to one printing.');
  last_pos integer := strpos(src, 'IF op=''save'' THEN');
BEGIN
  IF first_pos = 0 OR last_pos <= first_pos THEN
    RAISE EXCEPTION 'Unexpected card pool membership query';
  END IF;
  -- Extract JSON fields once, including when PL/pgSQL uses a generic plan.
  EXECUTE overlay(src PLACING $query$DECLARE
     no_ub boolean := (r->>'noUB')::boolean;
     rarities jsonb := r->'rarities';
     any_rarity boolean := jsonb_array_length(rarities)=0;
     base_format uuid := (r->>'baseFormatId')::uuid;
   BEGIN
     -- Evaluate set rules once per set. Keep overrides separate so a
     -- short set list can drive the printing_set_id_idx lookup.
     WITH product_sets AS MATERIALIZED (
       SELECT s.id,
         (cardinality(sets)=0 OR lower(s.code)=ANY(sets))
         AND (cutoff IS NULL OR s.released_at<=cutoff)
         AND (beginning IS NULL OR s.released_at>=beginning)
         AND (NOT (r->>'noCommander')::boolean OR s.set_type IS DISTINCT FROM 'commander') AS selected
       FROM app.card_set s
       WHERE NOT app.is_excluded_non_product_set(s.code,s.name)
     ), matching AS (
       -- The same printing must satisfy every printing-level restriction.
       SELECT DISTINCT p.definition_id
       FROM product_sets s JOIN app.printing p ON p.set_id=s.id
       WHERE s.selected
         AND (NOT no_ub OR NOT coalesce(p.is_universes_beyond,false))
         AND (any_rarity OR rarities ? p.rarity::text)
     ), overrides AS (
       SELECT d.id FROM unnest(allowed) a(name)
       JOIN app.card_definition d ON lower(d.name)=a.name
       UNION ALL
       SELECT d.id FROM app.card_definition d
       WHERE (r->>'basicLands')::boolean AND d.name IN ('Plains','Island','Swamp','Mountain','Forest','Wastes')
     ), candidates AS (
       SELECT d.id FROM matching m JOIN app.card_definition d ON d.id=m.definition_id
       WHERE NOT no_ub OR NOT coalesce(d.ub_only_oracle,false)
       UNION
       -- Overrides bypass printing filters, but still require a product printing.
       SELECT d.id FROM overrides d
       WHERE EXISTS (
         SELECT FROM app.printing p JOIN product_sets s ON s.id=p.set_id
         WHERE p.definition_id=d.id
       )
     )
     SELECT ARRAY(
       SELECT d.id FROM candidates c JOIN app.card_definition d ON d.id=c.id
       WHERE d.stage2_playable IS DISTINCT FROM false
         AND NOT EXISTS (SELECT FROM unnest(bans) b(name) WHERE b.name=lower(d.name))
         AND NOT EXISTS (
           SELECT FROM app.card_legality cl
           WHERE cl.definition_id=d.id AND cl.format_id=base_format
             AND cl.legality_revision_id=(SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1)
             AND cl.status NOT IN ('legal','restricted')
         )
     ) INTO ids;
   END;
   $query$ FROM first_pos FOR last_pos-first_pos);
END $migration$;

-- Pool search was copied before catalogue search was optimized. Preserve its
-- literal substring, per-printing ranking and pre-limit membership checks.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean)'::regprocedure);
  rank_call text := 'app.is_unlimited_basic_land_printing(p.id)';
BEGIN
  IF strpos(src,rank_call)=0 OR regexp_count(src,'pm[.]revision_id=p_pool')<>3 THEN
    RAISE EXCEPTION 'Unexpected card pool search query';
  END IF;
  -- Use the already joined rows for the unlimited-basic tiebreaker, as in
  -- read_card_metadata. A function call here re-reads both tables per hit.
  src := replace(src,rank_call,$rank$(
          lower(btrim(coalesce(p.finish,'nonfoil'))) IN ('nonfoil','non-foil')
          AND (
            (upper(s.code)='FDN' AND lower(p.collector_number) IN ('273','274','276','278','281'))
            OR (upper(s.code)='OGW' AND lower(p.collector_number)='183a')
          )
        )$rank$);
  -- A pool with few recorded members can produce a nested loop from each
  -- printing into card_set. Run the product policy once per set instead.
  src := replace(src, 'AND NOT app.is_excluded_non_product_set(s.code, s.name)', '');
  src := replace(src, 'WITH latest_legality AS (', $sets$WITH product_sets AS MATERIALIZED (
      SELECT id, code, set_type, released_at, card_count FROM app.card_set
      WHERE NOT app.is_excluded_non_product_set(code, name)
    ), latest_legality AS ($sets$);
  src := replace(src, 'JOIN app.card_set s ON s.id = p.set_id
      WHERE EXISTS', 'JOIN product_sets s ON s.id = p.set_id
      WHERE EXISTS');
  src := replace(src, 'enriched AS (', 'enriched AS MATERIALIZED (');
  IF regexp_count(src,'JOIN product_sets s') <> 3 OR
     regexp_count(src,'WITH product_sets AS MATERIALIZED') <> 3 THEN
    RAISE EXCEPTION 'Unexpected card pool set filters';
  END IF;
  -- Use the existing lower() trigram indexes to narrow unique searches.
  -- Keep the printing-level substring recheck for flavor-only matches.
  src := replace(src, 'unique_cards boolean :=', 'needle text;
  unique_cards boolean :=');
  src := replace(src, 'ELSIF unique_cards THEN', $needle$ELSIF unique_cards THEN
    needle := '%' || replace(replace(replace(q_lower, '\', '\\'), '%', '\%'), '_', '\_') || '%';$needle$);
  src := replace(src, 'deduped AS (', $match$matched AS (
      SELECT id FROM app.card_definition WHERE lower(name) LIKE needle ESCAPE '\'
      UNION
      SELECT definition_id FROM app.printing
      WHERE flavor_name IS NOT NULL AND lower(flavor_name) LIKE needle ESCAPE '\'
    ), deduped AS ($match$);

  src := replace(src, 'AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM app.printing p', 'AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM app.printing p JOIN matched m ON m.id=p.definition_id');
  IF strpos(src,'JOIN matched m')=0 OR strpos(src,'needle :=')=0 OR strpos(src,'matched AS (')=0 THEN
    RAISE EXCEPTION 'Unexpected pool search ranking';
  END IF;
  EXECUTE src;
END $migration$;

-- A one-letter query and an exact card name have very different selectivity.
-- Plan this private search for the actual pattern and revision each time.
ALTER FUNCTION app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean)
  SET plan_cache_mode = force_custom_plan;

REVOKE ALL ON FUNCTION app.card_pool_snapshot(jsonb),
  app.search_pool_cards(uuid,text,uuid,text,uuid,uuid,integer,boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
