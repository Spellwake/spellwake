-- Exclude non-product sets (tokens, minigames, art series, front/substitute cards,
-- vanguard, playtest/Unknown Event/Heroes of the Realm/convention sticker sets)
-- from authenticated card/printing searches while keeping all sets with real sealed
-- product (including the 5 official Un-sets ugl/unh/ust/und/unf and gold-border
-- sealed sets wc97-wc04/ced/cei/30a).

CREATE OR REPLACE FUNCTION app.is_excluded_non_product_set(
  p_set_code text,
  p_set_name text
) RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
  SELECT
    lower(coalesce(p_set_code, '')) = ANY (ARRAY[
      'unk', 'ounk', 'cmb1', 'cmb2', 'da1', 'sunf', 'punk', 'hho',
      'phtr', 'ph17', 'ph18', 'ph19', 'ph20', 'ph21', 'ph22', 'ph23',
      'ptg', 'h17', 'pvan', 'thp1', 'thp2', 'thp3', 'tbth', 'tdag',
      'pcel', 'phel', 'ppc1', 'pmic', 'pssc'
    ])
    OR coalesce(p_set_name, '') ILIKE '% Tokens'
    OR coalesce(p_set_name, '') ILIKE 'League Tokens%'
    OR coalesce(p_set_name, '') ILIKE '% Minigames'
    OR coalesce(p_set_name, '') ILIKE '% Art Series'
    OR coalesce(p_set_name, '') ILIKE '% Front Cards'
    OR coalesce(p_set_name, '') ILIKE '% Substitute Cards'
    OR coalesce(p_set_name, '') ILIKE '% Substitue Cards';
$$;

GRANT EXECUTE ON FUNCTION app.is_excluded_non_product_set(text, text)
  TO authenticated, service_role;

CREATE OR REPLACE FUNCTION app.read_my_cards(
  p_query text,
  p_exact boolean,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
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
  SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO result FROM (
    SELECT d.id, d.name, d.oracle_ref AS "oracleRef"
    FROM app.card_definition d
    WHERE (CASE WHEN p_exact THEN lower(d.name) = lower(btrim(p_query)) ELSE starts_with(lower(d.name), lower(btrim(p_query))) END)
      AND (p_after IS NULL OR d.id > p_after)
      AND (
        NOT EXISTS (SELECT 1 FROM app.printing px WHERE px.definition_id = d.id)
        OR EXISTS (
          SELECT 1
          FROM app.printing p
          JOIN app.card_set s ON s.id = p.set_id
          WHERE p.definition_id = d.id
            AND NOT app.is_excluded_non_product_set(s.code, s.name)
        )
      )
    ORDER BY d.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_my_printings(
  p_definition uuid,
  p_name text,
  p_set_code text,
  p_collector text,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF (p_definition IS NULL) = (p_name IS NULL) OR p_definition = '00000000-0000-0000-0000-000000000000'::uuid
    OR (p_name IS NOT NULL AND length(p_name) NOT BETWEEN 1 AND 1024)
    OR (p_set_code IS NOT NULL AND length(p_set_code) NOT BETWEEN 1 AND 16)
    OR (p_collector IS NOT NULL AND length(p_collector) NOT BETWEEN 1 AND 128)
    OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result FROM (
    SELECT p.id, jsonb_build_object(
      'id', p.id,
      'definitionId', p.definition_id,
      'externalPrintingRef', p.external_printing_ref,
      'rarity', p.rarity,
      'finish', p.finish,
      'collectorNumber', p.collector_number,
      'language', p.language,
      'promoTypes', to_jsonb(p.promo_types),
      'frameEffects', to_jsonb(p.frame_effects),
      'borderColor', p.border_color,
      'layout', p.layout,
      'squareCorners', p.square_corners,
      'backImageRef', p.back_image_ref,
      'isUniversesBeyond', p.is_universes_beyond,
      'set', jsonb_build_object('id', s.id, 'name', s.name, 'code', s.code)
    ) entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    JOIN app.card_definition d ON d.id = p.definition_id
    WHERE (p_definition IS NULL OR p.definition_id = p_definition)
      AND (p_name IS NULL OR lower(d.name) = lower(btrim(p_name)))
      AND (p_set_code IS NULL OR lower(s.code) = lower(p_set_code))
      AND (p_collector IS NULL OR p.collector_number = p_collector)
      AND (p_after IS NULL OR p.id > p_after)
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
    ORDER BY p.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.search_cards_rich(
  p_query text,
  p_format uuid,
  p_rarity text,
  p_set_id uuid,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q text := NULLIF(btrim(COALESCE(p_query, '')), '');
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  WITH latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  ),
  matched AS (
    SELECT p.id, entry
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE entry IS NOT NULL
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
      AND (p_after IS NULL OR p.id > p_after)
      AND (q IS NULL OR d.name ILIKE '%' || q || '%')
      AND (p_rarity IS NULL OR p.rarity = p_rarity)
      AND (p_set_id IS NULL OR p.set_id = p_set_id)
      AND (p_format IS NULL OR EXISTS (
        SELECT 1 FROM app.card_legality cl
        JOIN latest_legality ll ON ll.id = cl.legality_revision_id
        WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
      ))
    ORDER BY p.id
    LIMIT p_limit
  )
  SELECT COALESCE(jsonb_agg(entry ORDER BY id), '[]'::jsonb) INTO items FROM matched;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'printingId')::uuid;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', items, 'nextCursor', cursor_id)
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_my_sets(p_query text, p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; items jsonb;
BEGIN
  IF p_query IS NULL OR length(p_query) > 1024 OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
    OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(to_jsonb(page) ORDER BY page.id), '[]') INTO items FROM (
    SELECT s.id, s.name, s.code
    FROM app.card_set s
    WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
      AND (strpos(lower(s.name), lower(btrim(p_query))) > 0 OR strpos(lower(s.code), lower(btrim(p_query))) > 0)
      AND (p_after IS NULL OR s.id > p_after)
    ORDER BY s.id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', items,
      'nextCursor', CASE WHEN jsonb_array_length(items) = p_limit THEN items->-1->>'id' END
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.open_supply_ballot(p_season uuid, p_manifest jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  receipt app.command_receipt;
  candidate jsonb;
  product jsonb;
  fingerprint text;
  previous uuid;
  candidate_id uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ballot opening requires read committed retry';
  END IF;
  IF p_season IS NULL OR jsonb_typeof(p_manifest) IS DISTINCT FROM 'object' OR octet_length(p_manifest::text) > 1048576
     OR p_manifest->>'version' IS DISTINCT FROM 'supply-ballot-v1'
     OR jsonb_typeof(p_manifest->'supplyCoefficient') IS DISTINCT FROM 'string' OR p_manifest->>'supplyCoefficient' !~ '^[1-9][0-9]{0,8}$'
     OR jsonb_typeof(p_manifest->'sourceRef') IS DISTINCT FROM 'string' OR p_manifest->>'sourceRef' !~ '^sha256:[0-9a-f]{64}$'
     OR jsonb_typeof(p_manifest->'tieSeed') IS DISTINCT FROM 'string' OR p_manifest->>'tieSeed' !~ '^[0-9a-f]{64}$'
     OR jsonb_typeof(p_manifest->'candidates') IS DISTINCT FROM 'array'
     OR EXISTS (SELECT 1 FROM jsonb_object_keys(p_manifest) k WHERE k NOT IN ('version', 'supplyCoefficient', 'sourceRef', 'tieSeed', 'candidates')) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid normalized ballot configuration';
  END IF;
  fingerprint := app.auth_json_hash(p_manifest);
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'ballot season missing';
  END IF;
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('supply-season:' || p_season::text, 'supply_ballot_open_v1', p_season::text, 'initial', fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_open_v1' AND request_ref = 'initial' FOR UPDATE;
    IF receipt.payload_hash <> fingerprint THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ballot configuration is frozen';
    END IF;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ballot opening pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;
  IF clock_timestamp() < ((season_row.start_at AT TIME ZONE 'UTC') - interval '3 months') AT TIME ZONE 'UTC'
     OR clock_timestamp() >= season_row.start_at - interval '168 hours' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'outside current-quarter ballot opening window';
  END IF;
  IF jsonb_array_length(p_manifest->'candidates') NOT BETWEEN 5 AND 10000
     OR (SELECT count(DISTINCT x->>'setId') FROM jsonb_array_elements(p_manifest->'candidates') x) <> jsonb_array_length(p_manifest->'candidates') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'at least five distinct eligible winners are required';
  END IF;
  SELECT id INTO previous FROM app.season WHERE end_at = season_row.start_at;
  IF previous IS NOT NULL
     AND EXISTS (SELECT 1 FROM app.command_receipt WHERE principal_key = 'supply-season:' || previous::text AND scope = 'supply_ballot_open_v1' AND state = 'accepted')
     AND NOT EXISTS (SELECT 1 FROM app.command_receipt WHERE principal_key = 'supply-season:' || previous::text AND scope = 'supply_ballot_result_v1' AND state = 'accepted') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'previous drop must finalize before its successor candidate list freezes';
  END IF;
  FOR candidate IN SELECT * FROM jsonb_array_elements(p_manifest->'candidates') LOOP
    IF jsonb_typeof(candidate) IS DISTINCT FROM 'object'
       OR jsonb_typeof(candidate->'setId') IS DISTINCT FROM 'string'
       OR candidate->>'setId' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
       OR jsonb_typeof(candidate->'products') IS DISTINCT FROM 'array'
       OR (candidate ? 'slotKind' AND (jsonb_typeof(candidate->'slotKind') IS DISTINCT FROM 'string' OR candidate->>'slotKind' NOT IN ('premier', 'supplemental', 'deep_cut')))
       OR EXISTS (SELECT 1 FROM jsonb_object_keys(candidate) k WHERE k NOT IN ('setId', 'products', 'slotKind')) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid ballot candidate';
    END IF;
    candidate_id := (candidate->>'setId')::uuid;
    IF NOT EXISTS (
         SELECT 1 FROM app.card_set s
         WHERE s.id = candidate_id
           AND NOT app.is_excluded_non_product_set(s.code, s.name)
       )
       OR EXISTS (SELECT 1 FROM app.supply_drop WHERE season_id = previous AND set_id = candidate_id) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate missing, excluded, or under previous-drop cooldown';
    END IF;
    IF jsonb_array_length(candidate->'products') NOT BETWEEN 1 AND 1000
       OR (SELECT count(DISTINCT p->>'recipeId') FROM jsonb_array_elements(candidate->'products') p) <> jsonb_array_length(candidate->'products') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate needs distinct qualified products';
    END IF;
    FOR product IN SELECT * FROM jsonb_array_elements(candidate->'products') LOOP
      IF jsonb_typeof(product) IS DISTINCT FROM 'object'
         OR EXISTS (SELECT 1 FROM unnest(ARRAY['recipeId', 'weight', 'normalQuantity', 'modifierN', 'modifierD', 'modifierRef']) k WHERE jsonb_typeof(product->k) IS DISTINCT FROM 'string')
         OR EXISTS (SELECT 1 FROM jsonb_object_keys(product) k WHERE k NOT IN ('recipeId', 'weight', 'normalQuantity', 'modifierN', 'modifierD', 'modifierRef'))
         OR product->>'recipeId' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
         OR product->>'weight' !~ '^[1-9][0-9]{0,8}$' OR product->>'normalQuantity' !~ '^[1-9][0-9]{0,29}$'
         OR product->>'modifierN' !~ '^[1-9][0-9]{0,29}$' OR product->>'modifierD' !~ '^[1-9][0-9]{0,29}$'
         OR product->>'modifierRef' !~ '^sha256:[0-9a-f]{64}$' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid weighted ballot product';
      END IF;
      IF NOT EXISTS (
        SELECT 1 FROM app.booster_recipe r
        JOIN app.booster_product p ON p.id = r.product_id
        WHERE r.id = (product->>'recipeId')::uuid AND p.set_id = candidate_id
          AND r.qualified_at IS NOT NULL AND r.opening_qualified_at IS NOT NULL
        FOR SHARE OF r, p
      ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate product lacks qualified collation/opening';
      END IF;
    END LOOP;
  END LOOP;
  UPDATE app.command_receipt
  SET normalized_source = p_manifest || jsonb_build_object('openedAt', to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'))
  WHERE id = receipt.id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', p_season,
      'candidates', jsonb_array_length(p_manifest->'candidates')::text,
      'cutoff', to_char((season_row.start_at - interval '168 hours') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_supply_ballot(p_season uuid, p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; season_row app.season; opening app.command_receipt; final app.command_receipt; items jsonb; cursor_id uuid; approved uuid[]; cutoff timestamptz; open_now boolean; qualified boolean; active boolean; publication jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_season IS NULL OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_season, p_after) OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  SELECT * INTO season_row FROM app.season WHERE id = p_season;
  SELECT * INTO opening FROM app.command_receipt WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_open_v1' AND state = 'accepted';
  IF season_row.id IS NULL OR opening.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ballot', 'unavailable'));
  END IF;
  SELECT * INTO final FROM app.command_receipt WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_result_v1' AND state = 'accepted';
  cutoff := season_row.start_at - interval '168 hours';
  open_now := statement_timestamp() < cutoff;
  SELECT state = 'active' INTO active FROM app.account WHERE id = actor;
  qualified := EXISTS(SELECT 1 FROM app.game_participation WHERE account_id = actor AND real_game AND own_turns >= 3 AND completed_at <= statement_timestamp());
  SELECT coalesce(array_agg(set_id ORDER BY set_id), '{}'::uuid[]) INTO approved FROM app.set_ballot WHERE account_id = actor AND season_id = p_season;
  IF final.id IS NOT NULL THEN
    publication := jsonb_build_object(
      'population', (SELECT jsonb_agg(jsonb_build_object('month', value->'month', 'accounts', value->'accounts') ORDER BY ordinal) FROM jsonb_array_elements(final.normalized_source->'population') WITH ORDINALITY x(value, ordinal)),
      'populationSum', final.normalized_source->'populationSum',
      'coefficient', final.normalized_source->'coefficient',
      'quantity', final.normalized_source->'quantity'
    );
  END IF;
  SELECT coalesce(jsonb_agg(body ORDER BY id), '[]'::jsonb) INTO items FROM (
    SELECT s.id, jsonb_build_object(
      'setId', s.id,
      'name', s.name,
      'approved', s.id = ANY(approved),
      'finalApprovals', CASE WHEN final.id IS NOT NULL THEN (SELECT t->'approvals' FROM jsonb_array_elements(final.normalized_source->'tallies') t WHERE t->>'setId' = s.id::text) END,
      'winner', CASE WHEN final.id IS NOT NULL THEN EXISTS(SELECT 1 FROM jsonb_array_elements(final.normalized_source->'winners') w WHERE w->>'setId' = s.id::text) END,
      'dropQuantity', CASE WHEN final.id IS NOT NULL THEN (SELECT quantity::text FROM app.supply_drop WHERE season_id = p_season AND set_id = s.id) END
    ) body
    FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate
    JOIN app.card_set s ON s.id = (candidate->>'setId')::uuid
    WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
      AND (p_after IS NULL OR s.id > p_after)
    ORDER BY s.id LIMIT p_limit
  ) page;
  IF jsonb_array_length(items) = p_limit THEN cursor_id := (items->-1->>'setId')::uuid; END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'seasonId', p_season,
      'cutoff', cutoff,
      'openedAt', opening.normalized_source->'openedAt',
      'isOpen', open_now,
      'canVote', open_now AND active AND qualified,
      'qualifies', qualified,
      'approvedSetIds', approved,
      'publication', publication,
      'items', items,
      'nextCursor', cursor_id
    )
  );
END $$;
