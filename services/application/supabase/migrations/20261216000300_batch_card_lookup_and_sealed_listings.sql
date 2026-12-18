BEGIN;

-- 1. Batched exact card-name resolution for deck & cube paste imports.
--    Resolves up to 200 exact card names in a single scan of app.card_definition
--    using the same normalization, non-playable exclusion, and double-faced
--    front-face fallback semantics as app.read_my_cards.
CREATE OR REPLACE FUNCTION app.resolve_my_card_names(p_names text[]) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  count_in integer;
  result jsonb;
BEGIN
  IF p_names IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  count_in := coalesce(array_length(p_names, 1), 0);
  IF count_in < 1 OR count_in > 200 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM unnest(p_names) AS raw(val)
    WHERE raw.val IS NULL OR length(raw.val) > 1024
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  WITH inputs AS (
    SELECT
      ord,
      raw_name,
      translate(
        lower(btrim(raw_name)),
        'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
        'aaaaaaeeeeiiiioooooouuuuyync'
      ) AS needle
    FROM unnest(p_names) WITH ORDINALITY AS t(raw_name, ord)
  ),
  distinct_needles AS (
    SELECT DISTINCT needle FROM inputs WHERE needle <> ''
  ),
  eligible AS (
    SELECT
      d.id,
      d.name,
      translate(
        lower(d.name),
        'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
        'aaaaaaeeeeiiiioooooouuuuyync'
      ) AS norm_name,
      CASE
        WHEN strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        THEN translate(
          lower(split_part(d.name, ' // ', 1)),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        )
        ELSE NULL
      END AS norm_front
    FROM app.card_definition d
    WHERE d.stage2_playable IS DISTINCT FROM false
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN (
        'plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem'
      )
      AND (
        translate(
          lower(d.name),
          'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
          'aaaaaaeeeeiiiioooooouuuuyync'
        ) IN (SELECT needle FROM distinct_needles)
        OR (
          strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
          AND translate(
            lower(split_part(d.name, ' // ', 1)),
            'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
            'aaaaaaeeeeiiiioooooouuuuyync'
          ) IN (SELECT needle FROM distinct_needles)
        )
      )
      AND (
        NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
        OR EXISTS (
          SELECT 1
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
        )
      )
  ),
  exact_hits AS (
    SELECT norm_name AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_name IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_name
  ),
  front_hits AS (
    SELECT norm_front AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_front IS NOT NULL
      AND norm_front IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_front
  )
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'name', i.raw_name,
        'state', CASE
          WHEN i.needle = '' THEN 'missing'
          WHEN eh.cnt = 1 THEN 'resolved'
          WHEN eh.cnt > 1 THEN 'ambiguous'
          WHEN fh.cnt = 1 THEN 'resolved'
          WHEN fh.cnt > 1 THEN 'ambiguous'
          ELSE 'missing'
        END,
        'definitionId', CASE
          WHEN i.needle = '' THEN NULL
          WHEN eh.cnt = 1 THEN eh.first_id
          WHEN eh.cnt IS NULL AND fh.cnt = 1 THEN fh.first_id
          ELSE NULL
        END
      )
      ORDER BY i.ord
    ),
    '[]'::jsonb
  )
  INTO result
  FROM inputs i
  LEFT JOIN exact_hits eh ON eh.needle = i.needle
  LEFT JOIN front_hits fh ON fh.needle = i.needle;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', result)
  );
END $$;

REVOKE ALL ON FUNCTION app.resolve_my_card_names(text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_my_card_names(text[]) TO authenticated;

-- 2. Allow Marketplace listings and buy orders for sealed products
--    (`asset_definition.kind = 'sealed_product'`), not only legacy `'pack'`.
DO $patch$
DECLARE
  fn text;
  src text;
  patched text;
BEGIN
  FOREACH fn IN ARRAY ARRAY[
    'app.create_listing(uuid,uuid,text,text,uuid)',
    'app.place_buy_order(uuid,uuid,text,text,uuid)'
  ] LOOP
    src := replace(pg_get_functiondef(fn::regprocedure), chr(13), '');
    IF strpos(src, $s$kind IN ('card', 'pack', 'sealed_product')$s$) = 0 THEN
      IF strpos(src, $s$kind IN ('card', 'pack')$s$) = 0 THEN
        RAISE EXCEPTION 'expected asset_definition kind check in %', fn;
      END IF;
      patched := replace(
        src,
        $s$kind IN ('card', 'pack')$s$,
        $s$kind IN ('card', 'pack', 'sealed_product')$s$
      );
      EXECUTE patched;
    END IF;
  END LOOP;
END $patch$;

-- 3. Keep internal unranked admission and inactive ranked table profiles out of
--    /v1/table-profiles so host-table pickers resolve the canonical v1 profile.
DO $profiles$
DECLARE
  src text;
  patched text;
BEGIN
  src := replace(pg_get_functiondef('app.read_table_profiles(uuid,integer)'::regprocedure), chr(13), '');
  IF strpos(src, $p$-(open|collection|ranked)-bo[13]-$p$) = 0 THEN
    IF strpos(src, $p$AND NOT (matchmaking_config IS NULL AND revision_ref ~ '-(open|collection)-bo[13]-(human|ai|spectator)-v1-')$p$) > 0 THEN
      patched := replace(
        src,
        $p$AND NOT (matchmaking_config IS NULL AND revision_ref ~ '-(open|collection)-bo[13]-(human|ai|spectator)-v1-')$p$,
        $p$AND NOT (app.available_matchmaking_config(matchmaking_config) IS NULL AND revision_ref ~ '-(open|collection|ranked)-bo[13]-')$p$
      );
    ELSIF strpos(src, $p$AND app.private_pilot_profile_visible(id,actor)$p$) > 0 THEN
      patched := replace(
        src,
        $p$AND app.private_pilot_profile_visible(id,actor)$p$,
        $p$AND app.private_pilot_profile_visible(id,actor) AND NOT (app.available_matchmaking_config(matchmaking_config) IS NULL AND revision_ref ~ '-(open|collection|ranked)-bo[13]-')$p$
      );
    ELSE
      RAISE EXCEPTION 'expected pilot visibility predicate in app.read_table_profiles';
    END IF;
    EXECUTE patched;
  END IF;
END $profiles$;

COMMIT;
