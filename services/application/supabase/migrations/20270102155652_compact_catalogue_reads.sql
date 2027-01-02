BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Match the format catalogue policy. Only the two existing authenticated
-- entrypoints and session validation need the distinction between public
-- formats and descriptors visible through a live pilot grant.
CREATE FUNCTION app.catalogue_visible_formats() RETURNS TABLE(id uuid, key text, restricted boolean)
LANGUAGE sql STABLE SET search_path = '' AS $function$
  SELECT f.id, f.key, f.key = 'cube' OR EXISTS (
    SELECT FROM app.private_pilot_profile pf WHERE pf.format_id=f.id AND pf.hide_format
  )
  FROM app.format f
  WHERE app.private_pilot_format_visible(f.id)
    AND (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
$function$;
REVOKE ALL ON FUNCTION app.catalogue_visible_formats()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Read the scope inside each stable RPC's own snapshot. Sparse legalities
-- cannot tell the cache whether a missing format was hidden during the fill.
CREATE FUNCTION app.catalogue_visibility_fields() RETURNS jsonb
LANGUAGE sql STABLE SET search_path = '' AS $function$
  SELECT CASE WHEN nullif(current_setting('request.headers',true),'')::jsonb
                     ->>'x-catalogue-visibility' = '1'
    THEN jsonb_build_object('publicFormats', (
      SELECT CASE WHEN bool_or(v.restricted) THEN NULL ELSE
        coalesce(jsonb_agg(v.key ORDER BY v.key), '[]'::jsonb) END
      FROM app.catalogue_visible_formats() v
    ))
    ELSE '{}'::jsonb END
$function$;
REVOKE ALL ON FUNCTION app.catalogue_visibility_fields()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_current_session() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE context jsonb; player app.account; state text;
BEGIN
 context:=app.read_current_auth_context();
 IF context IS NULL THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
 END IF;
 -- Inspect existence before filtering: an incompatible account is not new setup.
 SELECT * INTO player FROM app.account WHERE auth_subject=(context->>'subjectId')::uuid;
 IF FOUND THEN
  IF player.state NOT IN ('active','deletion_pending') OR player.sign_in_method IS DISTINCT FROM context->>'method' THEN
   RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
  END IF;
  state:=player.state;
 ELSE
  state:='needs_registration';
 END IF;
 -- Only upgraded live checks opt in. A missing scope (including an older
 -- database) always means a caller-only read. Never expose a hidden key.
 IF state = 'active' THEN
   context := context || app.catalogue_visibility_fields();
 END IF;
 RETURN jsonb_build_object('status','success','data',context||jsonb_build_object('state',state,'accountId',player.id));
END $$;
-- Enrich only the selected page, in one plan, keeping the caller's order.
-- This internal helper runs under the existing RPCs' authority.
CREATE FUNCTION app.rich_printing_page(p_ids uuid[]) RETURNS jsonb
LANGUAGE sql STABLE SET search_path = '' AS $function$
  WITH visible_formats AS MATERIALIZED (
    SELECT v.id, v.key FROM app.catalogue_visible_formats() v
    -- Legacy HTTP routers cannot distinguish pilot fills from public fills.
    WHERE NOT v.restricted OR nullif(current_setting('request.headers',true),'') IS NULL
      OR nullif(current_setting('request.headers',true),'')::jsonb->>'x-catalogue-visibility' = '1'
  ), latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'printingId', p.id,
    'definitionId', d.id,
    'oracleRef', d.oracle_ref,
    'name', d.name,
    'flavorName', p.flavor_name,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'layout', p.layout,
    'isUniversesBeyond', (COALESCE(p.is_universes_beyond, false) OR COALESCE(d.ub_only_oracle, false)),
    'isGameChanger', COALESCE(d.is_game_changer, false),
    'imageUrl', app.printing_art_url(p.image_ref, p.external_printing_ref),
    'setId', s.id,
    'setName', s.name,
    'setCode', COALESCE(NULLIF(btrim(s.code), ''), s.external_set_ref),
    'rulesTextRef', rev.rules_text_ref,
    'faces', COALESCE((
      SELECT jsonb_agg(
        jsonb_build_object(
          'faceIndex', f.face_index,
          'name', f.name,
          'characteristicsRef',
          CASE
            WHEN f.face_index = 0
              AND d.mana_cost IS NOT NULL
              AND f.characteristics_ref LIKE '{%'
              AND NOT ((f.characteristics_ref::jsonb) ? 'mana_cost')
            THEN (f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', d.mana_cost))::text
            ELSE f.characteristics_ref
          END
        ) ORDER BY f.face_index
      )
      FROM app.card_face f
      WHERE f.definition_revision_id = rev.id
    ), CASE WHEN NULLIF(btrim(d.type_line), '') IS NOT NULL THEN
      jsonb_build_array(jsonb_build_object(
        'faceIndex', 0,
        'name', d.name,
        'characteristicsRef', jsonb_strip_nulls(jsonb_build_object(
          'type_line', d.type_line,
          'mana_cost', d.mana_cost,
          'mana_value', d.mana_value,
          'colors', d.colors,
          'color_identity', d.color_identity
        ))::text
      ))
    ELSE '[]'::jsonb END),
    'legalities', COALESCE((
      SELECT jsonb_object_agg(fmt.key, cl.status)
      FROM app.card_legality cl
      JOIN visible_formats fmt ON fmt.id = cl.format_id
      JOIN latest_legality ll ON ll.id = cl.legality_revision_id
      WHERE cl.definition_id = d.id
    ), '{}'::jsonb)
  ) ORDER BY ids.position), '[]'::jsonb)
  FROM unnest(p_ids) WITH ORDINALITY ids(id,position)
  JOIN app.printing p ON p.id=ids.id
  JOIN app.card_definition d ON d.id = p.definition_id
  JOIN app.card_set s ON s.id = p.set_id
  LEFT JOIN LATERAL (
    SELECT r.id, r.rules_text_ref
    FROM app.card_definition_revision r
    WHERE r.definition_id = d.id
      AND app.catalogue_source_visible(r.catalogue_receipt_id)
    ORDER BY r.id DESC
    LIMIT 1
  ) rev ON TRUE
  WHERE app.catalogue_source_visible(p.catalogue_receipt_id)
    AND app.catalogue_source_visible(d.catalogue_receipt_id)
    AND app.catalogue_source_visible(s.catalogue_receipt_id)
$function$;
REVOKE ALL ON FUNCTION app.rich_printing_page(uuid[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_card_metadata(p_printing_ids uuid[], p_definition_ids uuid[])
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  p_ids uuid[] := COALESCE(p_printing_ids, ARRAY[]::uuid[]);
  d_ids uuid[] := COALESCE(p_definition_ids, ARRAY[]::uuid[]);
  printings_out jsonb;
  definitions_out jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF cardinality(p_ids) > 100 OR cardinality(d_ids) > 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  IF cardinality(p_ids) = 0 THEN
    printings_out := '[]'::jsonb;
  ELSE
    SELECT app.rich_printing_page(ARRAY(SELECT DISTINCT id FROM unnest(p_ids) id ORDER BY id))
    INTO printings_out;
  END IF;

  IF cardinality(d_ids) = 0 THEN
    definitions_out := '[]'::jsonb;
  ELSE
    WITH picked AS (
      SELECT DISTINCT ON (p.definition_id)
        p.definition_id,
        p.id AS printing_id
      FROM app.printing p
      JOIN app.card_set s ON s.id = p.set_id
      WHERE p.definition_id = ANY(d_ids)
      ORDER BY
        p.definition_id,
        CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
        CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END,
        CASE
          WHEN lower(btrim(COALESCE(p.finish, 'nonfoil'))) IN ('nonfoil', 'non-foil')
            AND (
              (upper(COALESCE(s.code, '')) = 'FDN'
                AND lower(COALESCE(p.collector_number, '')) IN ('273', '274', '276', '278', '281'))
              OR (upper(COALESCE(s.code, '')) = 'OGW'
                AND lower(COALESCE(p.collector_number, '')) = '183a')
            )
          THEN 0 ELSE 1
        END,
        CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
        CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
        CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
        s.released_at DESC NULLS LAST,
        p.id ASC
    )
    SELECT app.rich_printing_page(ARRAY(SELECT printing_id FROM picked ORDER BY definition_id))
    INTO definitions_out;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    ) || app.catalogue_visibility_fields()
  );
END $function$;

CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer,
  p_unique_cards boolean DEFAULT false
)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
 SET jit = 'off'
 SET plan_cache_mode = force_custom_plan
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q_lower text := lower(NULLIF(btrim(COALESCE(p_query, '')), ''));
  q_folded text := CASE
    WHEN q_lower IS NULL THEN NULL
    ELSE app.fold_card_search_text(q_lower)
  END;
  like_needle text;
  unique_cards boolean := COALESCE(p_unique_cards, false);
  first_sets uuid[];
  shortlist uuid[];
  after_tier integer;
  after_released date;
  after_set_code text;
  after_price numeric(12,2);
  after_edhrec integer;
  after_name text;
  after_match_rank integer;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  IF p_format IS NOT NULL AND NOT EXISTS (
    SELECT FROM app.format f WHERE f.id=p_format AND app.private_pilot_format_visible(f.id)
      AND (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
  ) THEN
    RETURN jsonb_build_object('status','success','data',jsonb_build_object('items','[]'::jsonb,'nextCursor',NULL));
  END IF;

  IF p_after IS NOT NULL THEN
    SELECT
      CASE
        WHEN s.released_at IS NOT NULL
          AND s.released_at <= CURRENT_DATE
          AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
          AND COALESCE(s.card_count, 0) >= 80
          AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
        THEN 0
        ELSE 1
      END,
      COALESCE(s.released_at, '1900-01-01'::date),
      lower(COALESCE(s.code, '')),
      COALESCE(p.reference_price_usd, -1::numeric(12,2)),
      COALESCE(d.edhrec_rank, 2147483647),
      lower(d.name),
      CASE
        WHEN q_lower IS NULL THEN 0
        ELSE LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        )
      END
    INTO after_tier, after_released, after_set_code, after_price, after_edhrec, after_name, after_match_rank
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_after;
  END IF;

  IF q_lower IS NULL THEN
    -- The leading browse tier is ordered by release date and then set code.
    -- Include ties and fall through to the complete ordering for sparse pages.
    IF p_set_id IS NULL AND (after_tier IS NULL OR after_tier = 0) THEN
      SELECT array_agg(s.id) INTO first_sets FROM app.card_set s
      WHERE s.released_at <= CURRENT_DATE AND s.card_count >= 80
        AND s.set_type IN ('expansion','core','masters','draft_innovation')
        AND NOT app.is_excluded_non_product_set(s.code,s.name)
        AND (after_tier IS NULL OR s.released_at < after_released OR
             (s.released_at=after_released AND lower(coalesce(s.code,''))>=after_set_code))
      GROUP BY s.released_at, lower(coalesce(s.code,''))
      ORDER BY s.released_at DESC, lower(coalesce(s.code,'')) LIMIT 1;
    END IF;
    LOOP
      WITH latest_legality AS (
        SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
      ),
      scored AS (
        SELECT
          p.id,
          CASE
            WHEN s.released_at IS NOT NULL
              AND s.released_at <= CURRENT_DATE
              AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
              AND COALESCE(s.card_count, 0) >= 80
              AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
            THEN 0
            ELSE 1
          END AS sort_tier,
          COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
          lower(COALESCE(s.code, '')) AS sort_set_code,
          COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
          lower(d.name) AS sort_name
        FROM app.printing p
        JOIN app.card_definition d ON d.id = p.definition_id
        JOIN app.card_set s ON s.id = p.set_id
        WHERE (first_sets IS NULL OR
               (p.set_id=ANY(first_sets) AND coalesce(d.type_line,'') NOT ILIKE '%Basic%Land%'))
          AND d.stage2_playable IS DISTINCT FROM false
          AND NOT app.is_excluded_non_product_set(s.code, s.name)
          AND lower(COALESCE(p.layout, '')) NOT IN (
            'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
          )
          AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
          AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
          AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
          AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
          AND (p_rarity IS NULL OR p.rarity = p_rarity)
          AND (p_set_id IS NULL OR p.set_id = p_set_id)
          AND (p_format IS NULL OR EXISTS (
            SELECT 1 FROM app.card_legality cl
            JOIN latest_legality ll ON ll.id = cl.legality_revision_id
            WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
          ))
      ),
      candidates AS (
        SELECT *
        FROM scored
        WHERE p_after IS NULL
          OR after_tier IS NULL
          OR sort_tier > after_tier
          OR (sort_tier = after_tier AND (
            sort_released < after_released
            OR (sort_released = after_released AND (
              sort_set_code > after_set_code
              OR (sort_set_code = after_set_code AND (
                sort_price < after_price
                OR (sort_price = after_price AND (
                  sort_name > after_name
                  OR (sort_name = after_name AND id > p_after)
                ))
              ))
            ))
          ))
        ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
        LIMIT p_limit
      )
      SELECT app.rich_printing_page(ARRAY(SELECT id FROM candidates
        ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC)) INTO items;
      EXIT WHEN first_sets IS NULL OR jsonb_array_length(items)=p_limit;
      first_sets := NULL;
    END LOOP;
  ELSE
    like_needle := '%' || replace(replace(replace(q_folded, '\', '\\'), '%', '\%'), '_', '\_') || '%';
    -- For name-only hits, match rank and popularity precede every
    -- printing-specific sort key. Keep all ties at the boundary. If the
    -- shortlist cannot supply a whole page, retry with every matching card.
    IF p_after IS NULL AND p_set_id IS NULL AND p_rarity IS NULL AND p_format IS NULL
       AND NOT EXISTS (SELECT FROM app.printing pf WHERE pf.flavor_name IS NOT NULL
                       AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\') THEN
      SELECT array_agg(id) INTO shortlist FROM (
        SELECT d.id FROM app.card_definition d
        WHERE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\'
          AND strpos(lower(d.name),q_lower)>0 AND d.stage2_playable IS DISTINCT FROM false
        ORDER BY CASE WHEN lower(d.name)=q_lower THEN 0
                      WHEN starts_with(lower(d.name),q_lower) THEN 1
                      WHEN strpos(lower(d.name),' '||q_lower)>0 THEN 2 ELSE 3 END,
                 coalesce(d.edhrec_rank,2147483647)
        FETCH FIRST p_limit ROWS WITH TIES
      ) ranked;
    END IF;
    LOOP
      IF unique_cards THEN
        WITH latest_legality AS (
          SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
        ),
        matched_defs AS MATERIALIZED (
          SELECT d.id
          FROM app.card_definition d
          WHERE (CASE WHEN shortlist IS NOT NULL THEN d.id=ANY(shortlist)
                      ELSE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\' END)
            AND d.stage2_playable IS DISTINCT FROM false
            AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
            AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
            AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
            AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
          UNION
          SELECT pf.definition_id AS id
          FROM app.printing pf
          JOIN app.card_definition df ON df.id = pf.definition_id
          WHERE shortlist IS NULL AND pf.flavor_name IS NOT NULL
            AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\'
            AND df.stage2_playable IS DISTINCT FROM false
            AND COALESCE(df.type_line, '') NOT ILIKE 'Token %'
            AND COALESCE(df.type_line, '') NOT ILIKE 'Plane —%'
            AND COALESCE(df.type_line, '') NOT ILIKE 'Plane -%'
            AND lower(COALESCE(df.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        ),
        legal_defs AS (
          SELECT m.id
          FROM matched_defs m
          WHERE p_format IS NULL OR EXISTS (
            SELECT 1 FROM app.card_legality cl
            JOIN latest_legality ll ON ll.id = cl.legality_revision_id
            WHERE cl.definition_id = m.id AND cl.format_id = p_format AND cl.status = 'legal'
          )
        ),
        deduped AS (
          SELECT DISTINCT ON (p.definition_id)
            p.id,
            LEAST(
              CASE
                WHEN lower(d.name) = q_lower THEN 0
                WHEN starts_with(lower(d.name), q_lower) THEN 1
                WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
                WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
                ELSE 4
              END,
              CASE
                WHEN p.flavor_name IS NULL THEN 4
                WHEN lower(p.flavor_name) = q_lower THEN 0
                WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
                WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
                WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
                ELSE 4
              END
            ) AS sort_match_rank,
            COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
            lower(d.name) AS sort_name
          FROM legal_defs ld
          JOIN app.card_definition d ON d.id = ld.id
          JOIN LATERAL (SELECT * FROM app.printing WHERE definition_id=ld.id OFFSET 0) p ON true
          JOIN app.card_set s ON s.id = p.set_id
          WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
            AND (
              strpos(lower(d.name), q_lower) > 0
              OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
            )
            AND (p_rarity IS NULL OR p.rarity = p_rarity)
            AND (p_set_id IS NULL OR p.set_id = p_set_id)
          ORDER BY
            p.definition_id,
            CASE
              WHEN strpos(lower(d.name), q_lower) = 0
                AND p.flavor_name IS NOT NULL
                AND strpos(lower(p.flavor_name), q_lower) > 0
              THEN 0
              WHEN p.flavor_name IS NULL THEN 0
              ELSE 1
            END,
            LEAST(
              CASE
                WHEN lower(d.name) = q_lower THEN 0
                WHEN lower(d.name) LIKE q_lower || '%' THEN 1
                WHEN strpos(lower(d.name), q_lower) > 0 THEN 2
                ELSE 3
              END,
              CASE
                WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) = q_lower THEN 0
                WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) LIKE q_lower || '%' THEN 1
                WHEN p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0 THEN 2
                ELSE 3
              END
            ) ASC,
            CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
            CASE WHEN lower(btrim(coalesce(p.finish,'nonfoil'))) IN ('nonfoil','non-foil')
              AND ((upper(s.code)='FDN' AND lower(p.collector_number) IN ('273','274','276','278','281'))
                OR (upper(s.code)='OGW' AND lower(p.collector_number)='183a')) THEN 0 ELSE 1 END,
            CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
            CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
            CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
            s.released_at DESC NULLS LAST,
            p.id ASC
        ),
        candidates AS (
          SELECT *
          FROM deduped
          WHERE p_after IS NULL
            OR after_match_rank IS NULL
            OR sort_match_rank > after_match_rank
            OR (sort_match_rank = after_match_rank AND (
              sort_edhrec > after_edhrec
              OR (sort_edhrec = after_edhrec AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
          LIMIT p_limit
        )
        SELECT app.rich_printing_page(ARRAY(SELECT id FROM candidates
          ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC)) INTO items;
      ELSE
        WITH latest_legality AS (
          SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
        ),
        matched_defs AS MATERIALIZED (
          SELECT d.id
          FROM app.card_definition d
          WHERE (CASE WHEN shortlist IS NOT NULL THEN d.id=ANY(shortlist)
                      ELSE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\' END)
            AND d.stage2_playable IS DISTINCT FROM false
            AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
            AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
            AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
            AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
          UNION
          SELECT pf.definition_id AS id
          FROM app.printing pf
          JOIN app.card_definition df ON df.id = pf.definition_id
          WHERE shortlist IS NULL AND pf.flavor_name IS NOT NULL
            AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\'
            AND df.stage2_playable IS DISTINCT FROM false
            AND COALESCE(df.type_line, '') NOT ILIKE 'Token %'
            AND COALESCE(df.type_line, '') NOT ILIKE 'Plane —%'
            AND COALESCE(df.type_line, '') NOT ILIKE 'Plane -%'
            AND lower(COALESCE(df.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        ),
        legal_defs AS (
          SELECT m.id
          FROM matched_defs m
          WHERE p_format IS NULL OR EXISTS (
            SELECT 1 FROM app.card_legality cl
            JOIN latest_legality ll ON ll.id = cl.legality_revision_id
            WHERE cl.definition_id = m.id AND cl.format_id = p_format AND cl.status = 'legal'
          )
        ),
        scored AS (
          SELECT
            p.id,
            LEAST(
              CASE
                WHEN lower(d.name) = q_lower THEN 0
                WHEN starts_with(lower(d.name), q_lower) THEN 1
                WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
                WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
                ELSE 4
              END,
              CASE
                WHEN p.flavor_name IS NULL THEN 4
                WHEN lower(p.flavor_name) = q_lower THEN 0
                WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
                WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
                WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
                ELSE 4
              END
            ) AS sort_match_rank,
            COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
            COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
            COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
            lower(d.name) AS sort_name
          FROM legal_defs ld
          JOIN app.card_definition d ON d.id = ld.id
          JOIN LATERAL (SELECT * FROM app.printing WHERE definition_id=ld.id OFFSET 0) p ON true
          JOIN app.card_set s ON s.id = p.set_id
          WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
            AND (
              strpos(lower(d.name), q_lower) > 0
              OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
            )
            AND (p_rarity IS NULL OR p.rarity = p_rarity)
            AND (p_set_id IS NULL OR p.set_id = p_set_id)
        ),
        candidates AS (
          SELECT *
          FROM scored
          WHERE p_after IS NULL
            OR after_match_rank IS NULL
            OR sort_match_rank > after_match_rank
            OR (sort_match_rank = after_match_rank AND (
              sort_edhrec > after_edhrec
              OR (sort_edhrec = after_edhrec AND (
                sort_price < after_price
                OR (sort_price = after_price AND (
                  sort_released < after_released
                  OR (sort_released = after_released AND (
                    sort_name > after_name
                    OR (sort_name = after_name AND id > p_after)
                  ))
                ))
              ))
            ))
          ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
          LIMIT p_limit
        )
        SELECT app.rich_printing_page(ARRAY(SELECT id FROM candidates
          ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC)) INTO items;
      END IF;
      EXIT WHEN shortlist IS NULL OR jsonb_array_length(items)=p_limit;
      shortlist := NULL;
    END LOOP;
  END IF;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'printingId')::uuid;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', items, 'nextCursor', cursor_id) || app.catalogue_visibility_fields()
  );
END $function$;

COMMIT;
