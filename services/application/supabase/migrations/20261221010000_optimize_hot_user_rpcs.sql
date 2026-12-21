-- Optimize hot user-facing RPCs so high concurrent player load stays well within
-- small PostgreSQL compute tiers:
-- 1. app.read_set_supply_shop: replace 354 correlated upper(set_code) scans of
--    app.sealed_product with a single CTE hash join + functional index on
--    upper(set_code), and hoist loop-invariant arithmetic in quote_set_pool_sku_coins.
-- 2. app.read_my_cards: replace `NOT EXISTS (...) OR EXISTS (...)` (which forced
--    two full-table hashes of app.printing on every call) with a single correlated
--    bool_or check, and split exact / empty / substring branches so Postgres uses
--    btree and pg_trgm GIN indexes on folded card and flavor names.
-- 3. app.read_collection_event_calendar: join app.card_set via lower(code) to hit
--    the unique card_set_code index instead of sequential-scanning app.card_set.

CREATE OR REPLACE FUNCTION app.fold_card_search_text(p_raw text)
RETURNS text
LANGUAGE sql
IMMUTABLE STRICT
SET search_path = ''
AS $$
  SELECT translate(
    lower(p_raw),
    'áàâäãåéèêëíìîïóòôöõøúùûüýÿñç',
    'aaaaaaeeeeiiiioooooouuuuyync'
  );
$$;

REVOKE ALL ON FUNCTION app.fold_card_search_text(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE INDEX IF NOT EXISTS sealed_product_upper_set_active_idx
  ON app.sealed_product (upper(set_code), pack_equivalent_units ASC, sku_key ASC)
  WHERE active;

CREATE INDEX IF NOT EXISTS card_definition_folded_name_idx
  ON app.card_definition (app.fold_card_search_text(name));

CREATE INDEX IF NOT EXISTS card_definition_folded_front_name_idx
  ON app.card_definition (app.fold_card_search_text(split_part(name, ' // ', 1)))
  WHERE strpos(name, ' // ') > 0;

CREATE INDEX IF NOT EXISTS card_definition_folded_name_trgm_idx
  ON app.card_definition USING gin (app.fold_card_search_text(name) extensions.gin_trgm_ops);

CREATE INDEX IF NOT EXISTS printing_folded_flavor_name_idx
  ON app.printing (app.fold_card_search_text(flavor_name))
  WHERE flavor_name IS NOT NULL;

CREATE INDEX IF NOT EXISTS printing_folded_flavor_name_trgm_idx
  ON app.printing USING gin (app.fold_card_search_text(flavor_name) extensions.gin_trgm_ops)
  WHERE flavor_name IS NOT NULL;

CREATE OR REPLACE FUNCTION app.quote_set_pool_sku_coins(
  p_base_price_coins numeric,
  p_pack_equivalent_units integer,
  p_quantity integer,
  p_starting_units bigint,
  p_remaining_units bigint,
  p_normal_units bigint DEFAULT NULL::bigint,
  p_relative_supply_ratio_bps integer DEFAULT NULL::integer
)
RETURNS numeric
LANGUAGE plpgsql
IMMUTABLE
SET search_path = ''
AS $$
DECLARE
  units_needed bigint := p_pack_equivalent_units::bigint * p_quantity::bigint;
  w numeric := p_starting_units::numeric;
  n numeric := coalesce(p_normal_units, p_starting_units)::numeric;
  flagship_ref constant numeric := 3500;
  print_scarcity_den constant numeric := 10000;
  effective_ratio_bps numeric;
  print_scarcity_num numeric;
  carryover_num numeric;
  carryover_den numeric;
  const_num numeric;
  const_den_base numeric;
  den_hi numeric;
  den_lo numeric;
  acc_num numeric;
  r numeric;
  m_num numeric;
  total_coins numeric := 0;
  i bigint;
BEGIN
  IF p_base_price_coins IS NULL OR p_pack_equivalent_units IS NULL
    OR p_quantity IS NULL OR p_starting_units IS NULL OR p_remaining_units IS NULL
    OR p_base_price_coins <= 0 OR p_pack_equivalent_units <= 0 OR p_quantity <= 0
    OR p_starting_units <= 0 OR n <= 0 OR p_remaining_units < units_needed OR units_needed > 1000
  THEN
    RETURN NULL;
  END IF;

  -- Softened MAU-invariant print-run scarcity multiplier in basis points:
  -- clamp(floor(power(10000 / ratio_bps, 0.65) * 10000), 10000, 100000).
  IF p_relative_supply_ratio_bps IS NOT NULL THEN
    effective_ratio_bps := greatest(0, p_relative_supply_ratio_bps)::numeric;
  ELSIF n >= flagship_ref THEN
    effective_ratio_bps := 10000;
  ELSE
    effective_ratio_bps := least(10000, greatest(1, floor((n * 10000) / flagship_ref)));
  END IF;

  IF effective_ratio_bps <= 0 THEN
    print_scarcity_num := 100000;
  ELSIF effective_ratio_bps >= 10000 THEN
    print_scarcity_num := print_scarcity_den;
  ELSE
    print_scarcity_num := least(
      100000,
      greatest(
        10000,
        floor(power(10000::numeric / effective_ratio_bps, 0.65::numeric) * 10000)
      )
    );
  END IF;

  -- Bounded carryover / clearance multiplier: max(3/5, N / W).
  IF n * 5 < w * 3 THEN
    carryover_num := 3;
    carryover_den := 5;
  ELSE
    carryover_num := n;
    carryover_den := w;
  END IF;

  const_num := p_base_price_coins * carryover_num * print_scarcity_num;
  const_den_base := p_pack_equivalent_units::numeric * carryover_den * print_scarcity_den;
  den_hi := const_den_base * w;

  -- Fast path: every unit in this quote stays in the linear high-supply regime (r >= 0.3 * w).
  IF (p_remaining_units - units_needed + 1) * 10 >= p_starting_units * 3 THEN
    acc_num := const_num * (2 * w - p_remaining_units::numeric);
    FOR i IN 0..(units_needed - 1) LOOP
      total_coins := total_coins + ceil(acc_num / den_hi);
      acc_num := acc_num + const_num;
    END LOOP;
    RETURN total_coins;
  END IF;

  den_lo := const_den_base * 6 * w * w;
  FOR i IN 0..(units_needed - 1) LOOP
    r := (p_remaining_units - i)::numeric;
    IF r * 10 >= w * 3 THEN
      total_coins := total_coins + ceil((const_num * (2 * w - r)) / den_hi);
    ELSE
      m_num := 21 * w * w - 66 * w * r + 100 * r * r;
      total_coins := total_coins + ceil((const_num * m_num) / den_lo);
    END IF;
  END LOOP;

  RETURN total_coins;
END;
$$;

CREATE OR REPLACE FUNCTION app.read_set_supply_shop(p_set_code text DEFAULT NULL::text)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  norm_set text := nullif(upper(btrim(coalesce(p_set_code, ''))), '');
  pools jsonb;
  v_now timestamptz := clock_timestamp();
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  WITH active_pools AS (
    SELECT
      p.id,
      p.set_code,
      upper(p.set_code) AS upper_set_code,
      p.origin,
      p.starting_pack_units,
      p.remaining_pack_units,
      p.reserved_pack_units,
      p.unlocked_pack_units,
      p.normal_pack_units,
      p.relative_supply_ratio_bps,
      p.created_at,
      greatest(0, least(p.remaining_pack_units, p.unlocked_pack_units) - p.reserved_pack_units)::numeric AS avail_pack_units,
      app.effective_pool_pricing_remaining(
        p.starting_pack_units,
        p.remaining_pack_units,
        p.reserved_pack_units,
        p.priced_remaining_pack_units,
        p.price_epoch_started_at,
        v_now
      ) AS effective_pricing_remaining
    FROM app.set_supply_pool p
    WHERE p.state = 'active'
      AND (norm_set IS NULL OR upper(p.set_code) = norm_set)
  ),
  products_by_pool AS (
    SELECT
      ap.id AS pool_id,
      jsonb_agg(
        jsonb_build_object(
          'id', sp.id,
          'skuKey', sp.sku_key,
          'title', sp.title,
          'productLine', sp.product_line,
          'physicalModelKind', sp.physical_model_kind,
          'msrpUsdCents', sp.msrp_usd_cents,
          'basePriceCoins', sp.base_price_coins::text,
          'packEquivalentUnits', sp.pack_equivalent_units,
          'availableQuantity', floor(ap.avail_pack_units / sp.pack_equivalent_units::numeric),
          'unitQuoteCoins', app.quote_set_pool_sku_coins(
            sp.base_price_coins,
            sp.pack_equivalent_units,
            1,
            ap.starting_pack_units,
            ap.effective_pricing_remaining,
            ap.normal_pack_units,
            ap.relative_supply_ratio_bps
          )::text
        ) ORDER BY sp.pack_equivalent_units ASC, sp.sku_key ASC
      ) AS products
    FROM active_pools ap
    JOIN app.sealed_product sp
      ON upper(sp.set_code) = ap.upper_set_code
     AND sp.active
    WHERE norm_set IS NULL OR upper(sp.set_code) = norm_set
    GROUP BY ap.id
  )
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'poolId', ap.id,
    'setCode', ap.set_code,
    'origin', ap.origin,
    'startingPackUnits', ap.starting_pack_units,
    'remainingPackUnits', ap.remaining_pack_units,
    'reservedPackUnits', ap.reserved_pack_units,
    'unlockedPackUnits', ap.unlocked_pack_units,
    'relativeSupplyRatioBps', ap.relative_supply_ratio_bps,
    'products', coalesce(pbp.products, '[]'::jsonb)
  ) ORDER BY ap.created_at DESC, ap.set_code ASC), '[]'::jsonb)
  INTO pools
  FROM active_pools ap
  LEFT JOIN products_by_pool pbp ON pbp.pool_id = ap.id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('pools', pools));
END;
$$;

REVOKE ALL ON FUNCTION app.read_set_supply_shop(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_set_supply_shop(text) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_cards(
  p_query text,
  p_exact boolean,
  p_after uuid,
  p_limit integer
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
  needle text := app.fold_card_search_text(btrim(p_query));
  like_needle text;
BEGIN
  IF p_query IS NULL OR length(p_query) > 1024 OR p_exact IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
    OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_exact THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      WHERE app.fold_card_search_text(d.name) = needle
        AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
        AND d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (p_after IS NULL OR d.id > p_after)
        AND COALESCE((
          SELECT bool_or(
            NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
          )
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
            AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
        ), true)
      ORDER BY d.id LIMIT p_limit
    ) page;
  ELSIF needle = '' THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (p_after IS NULL OR d.id > p_after)
        AND COALESCE((
          SELECT bool_or(
            NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
          )
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
            AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
        ), true)
      ORDER BY d.id LIMIT p_limit
    ) page;
  ELSE
    like_needle := '%' || replace(replace(replace(needle, '\', '\\'), '%', '\%'), '_', '\_') || '%';
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      WITH matched_ids AS (
        SELECT d.id
        FROM app.card_definition d
        WHERE app.fold_card_search_text(d.name) LIKE like_needle ESCAPE '\'
          AND (p_after IS NULL OR d.id > p_after)
        UNION
        SELECT pf.definition_id AS id
        FROM app.printing pf
        JOIN app.card_set sf ON sf.id = pf.set_id
        WHERE pf.flavor_name IS NOT NULL
          AND app.fold_card_search_text(pf.flavor_name) LIKE like_needle ESCAPE '\'
          AND (p_after IS NULL OR pf.definition_id > p_after)
          AND (pf.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(pf.catalogue_receipt_id))
          AND (sf.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(sf.catalogue_receipt_id))
          AND NOT app.is_excluded_non_product_set(sf.code, sf.name)
          AND lower(COALESCE(pf.layout, '')) NOT IN (
            'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
          )
      )
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM matched_ids m
      JOIN app.card_definition d ON d.id = m.id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND COALESCE((
          SELECT bool_or(
            NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
          )
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
            AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
        ), true)
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  -- Front-face fallback for double-faced cards exported without " // Back Face".
  IF p_exact AND needle <> '' AND jsonb_array_length(result) = 0 AND p_after IS NULL THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.card_definition d
      WHERE strpos(d.name, ' // ') > 0
        AND app.fold_card_search_text(split_part(d.name, ' // ', 1)) = needle
        AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
        AND d.stage2_playable IS DISTINCT FROM false
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND COALESCE((
          SELECT bool_or(
            NOT app.is_excluded_non_product_set(s.code, s.name)
            AND lower(COALESCE(p.layout, '')) NOT IN (
              'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
            )
          )
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
            AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
        ), true)
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  -- Exact printing flavor_name fallback (including front-face flavor_name).
  IF p_exact AND needle <> '' AND jsonb_array_length(result) = 0 AND p_after IS NULL THEN
    SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
      SELECT DISTINCT ON (d.id) d.id, d.name, d.oracle_ref AS "oracleRef"
      FROM app.printing pf
      JOIN app.card_set sf ON sf.id = pf.set_id
      JOIN app.card_definition d ON d.id = pf.definition_id
      WHERE pf.flavor_name IS NOT NULL
        AND (pf.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(pf.catalogue_receipt_id))
        AND (sf.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(sf.catalogue_receipt_id))
        AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
        AND d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(sf.code, sf.name)
        AND lower(COALESCE(pf.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          app.fold_card_search_text(pf.flavor_name) = needle
          OR (
            strpos(pf.flavor_name, ' // ') > 0
            AND lower(split_part(pf.flavor_name, ' // ', 1)) <> lower(split_part(pf.flavor_name, ' // ', 2))
            AND app.fold_card_search_text(split_part(pf.flavor_name, ' // ', 1)) = needle
          )
        )
      ORDER BY d.id LIMIT p_limit
    ) page;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_my_cards(text, boolean, uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_cards(text, boolean, uuid, integer) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_collection_event_calendar(
  p_from timestamp with time zone,
  p_until timestamp with time zone
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  now_ts timestamptz := clock_timestamp();
  default_week_start timestamptz := (date_trunc('week', now_ts AT TIME ZONE 'UTC') AT TIME ZONE 'UTC') - interval '1 day';
  window_from timestamptz := coalesce(p_from, default_week_start);
  window_until timestamptz := coalesce(p_until, greatest(window_from + interval '14 days', now_ts + interval '14 days'));
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF window_until < window_from OR window_until - window_from > interval '60 days' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('window', 'calendar window must be between 0 and 60 days'));
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE o.play_mode = 'collection'
      AND o.starts_at >= now_ts - interval '1 day'
      AND o.starts_at <= now_ts + interval '7 days'
  ) OR (
    window_until > now_ts + interval '7 days'
    AND window_until <= now_ts + interval '58 days'
    AND NOT EXISTS (
      SELECT 1 FROM app.collection_scheduled_occurrence o
      WHERE o.play_mode = 'collection'
        AND o.starts_at >= window_until - interval '7 days'
        AND o.starts_at <= window_until
    )
  ) THEN
    PERFORM app.materialize_collection_calendar_horizon(
      least(greatest(ceil(extract(epoch FROM (window_until - now_ts)) / 86400.0)::integer + 2, 14), 60)
    );
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE (o.state = 'scheduled' AND o.starts_at <= now_ts)
       OR (o.state = 'open' AND o.starts_at + interval '30 minutes' <= now_ts)
  ) OR EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.state = 'lobby'
      AND e.origin <> 'system_scheduled'
      AND e.lobby_expires_at IS NOT NULL
      AND e.lobby_expires_at <= now_ts
  ) THEN
    PERFORM app.sweep_collection_event_lifecycle(0);
    PERFORM app.sweep_unified_event_lifecycle();
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'setName', CASE
      WHEN upper(coalesce(o.set_code, '')) = 'CHAOS' THEN 'Chaos Mix'
      WHEN o.set_code = 'MYSTERY' THEN 'Set revealed at start'
      ELSE cs.name
    END,
    'spoilerPackMix', CASE
      WHEN o.spoiler_pack_mix IS NOT NULL THEN to_jsonb(o.spoiler_pack_mix)
      ELSE NULL
    END,
    'packMix', CASE
      WHEN o.spoiler_pack_mix IS NOT NULL AND cardinality(o.spoiler_pack_mix) > 0
           AND upper(coalesce(o.set_code, '')) NOT IN ('CHAOS', 'MYSTERY') THEN (
        SELECT jsonb_agg(
          jsonb_build_object(
            'sealedProductId', elem->>'sealedProductId',
            'setCode', elem->>'setCode',
            'setName', elem->>'setName',
            'title', elem->>'title',
            'quantity', coalesce((elem->>'perPlayerQuantity')::integer, 1),
            'productLine', elem->>'productLine',
            'ownedPacks', coalesce((
              SELECT greatest(
                ia.owned_quantity - coalesce((
                  SELECT sum(hl.quantity)
                  FROM app.hold_line hl
                  JOIN app.asset_hold ah ON ah.id = hl.hold_id
                  WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
                ), 0),
                0
              )::integer
              FROM app.asset_owner ao
              JOIN app.asset_definition ad
                ON ad.kind = 'sealed_product'
               AND ad.sealed_product_id = (elem->>'sealedProductId')::uuid
              JOIN app.inventory_asset ia
                ON ia.owner_id = ao.id
               AND ia.asset_definition_id = ad.id
              WHERE ao.account_id = actor
                AND ao.state = 'active'
              LIMIT 1
            ), 0)
          ) ORDER BY ord ASC
        )
        FROM jsonb_array_elements(
          CASE
            WHEN e.id IS NOT NULL AND jsonb_array_length(coalesce(e.pack_mix, '[]'::jsonb)) > 0
              THEN e.pack_mix
            ELSE app.build_event_pack_mix_json(o.spoiler_pack_mix, 1)
          END
        ) WITH ORDINALITY AS t(elem, ord)
      )
      ELSE NULL
    END,
    'flightLabel', o.flight_label,
    'commanderBracket', o.commander_bracket,
    'entryCoins', o.entry_coins::bigint,
    'burnCoins', o.burn_coins::bigint,
    'houseBonusCoins', o.house_bonus_coins::bigint,
    'houseBonusMaxPlayers', o.house_bonus_max_players,
    'requiredProductKind', o.required_product_kind,
    'requiredProductQty', o.required_product_qty,
    'minPlayers', o.min_players,
    'maxPlayers', o.max_players,
    'trophyTitle', o.trophy_title,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'lobbyExpiresAt', CASE
      WHEN e.lobby_expires_at IS NOT NULL THEN to_char(e.lobby_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      ELSE to_char((o.starts_at + interval '30 minutes') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    END,
    'unifiedEventId', o.unified_event_id,
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'participantCount', coalesce((
      SELECT count(*)::integer FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND NOT ep.dropped
    ), 0),
    'myParticipantId', (
      SELECT ep.id FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND ep.account_id = actor AND NOT ep.dropped
      LIMIT 1
    ),
    'myOwnedPacks', coalesce((
      SELECT greatest(
        ia.owned_quantity - coalesce((
          SELECT sum(hl.quantity)
          FROM app.hold_line hl
          JOIN app.asset_hold ah ON ah.id = hl.hold_id
          WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
        ), 0),
        0
      )::integer
      FROM app.asset_owner ao
      JOIN app.asset_definition ad
        ON ad.kind = 'sealed_product'
       AND ad.sealed_product_id = e.required_sealed_product_id
      JOIN app.inventory_asset ia
        ON ia.owner_id = ao.id
       AND ia.asset_definition_id = ad.id
      WHERE ao.account_id = actor
        AND ao.state = 'active'
        AND e.required_sealed_product_id IS NOT NULL
      LIMIT 1
    ), 0),
    'state', CASE
      WHEN e.state = 'lobby' THEN 'open'
      WHEN e.state IN ('drafting', 'deckbuilding', 'running') THEN 'running'
      WHEN e.state IN ('completed', 'canceled') THEN e.state
      ELSE o.state
    END
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  LEFT JOIN app.event e ON e.id = o.unified_event_id
  LEFT JOIN app.card_set cs ON lower(cs.code) = lower(o.set_code)
  WHERE o.play_mode = 'collection'
    AND o.starts_at >= window_from
    AND o.starts_at <= window_until;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END;
$$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamp with time zone, timestamp with time zone)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamp with time zone, timestamp with time zone) TO authenticated;

-- Optimize hot RLS policies:
-- 1. Short-circuit `catalogue_receipt_id IS NULL` before calling SECURITY DEFINER
--    `app.catalogue_source_visible(catalogue_receipt_id)`, which cannot be inlined
--    and otherwise executed a security-context switch per row across 150k+ printings.
-- 2. Wrap `app.current_account_id()` and `app.current_asset_owner_id()` in scalar
--    subselects `(SELECT ...)` so Postgres evaluates auth context once per query
--    as an InitPlan instead of once per scanned row.

CREATE OR REPLACE FUNCTION app.current_asset_owner_id()
RETURNS uuid
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT id FROM app.asset_owner WHERE account_id = app.current_account_id() LIMIT 1;
$$;

REVOKE ALL ON FUNCTION app.current_asset_owner_id()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.current_asset_owner_id() TO authenticated;

ALTER POLICY catalogue_card_read ON app.card_definition
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (catalogue_receipt_id IS NULL OR app.catalogue_source_visible(catalogue_receipt_id))
  );

ALTER POLICY catalogue_printing_read ON app.printing
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (catalogue_receipt_id IS NULL OR app.catalogue_source_visible(catalogue_receipt_id))
  );

ALTER POLICY catalogue_set_read ON app.card_set
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (catalogue_receipt_id IS NULL OR app.catalogue_source_visible(catalogue_receipt_id))
  );

ALTER POLICY owner_read ON app.asset_owner
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY definition_read ON app.asset_definition
  USING ((SELECT app.current_account_id()) IS NOT NULL);

ALTER POLICY owner_read ON app.inventory_asset
  USING (owner_id = (SELECT app.current_asset_owner_id()));

ALTER POLICY owner_read ON app.asset_hold
  USING (owner_id = (SELECT app.current_asset_owner_id()));

ALTER POLICY own_deck_read ON app.deck
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_deck_revision_read ON app.deck_revision
  USING (
    EXISTS (
      SELECT 1
      FROM app.deck d
      WHERE d.id = deck_revision.deck_id
        AND d.account_id = (SELECT app.current_account_id())
    )
  );

ALTER POLICY own_deck_entry_read ON app.deck_entry
  USING (
    EXISTS (
      SELECT 1
      FROM app.deck_revision r
      JOIN app.deck d ON d.id = r.deck_id
      WHERE r.id = deck_entry.revision_id
        AND d.account_id = (SELECT app.current_account_id())
    )
  );

ALTER POLICY own_deck_custom_entry_read ON app.deck_custom_entry
  USING (
    EXISTS (
      SELECT 1
      FROM app.deck_revision r
      JOIN app.deck d ON d.id = r.deck_id
      WHERE r.id = deck_custom_entry.revision_id
        AND d.account_id = (SELECT app.current_account_id())
    )
  );

ALTER POLICY own_account_read ON app.account
  USING (id = (SELECT app.current_account_id()));

ALTER POLICY own_profile_read ON app.profile
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY active_cosmetic_read ON app.cosmetic
  USING ((SELECT app.current_account_id()) IS NOT NULL AND state = 'active');

ALTER POLICY own_cosmetic_grant_read ON app.cosmetic_grant
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY tier_cosmetic_catalogue_read ON app.tier_cosmetic
  USING ((SELECT app.current_account_id()) IS NOT NULL);

ALTER POLICY tier_catalogue_read ON app.supporter_tier
  USING ((SELECT app.current_account_id()) IS NOT NULL);

ALTER POLICY public_or_own_listing_read ON app.market_listing
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (
      state = 'listed'
      OR (SELECT app.current_account_id()) = seller_id
      OR (SELECT app.current_account_id()) = buyer_id
    )
  );

ALTER POLICY recipient_read ON app.notification
  USING (recipient_id = (SELECT app.current_account_id()));

ALTER POLICY own_quest_read ON app.quest_assignment
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_queue_read ON app.queue_entry
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_rank_read ON app.rank
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_daily_quest_read ON app.daily_quest_state
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_win_bucket_read ON app.daily_win_bucket
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY own_membership_read ON app.conversation_member
  USING (account_id = (SELECT app.current_account_id()));

ALTER POLICY participant_read ON app.friendship
  USING (
    (SELECT app.current_account_id()) = account_low_id
    OR (SELECT app.current_account_id()) = account_high_id
  );

ALTER POLICY season_calendar_read ON app.season
  USING ((SELECT app.current_account_id()) IS NOT NULL);

ALTER POLICY own_purchase_read ON app.purchase
  USING (account_id = (SELECT app.current_account_id()));

