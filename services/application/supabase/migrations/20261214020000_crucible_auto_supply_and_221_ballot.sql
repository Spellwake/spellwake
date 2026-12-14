-- Automatic Crucible Quarter-Day Supply Drops + `2 + 2 + 1` (5-Slot) Community Supply Ballot
-- + Symmetrical Automated Quarterly Cadence:
--   - Day 0 (Quarter Start, 00:00 UTC): Crucible rotates + Supply Drop activates (`activate_quarterly_supply_drop`),
--     followed by a 1-week breather (no ballot open).
--   - Day +7 (Quarter Start + 7d, 00:00 UTC): Next Crucible season reveal publishes AND next quarter's Supply
--     Ballot opens (`sweep_quarterly_seasons_and_supply`), excluding published Crucible sets automatically.
--   - Next Quarter - 7d (Cutoff, start_at - 168h, 00:00 UTC): Voting closes and winners + exact pack allocations
--     publish IMMEDIATELY (`tally_quarterly_supply`), giving a 1-week results preview before packs activate.
--   - Next Quarter Day 0: Packs activate (`activate_quarterly_supply_drop`), Crucible rotates, cycle repeats.
--
-- Hardened against deferred triggers (`check_quarterly_drop_source` & `check_quarterly_stock_source`),
-- session-timezone DST drift (UTC-anchored calendar math), clamped `[8%, 32%]` community ballot
-- shares, historical print-run scarcity pricing, empty-DB bootstrap, `2 + 2 + 1` backend vote
-- enforcement, and single-ledger conservation.
BEGIN;

ALTER TABLE app.supply_drop
  DROP CONSTRAINT IF EXISTS supported_quarterly_source_policy;

ALTER TABLE app.supply_drop
  ADD CONSTRAINT supported_quarterly_source_policy
  CHECK (policy_ref IN (
    'quarterly-real-game-v1',
    'quarterly-real-game-v6',
    'crucible-rotation-auto-v1'
  ));

-- ---------------------------------------------------------------------------
-- 1. Derive newly entering Crucible set codes for a quarterly activation date
--    (UTC-anchored calendar math + safe timestamp parsing against malformed JSON)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.crucible_incoming_set_codes_for_season(
  p_season_start timestamptz,
  p_published_only boolean DEFAULT true
) RETURNS text[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_rel app.crucible_scheduled_release;
  v_codes text[];
  v_cutoff_utc timestamptz;
BEGIN
  IF p_season_start IS NULL THEN
    RETURN ARRAY[]::text[];
  END IF;

  SELECT * INTO v_rel
  FROM app.crucible_scheduled_release r
  WHERE r.canceled_at IS NULL
    AND r.kind = 'season_reveal'
    AND (r.effective_at AT TIME ZONE 'UTC')::date = (p_season_start AT TIME ZONE 'UTC')::date
    AND coalesce(r.payload->'season'->>'status', '') <> 'to_be_announced'
    AND (NOT coalesce(p_published_only, true) OR r.publish_at <= clock_timestamp())
  ORDER BY r.publish_at DESC, r.updated_at DESC, r.id DESC
  LIMIT 1;

  IF NOT FOUND THEN
    RETURN ARRAY[]::text[];
  END IF;

  -- Explicit operator override if provided on the scheduled release payload.
  IF jsonb_typeof(v_rel.payload->'incomingSetCodes') = 'array'
     AND jsonb_array_length(v_rel.payload->'incomingSetCodes') > 0 THEN
    SELECT coalesce(array_agg(DISTINCT upper(btrim(code)) ORDER BY upper(btrim(code))), ARRAY[]::text[])
    INTO v_codes
    FROM jsonb_array_elements_text(v_rel.payload->'incomingSetCodes') AS t(code)
    WHERE length(btrim(code)) > 0;
    RETURN v_codes;
  END IF;

  -- UTC-anchored 9-month cutoff (avoids DST/month-length drift under non-UTC session timezones).
  v_cutoff_utc := ((v_rel.effective_at AT TIME ZONE 'UTC') + interval '9 months') AT TIME ZONE 'UTC';

  -- Infer newly entering 4-quarter unit(s): blocks rotating out > 9 months after activation
  -- (carryover blocks have 1, 2, or 3 quarters = 3, 6, or 9 months remaining).
  -- Date-only `rotatesOutAt` strings are anchored explicitly at UTC midnight to avoid session-TZ drift.
  BEGIN
    SELECT coalesce(array_agg(DISTINCT upper(btrim(s->>'code')) ORDER BY upper(btrim(s->>'code'))), ARRAY[]::text[])
    INTO v_codes
    FROM jsonb_array_elements(coalesce(v_rel.payload->'season'->'blocks', '[]'::jsonb)) AS blk
    CROSS JOIN LATERAL jsonb_array_elements(coalesce(blk->'sets', '[]'::jsonb)) AS s
    WHERE (blk->>'rotatesOutAt') IS NOT NULL
      AND (
        (
          (blk->>'rotatesOutAt') ~ '^\d{4}-\d{2}-\d{2}$'
          AND (((blk->>'rotatesOutAt')::date)::timestamp AT TIME ZONE 'UTC') > v_cutoff_utc
        )
        OR (
          (blk->>'rotatesOutAt') ~ '^\d{4}-\d{2}-\d{2}[T ].+(Z|[+-]\d{2}(:?\d{2})?)$'
          AND (blk->>'rotatesOutAt')::timestamptz > v_cutoff_utc
        )
      )
      AND length(btrim(coalesce(s->>'code', ''))) > 0;
  EXCEPTION
    WHEN invalid_datetime_format OR datetime_field_overflow THEN
      v_codes := ARRAY[]::text[];
  END;

  RETURN coalesce(v_codes, ARRAY[]::text[]);
END $$;

REVOKE ALL ON FUNCTION app.crucible_incoming_set_codes_for_season(timestamptz, boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 1b. Exact clamped `[8%, 32%]` community ballot share helper matching Rust `policy.rs`
--     (`clamp(4000/N + 6000 * w_i / total_w, 800, 3200)` normalized to `p_ballot_total_qty`)
--     Guarantees:
--       - Even a 0-vote bucket winner receives at least the 8% floor (never 0 packs when total > 0).
--       - No single winner exceeds the 32% cap (before normalization).
--       - Exact integer conservation: `sum(share) = p_ballot_total_qty`.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.compute_v6_ballot_shares(
  p_ballot_total_qty numeric,
  p_ballot_winners jsonb
) RETURNS TABLE(set_id uuid, ord bigint, share numeric)
LANGUAGE sql IMMUTABLE STRICT SET search_path = '' AS $$
  WITH items AS (
    SELECT
      (val->>'setId')::uuid AS set_id,
      ordinal::bigint AS ord,
      coalesce((val->>'weightedApprovals')::numeric, 0) AS w
    FROM jsonb_array_elements(p_ballot_winners) WITH ORDINALITY AS t(val, ordinal)
  ),
  stats AS (
    SELECT
      count(*)::numeric AS n,
      coalesce(sum(w), 0) AS total_w
    FROM items
  ),
  raw AS (
    SELECT
      i.set_id,
      i.ord,
      least(
        3200::numeric,
        greatest(
          800::numeric,
          div(4000::numeric, greatest(1::numeric, s.n))
            + CASE
                WHEN s.total_w > 0 THEN div(6000::numeric * i.w, s.total_w)
                ELSE div(6000::numeric, greatest(1::numeric, s.n))
              END
        )
      ) AS raw_bps
    FROM items i
    CROSS JOIN stats s
  ),
  raw_sum AS (
    SELECT greatest(1::numeric, coalesce(sum(raw_bps), 0)) AS sum_bps FROM raw
  ),
  floored AS (
    SELECT
      r.set_id,
      r.ord,
      div(p_ballot_total_qty * r.raw_bps, rs.sum_bps) AS base_share
    FROM raw r
    CROSS JOIN raw_sum rs
  ),
  leftover AS (
    SELECT p_ballot_total_qty - coalesce(sum(base_share), 0) AS rem FROM floored
  )
  SELECT
    f.set_id,
    f.ord,
    f.base_share + CASE WHEN (f.ord - 1) < l.rem THEN 1 ELSE 0 END AS share
  FROM floored f
  CROSS JOIN leftover l
  ORDER BY f.ord ASC;
$$;

REVOKE ALL ON FUNCTION app.compute_v6_ballot_shares(numeric, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 2. Wave unlocks: 50% / 75% / 100% for Crucible auto-drops, 33% / 67% / 100% otherwise
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_supply_pool_wave_unlocks() RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  updated_count integer := 0;
BEGIN
  UPDATE app.set_supply_pool p
  SET unlocked_pack_units = least(
        p.remaining_pack_units,
        greatest(
          0,
          (
            CASE
              WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 60.0
                THEN p.starting_pack_units
              WHEN p.release_ref LIKE 'crucible-quarterly:%' THEN
                CASE
                  WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                    THEN ceil((p.starting_pack_units::numeric * 3) / 4.0)::bigint
                  ELSE ceil(p.starting_pack_units::numeric / 2.0)::bigint
                END
              WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                THEN ceil((p.starting_pack_units::numeric * 2) / 3.0)::bigint
              ELSE ceil(p.starting_pack_units::numeric / 3.0)::bigint
            END
          ) - greatest(0, p.starting_pack_units - p.remaining_pack_units)
        )
      ),
      updated_at = now_ts
  WHERE p.state = 'active'
    AND p.origin IN ('quarterly', 'baseline', 'introduction')
    AND p.unlocked_pack_units < p.remaining_pack_units
    AND NOT EXISTS (
      SELECT 1
      FROM app.set_supply_pool newer
      WHERE upper(newer.set_code) = upper(p.set_code)
        AND newer.state = 'active'
        AND (newer.created_at > p.created_at OR (newer.created_at = p.created_at AND newer.id > p.id))
    )
    AND least(
          p.remaining_pack_units,
          greatest(
            0,
            (
              CASE
                WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 60.0
                  THEN p.starting_pack_units
                WHEN p.release_ref LIKE 'crucible-quarterly:%' THEN
                  CASE
                    WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                      THEN ceil((p.starting_pack_units::numeric * 3) / 4.0)::bigint
                    ELSE ceil(p.starting_pack_units::numeric / 2.0)::bigint
                  END
                WHEN extract(epoch FROM (now_ts - p.created_at)) / 86400.0 >= 30.0
                  THEN ceil((p.starting_pack_units::numeric * 2) / 3.0)::bigint
                ELSE ceil(p.starting_pack_units::numeric / 3.0)::bigint
              END
            ) - greatest(0, p.starting_pack_units - p.remaining_pack_units)
          )
        ) > p.unlocked_pack_units;

  GET DIAGNOSTICS updated_count = ROW_COUNT;
  RETURN updated_count;
END $$;

REVOKE ALL ON FUNCTION app.sweep_supply_pool_wave_unlocks()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 3. Unified Supply Ballot opening & `2 + 2 + 1` backend vote quota enforcement
-- ---------------------------------------------------------------------------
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
     AND NOT EXISTS (SELECT 1 FROM app.command_receipt WHERE principal_key = 'supply-season:' || previous::text AND scope = 'supply_drop_activated_v1' AND state = 'accepted') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'previous drop must activate before its successor candidate list freezes';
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
      ) AND NOT (
        (candidate ? 'slotKind')
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          JOIN app.card_set s ON upper(s.code) = upper(sp.set_code)
          WHERE sp.id = (product->>'recipeId')::uuid
            AND s.id = candidate_id
            AND sp.active
          FOR SHARE OF sp
        )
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

-- Enforce `2 Premier + 2 Supplemental + 1 Deep-Cut` (max 5 picks) on bucketed ballots
-- while preserving legacy <= 10 picks on unbucketed v1 ballots.
CREATE OR REPLACE FUNCTION app.replace_supply_ballot(
  p_actor uuid,
  p_season uuid,
  p_sets uuid[],
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  season_row app.season;
  opening app.command_receipt;
  next_revision numeric;
  has_buckets boolean;
  premier_cnt integer;
  supp_cnt integer;
  deep_cnt integer;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ballot replacement requires read committed retry';
  END IF;
  IF p_actor IS NULL OR p_season IS NULL OR p_request IS NULL
     OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_sets IS NULL OR array_ndims(p_sets) > 1 OR cardinality(p_sets) > 10
     OR array_position(p_sets, NULL) IS NOT NULL
     OR cardinality(p_sets) <> (SELECT count(DISTINCT id) FROM unnest(p_sets) id) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'up to ten distinct candidate approvals required';
  END IF;
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'supply_ballot_v1',
    p_season::text,
    jsonb_build_object('season', p_season, 'sets', p_sets)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  SELECT * INTO opening FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || p_season::text
    AND scope = 'supply_ballot_open_v1'
    AND state = 'accepted';
  IF season_row.id IS NULL OR opening.id IS NULL
     OR clock_timestamp() >= season_row.start_at - interval '168 hours' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('ballot', 'closed or unavailable'));
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM app.game_participation
    WHERE account_id = p_actor AND real_game AND own_turns >= 3 AND completed_at <= clock_timestamp()
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'qualifying real game required'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM unnest(p_sets) chosen
    WHERE NOT EXISTS (
      SELECT 1 FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate
      WHERE candidate->>'setId' = chosen::text
    )
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('sets', 'outside frozen candidates'));
  END IF;

  has_buckets := EXISTS (
    SELECT 1 FROM jsonb_array_elements(opening.normalized_source->'candidates') c WHERE c ? 'slotKind'
  );
  IF has_buckets THEN
    SELECT
      count(*) FILTER (WHERE coalesce(c->>'slotKind', 'premier') = 'premier'),
      count(*) FILTER (WHERE c->>'slotKind' = 'supplemental'),
      count(*) FILTER (WHERE c->>'slotKind' = 'deep_cut')
    INTO premier_cnt, supp_cnt, deep_cnt
    FROM unnest(p_sets) chosen
    JOIN jsonb_array_elements(opening.normalized_source->'candidates') c
      ON c->>'setId' = chosen::text;

    IF cardinality(p_sets) > 5 OR premier_cnt > 2 OR supp_cnt > 2 OR deep_cnt > 1 THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('sets', 'outside frozen candidates'));
    END IF;
  END IF;

  SELECT coalesce(max(revision), 0) + 1 INTO next_revision
  FROM app.set_ballot WHERE season_id = p_season AND account_id = p_actor;
  DELETE FROM app.set_ballot WHERE season_id = p_season AND account_id = p_actor;
  INSERT INTO app.set_ballot(season_id, account_id, set_id, revision)
  SELECT p_season, p_actor, id, next_revision FROM unnest(p_sets) id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', p_season, 'approvals', cardinality(p_sets)::text)
  );
END $$;

REVOKE ALL ON FUNCTION app.open_supply_ballot(uuid, jsonb), app.replace_supply_ballot(uuid, uuid, uuid[], uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Stage 1 (at cutoff = start_at - 168h): Immediate Tally & Results Publication
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.tally_quarterly_supply(p_season uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  opening app.command_receipt;
  receipt app.command_receipt;
  cutoff timestamptz;
  month_start timestamp;
  month_index integer;
  count_value numeric;
  total_population numeric := 0;
  members_hash text;
  population jsonb := '[]';
  tallies jsonb;
  ballot_winners jsonb := '[]';
  crucible_winners jsonb := '[]';
  winners_with_qty jsonb := '[]';
  raw_winners jsonb := '[]';
  candidate_count integer;
  is_v5 boolean;
  quantity numeric;
  source jsonb;
  allocation_ref text;
  selected jsonb;
  share numeric;
  set_index bigint := 0;
  crucible_index bigint := 0;
  set_leftover numeric := 0;
  crucible_codes text[] := ARRAY[]::text[];
  crucible_set_ids uuid[] := ARRAY[]::uuid[];
  crucible_count integer := 0;
  crucible_share_bps integer := 0;
  crucible_total_qty numeric := 0;
  ballot_total_qty numeric := 0;
  crucible_leftover numeric := 0;
  is_crucible_row boolean := false;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply requires read committed retry';
  END IF;
  IF p_season IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'supply season required';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('supply-population-cutoff-v1', 0));
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'supply season missing';
  END IF;
  cutoff := season_row.start_at - interval '168 hours';
  IF clock_timestamp() < cutoff THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply ballot cutoff has not elapsed';
  END IF;
  SELECT * INTO opening FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || p_season::text
    AND scope = 'supply_ballot_open_v1'
    AND state = 'accepted';
  IF opening.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified frozen ballot required';
  END IF;

  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES (
    'supply-season:' || p_season::text,
    'supply_ballot_result_v1',
    p_season::text,
    'initial',
    app.auth_json_hash(jsonb_build_object('season', p_season, 'opening', opening.id)),
    'pending',
    ''
  )
  ON CONFLICT DO NOTHING
  RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text
      AND scope = 'supply_ballot_result_v1'
      AND request_ref = 'initial'
    FOR UPDATE;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;

  month_start := date_trunc('month', cutoff AT TIME ZONE 'UTC');
  FOR month_index IN REVERSE 3..1 LOOP
    SELECT count(*), encode(sha256(convert_to(coalesce(string_agg(account_id::text, ',' ORDER BY account_id), ''), 'UTF8')), 'hex')
    INTO count_value, members_hash
    FROM (
      SELECT DISTINCT account_id
      FROM app.game_participation
      WHERE real_game
        AND own_turns >= 3
        AND completed_at >= (month_start - make_interval(months => month_index)) AT TIME ZONE 'UTC'
        AND completed_at < (month_start - make_interval(months => month_index - 1)) AT TIME ZONE 'UTC'
    ) accounts;
    total_population := total_population + count_value;
    population := population || jsonb_build_array(jsonb_build_object(
      'month', to_char(month_start - make_interval(months => month_index), 'YYYY-MM'),
      'accounts', count_value::text,
      'accountSetHash', 'sha256:' || members_hash
    ));
  END LOOP;

  quantity := div((opening.normalized_source->>'supplyCoefficient')::numeric * total_population, 3);
  candidate_count := jsonb_array_length(opening.normalized_source->'candidates');
  is_v5 := candidate_count >= 5 AND EXISTS (
    SELECT 1 FROM jsonb_array_elements(opening.normalized_source->'candidates') c WHERE c ? 'slotKind'
  );

  IF NOT is_v5 THEN
    -- Preserve exact legacy v1 schema (used by legacy integrity tests).
    SELECT jsonb_agg(jsonb_build_object('setId', set_id, 'approvals', approvals::text, 'draw', draw) ORDER BY approvals DESC, draw, set_id)
    INTO tallies
    FROM (
      SELECT
        (candidate_value->>'setId')::uuid AS set_id,
        (SELECT count(*) FROM app.set_ballot b WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid) AS approvals,
        encode(sha256(convert_to((opening.normalized_source->>'tieSeed') || ':' || (candidate_value->>'setId'), 'UTF8')), 'hex') AS draw
      FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate_value
    ) counts;
    SELECT jsonb_agg(value ORDER BY ordinal) INTO raw_winners
    FROM jsonb_array_elements(tallies) WITH ORDINALITY rows(value, ordinal)
    WHERE ordinal <= 5;
    IF coalesce(jsonb_array_length(raw_winners), 0) <> 5 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'five eligible winners required';
    END IF;
    set_leftover := mod(quantity, 5);
    FOR selected IN
      SELECT value FROM jsonb_array_elements(raw_winners) AS w(value)
      ORDER BY value->>'setId' ASC
    LOOP
      share := div(quantity, 5) + CASE WHEN set_index < set_leftover THEN 1 ELSE 0 END;
      set_index := set_index + 1;
      winners_with_qty := winners_with_qty || jsonb_build_array(
        selected || jsonb_build_object('dropQuantity', share::text)
      );
    END LOOP;
    source := jsonb_build_object(
      'version', 'quarterly-supply-v1',
      'seasonId', p_season,
      'openingReceiptId', opening.id,
      'openingHash', opening.payload_hash,
      'cutoff', to_char(cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'population', population,
      'populationSum', total_population::text,
      'coefficient', opening.normalized_source->>'supplyCoefficient',
      'quantity', quantity::text,
      'tallies', tallies,
      'winners', winners_with_qty
    );
  ELSE
    -- 1. Resolve published Crucible incoming sets activating on season_row.start_at.
    crucible_codes := app.crucible_incoming_set_codes_for_season(season_row.start_at, true);

    IF cardinality(crucible_codes) > 0 THEN
      SELECT
        coalesce(array_agg(cs.id ORDER BY upper(cs.code), cs.id), ARRAY[]::uuid[]),
        coalesce(jsonb_agg(
          jsonb_build_object(
            'setId', cs.id::text,
            'setCode', upper(cs.code),
            'slotKind', 'crucible',
            'isCrucibleAuto', true,
            'approvals', '0',
            'weightedApprovals', '0',
            'draw', encode(sha256(convert_to((opening.normalized_source->>'tieSeed') || ':crucible:' || cs.id::text, 'UTF8')), 'hex')
          )
          ORDER BY upper(cs.code), cs.id
        ), '[]'::jsonb)
      INTO crucible_set_ids, crucible_winners
      FROM app.card_set cs
      WHERE upper(coalesce(cs.code, '')) = ANY(crucible_codes)
        AND app.catalogue_source_visible(cs.catalogue_receipt_id)
        AND NOT app.is_excluded_non_product_set(cs.code, cs.name)
        AND (
          EXISTS (
            SELECT 1
            FROM app.booster_product bp
            JOIN app.booster_recipe pr
              ON pr.product_id = bp.id
             AND pr.qualified_at IS NOT NULL
             AND pr.opening_qualified_at IS NOT NULL
            WHERE bp.set_id = cs.id
          )
          OR EXISTS (
            SELECT 1
            FROM app.sealed_product sp
            WHERE upper(sp.set_code) = upper(cs.code)
              AND sp.active
          )
        );
      crucible_count := coalesce(cardinality(crucible_set_ids), 0);
    END IF;

    -- 2. Tally community ballot using exact 1/m proportional approval weight (lcm(1..10) = 2520),
    --    ignoring any mid-ballot Crucible sets so early voters are not diluted.
    WITH voter_weights AS (
      SELECT account_id, div(2520::numeric, count(*)::numeric) AS w
      FROM app.set_ballot
      WHERE season_id = p_season
        AND NOT (set_id = ANY(crucible_set_ids))
      GROUP BY account_id
    ),
    counts AS (
      SELECT
        (candidate_value->>'setId')::uuid AS set_id,
        coalesce(candidate_value->>'slotKind', 'premier') AS slot_kind,
        coalesce((SELECT count(*) FROM app.set_ballot b WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid), 0) AS approvals,
        coalesce((SELECT sum(vw.w) FROM app.set_ballot b JOIN voter_weights vw ON vw.account_id = b.account_id WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid), 0) AS weighted_approvals,
        encode(sha256(convert_to((opening.normalized_source->>'tieSeed') || ':' || (candidate_value->>'setId'), 'UTF8')), 'hex') AS draw
      FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate_value
    )
    SELECT jsonb_agg(jsonb_build_object(
      'setId', set_id,
      'slotKind', slot_kind,
      'approvals', approvals::text,
      'weightedApprovals', weighted_approvals::text,
      'draw', draw
    ) ORDER BY weighted_approvals DESC, approvals DESC, draw, set_id)
    INTO tallies
    FROM counts;

    -- 3. Select 2 Premier + 2 Supplemental + 1 Deep-Cut (= 5 community winners),
    --    deduplicating any set covered by the automatic Crucible drop.
    WITH eligible_ranked AS (
      SELECT
        value,
        value->>'slotKind' AS slot_kind,
        row_number() OVER (PARTITION BY value->>'slotKind' ORDER BY ordinal) AS bucket_rank,
        ordinal
      FROM jsonb_array_elements(tallies) WITH ORDINALITY AS t(value, ordinal)
      WHERE NOT ((value->>'setId')::uuid = ANY(crucible_set_ids))
    ),
    bucket_picks AS (
      SELECT value, ordinal FROM eligible_ranked
      WHERE (slot_kind = 'premier' AND bucket_rank <= 2)
         OR (slot_kind = 'supplemental' AND bucket_rank <= 2)
         OR (slot_kind = 'deep_cut' AND bucket_rank <= 1)
    ),
    backfill AS (
      SELECT r.value, r.ordinal FROM eligible_ranked r
      WHERE NOT EXISTS (SELECT 1 FROM bucket_picks bp WHERE bp.ordinal = r.ordinal)
      ORDER BY r.ordinal
      LIMIT greatest(0, 5 - (SELECT count(*) FROM bucket_picks))
    ),
    combined AS (
      SELECT value, ordinal FROM bucket_picks
      UNION ALL
      SELECT value, ordinal FROM backfill
    )
    SELECT coalesce(jsonb_agg(value ORDER BY ordinal), '[]'::jsonb)
    INTO ballot_winners
    FROM combined;

    IF coalesce(jsonb_array_length(ballot_winners), 0) <> 5 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'five eligible winners required';
    END IF;

    -- 4. Budget split: min(30%, 12% * crucible_count) for Crucible auto-drop,
    --    remainder distributed across the 5 ballot winners via clamped [8%, 32%] shares
    --    with exact integer pack conservation.
    IF crucible_count > 0 THEN
      crucible_share_bps := least(3000, crucible_count * 1200);
      crucible_total_qty := div(quantity * crucible_share_bps::numeric, 10000);
      crucible_leftover := mod(crucible_total_qty, crucible_count::numeric);
    ELSE
      crucible_share_bps := 0;
      crucible_total_qty := 0;
      crucible_leftover := 0;
    END IF;
    ballot_total_qty := quantity - crucible_total_qty;

    -- Append 5 community ballot winners with exact clamped shares.
    SELECT coalesce(jsonb_agg(
      (bw.val || jsonb_build_object('dropQuantity', sh.share::text))
      ORDER BY sh.ord ASC
    ), '[]'::jsonb)
    INTO winners_with_qty
    FROM jsonb_array_elements(ballot_winners) WITH ORDINALITY AS bw(val, ord)
    JOIN app.compute_v6_ballot_shares(ballot_total_qty, ballot_winners) AS sh
      ON sh.ord = bw.ord;

    -- Append Crucible auto-drop winners in deterministic set-code order.
    FOR selected IN
      SELECT value FROM jsonb_array_elements(crucible_winners) WITH ORDINALITY AS w(value, ord)
      ORDER BY ord ASC
    LOOP
      share := div(crucible_total_qty, crucible_count::numeric)
        + CASE WHEN crucible_index < crucible_leftover THEN 1 ELSE 0 END;
      crucible_index := crucible_index + 1;
      winners_with_qty := winners_with_qty || jsonb_build_array(
        selected || jsonb_build_object('dropQuantity', share::text)
      );
    END LOOP;

    source := jsonb_build_object(
      'version', 'quarterly-supply-v6',
      'seasonId', p_season,
      'openingReceiptId', opening.id,
      'openingHash', opening.payload_hash,
      'cutoff', to_char(cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'population', population,
      'populationSum', total_population::text,
      'coefficient', opening.normalized_source->>'supplyCoefficient',
      'quantity', quantity::text,
      'slotCount', 5,
      'crucibleSetCount', crucible_count,
      'crucibleShareBps', crucible_share_bps,
      'tallies', tallies,
      'winners', winners_with_qty
    );
  END IF;

  allocation_ref := 'sha256:' || app.auth_json_hash(source);

  UPDATE app.command_receipt SET normalized_source = source WHERE id = receipt.id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', p_season,
      'allocationRef', allocation_ref,
      'quantity', quantity::text,
      'windows', '[]'
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.tally_quarterly_supply(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5. Stage 2 (at Quarter Start = start_at): Activate Supply Drops & Set Pools
--    Publishes to ONE authoritative stock ledger per set (unified `set_supply_pool`
--    when active `sealed_product` SKUs exist; legacy `supply_stock` otherwise) so
--    no set ever receives 2x supply across both endpoints.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.activate_quarterly_supply_drop(p_season uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  opening app.command_receipt;
  tally_receipt app.command_receipt;
  activation app.command_receipt;
  source jsonb;
  is_v5 boolean;
  allocation_ref text;
  quantity numeric;
  selected jsonb;
  candidate jsonb;
  product jsonb;
  drop_id uuid;
  share numeric;
  total_weight numeric;
  assigned numeric;
  leftovers numeric;
  product_quantity numeric;
  product_index bigint;
  windows jsonb := '[]';
  window_id uuid;
  is_crucible_row boolean;
  sel_set_id uuid;
  sel_set_code text;
  sel_set_type text;
  sel_released_at date;
  sel_set_name text;
  has_sealed_skus boolean;
  ratio_bps integer;
  wave1_unlock bigint;
  release_ref text;
  pool_res jsonb;
  fallback_products jsonb;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply requires read committed retry';
  END IF;
  IF p_season IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'supply season required';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('supply-population-cutoff-v1', 0));
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'supply season missing';
  END IF;
  IF clock_timestamp() < season_row.start_at THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply quarter has not started';
  END IF;

  SELECT * INTO opening FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || p_season::text
    AND scope = 'supply_ballot_open_v1'
    AND state = 'accepted';
  IF opening.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified frozen ballot required';
  END IF;

  -- Ensure Stage 1 tally is finalized before activating drops.
  SELECT * INTO tally_receipt FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || p_season::text
    AND scope = 'supply_ballot_result_v1'
    AND state = 'accepted';
  IF tally_receipt.id IS NULL THEN
    PERFORM app.tally_quarterly_supply(p_season);
    SELECT * INTO STRICT tally_receipt FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text
      AND scope = 'supply_ballot_result_v1'
      AND state = 'accepted';
  END IF;

  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES (
    'supply-season:' || p_season::text,
    'supply_drop_activated_v1',
    p_season::text,
    'initial',
    app.auth_json_hash(jsonb_build_object('season', p_season, 'tally', tally_receipt.id)),
    'pending',
    ''
  )
  ON CONFLICT DO NOTHING
  RETURNING * INTO activation;
  IF activation.id IS NULL THEN
    SELECT * INTO STRICT activation FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text
      AND scope = 'supply_drop_activated_v1'
      AND request_ref = 'initial'
    FOR UPDATE;
    IF activation.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply activation pending';
    END IF;
    RETURN activation.response_payload;
  END IF;

  source := tally_receipt.normalized_source;
  is_v5 := coalesce(source->>'version', 'quarterly-supply-v1') <> 'quarterly-supply-v1';
  allocation_ref := 'sha256:' || app.auth_json_hash(source);
  quantity := coalesce((source->>'quantity')::numeric, 0);

  FOR selected IN
    SELECT value FROM jsonb_array_elements(source->'winners') WITH ORDINALITY AS w(value, ord)
    ORDER BY CASE WHEN is_v5 THEN ord ELSE 0 END ASC, value->>'setId' ASC
  LOOP
    is_crucible_row := is_v5 AND coalesce((selected->>'isCrucibleAuto')::boolean, false);
    sel_set_id := (selected->>'setId')::uuid;
    share := coalesce((selected->>'dropQuantity')::numeric, 0);

    INSERT INTO app.supply_drop(season_id, set_id, population_snapshot_ref, quantity, policy_ref)
    VALUES (
      p_season,
      sel_set_id,
      allocation_ref,
      share,
      CASE
        WHEN is_crucible_row THEN 'crucible-rotation-auto-v1'
        WHEN is_v5 THEN 'quarterly-real-game-v6'
        ELSE 'quarterly-real-game-v1'
      END
    ) RETURNING id INTO drop_id;

    SELECT upper(cs.code), lower(coalesce(cs.set_type, '')), cs.released_at, coalesce(cs.name, '')
    INTO sel_set_code, sel_set_type, sel_released_at, sel_set_name
    FROM app.card_set cs
    WHERE cs.id = sel_set_id;

    has_sealed_skus := is_v5 AND sel_set_code IS NOT NULL AND EXISTS (
      SELECT 1 FROM app.sealed_product sp WHERE upper(sp.set_code) = sel_set_code AND sp.active
    );

    -- Single authoritative stock ledger per set:
    --   - Unified `set_supply_pool` for v6 sets with active sealed_product SKUs.
    --   - Legacy `supply_stock` (`publish_supply_window`) for v1 or booster-recipe-only sets.
    IF has_sealed_skus THEN
      IF share > 0 THEN
        UPDATE app.set_supply_pool
        SET state = 'retired', updated_at = clock_timestamp()
        WHERE upper(set_code) = sel_set_code
          AND state = 'active'
          AND reserved_pack_units = 0;

        -- Historical print-run scarcity tiers matching 20261209000200_softened_ratio_scarcity_and_core_set_base_price.sql.
        ratio_bps := CASE
          WHEN sel_set_code = 'LEA' THEN 300
          WHEN sel_set_code = 'LEB' THEN 500
          WHEN sel_set_code IN ('2ED', 'ARN', 'ATQ', 'LEG', 'DRK', 'FEM', '3ED')
            OR (sel_released_at IS NOT NULL AND sel_released_at < date '1995-01-01') THEN 1200
          WHEN sel_released_at IS NOT NULL AND sel_released_at < date '2009-01-01' THEN 2500
          WHEN sel_set_type = 'masters'
            OR lower(sel_set_name) LIKE '%remastered%' THEN 3500
          WHEN sel_released_at IS NOT NULL AND sel_released_at < date '2020-01-01' THEN 5000
          WHEN sel_set_type IN ('draft_innovation', 'commander')
            OR lower(sel_set_name) LIKE '%horizons%'
            OR lower(sel_set_name) LIKE '%commander legends%' THEN 6500
          ELSE 10000
        END;

        IF is_crucible_row THEN
          wave1_unlock := ceil(share::numeric / 2.0)::bigint;
          release_ref := 'crucible-quarterly:' || p_season::text || ':' || sel_set_code;
        ELSE
          wave1_unlock := ceil(share::numeric / 3.0)::bigint;
          release_ref := 'quarterly-ballot:' || p_season::text || ':' || sel_set_code;
        END IF;

        pool_res := app.publish_set_supply_pool(
          sel_set_code,
          share::bigint,
          share::bigint,
          ratio_bps,
          least(share::bigint, greatest(1::bigint, wave1_unlock)),
          'quarterly',
          release_ref
        );
        IF coalesce(pool_res->>'status', '') <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'publish_set_supply_pool failed: ' || coalesce(pool_res::text, 'null');
        END IF;
      END IF;
    ELSE
      SELECT value INTO candidate
      FROM jsonb_array_elements(opening.normalized_source->'candidates')
      WHERE value->>'setId' = selected->>'setId'
      LIMIT 1;

      IF candidate IS NULL AND is_crucible_row THEN
        SELECT coalesce(jsonb_agg(jsonb_build_object(
          'recipeId', pr.id::text,
          'weight', '1',
          'normalQuantity', greatest(1, share)::text,
          'modifierN', '1',
          'modifierD', '1',
          'modifierRef', 'sha256:' || encode(sha256(convert_to('crucible-mod:' || pr.id::text, 'UTF8')), 'hex')
        ) ORDER BY pr.id), '[]'::jsonb)
        INTO fallback_products
        FROM (
          SELECT DISTINCT ON (bp.set_id) pr.id
          FROM app.booster_product bp
          JOIN app.booster_recipe pr
            ON pr.product_id = bp.id
           AND pr.qualified_at IS NOT NULL
           AND pr.opening_qualified_at IS NOT NULL
          WHERE bp.set_id = sel_set_id
          ORDER BY bp.set_id, pr.id
        ) pr;
        candidate := jsonb_build_object('setId', sel_set_id::text, 'products', fallback_products);
      END IF;

      IF candidate IS NOT NULL AND jsonb_array_length(coalesce(candidate->'products', '[]'::jsonb)) > 0 THEN
        SELECT coalesce(sum((p->>'weight')::numeric), 0) INTO total_weight
        FROM jsonb_array_elements(candidate->'products') p
        JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid;

        IF total_weight > 0 THEN
          SELECT coalesce(sum(div(share * (p->>'weight')::numeric, total_weight)), 0) INTO assigned
          FROM jsonb_array_elements(candidate->'products') p
          JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid;
          leftovers := share - assigned;
          product_index := 0;

          FOR product IN
            SELECT p FROM jsonb_array_elements(candidate->'products') p
            JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid
            ORDER BY r.product_id
          LOOP
            product_quantity := div(share * (product->>'weight')::numeric, total_weight)
              + CASE WHEN product_index < leftovers THEN 1 ELSE 0 END;
            product_index := product_index + 1;
            IF product_quantity > 0 THEN
              window_id := app.publish_supply_window(
                (product->>'recipeId')::uuid,
                product_quantity,
                CASE WHEN is_v5 THEN product_quantity ELSE (product->>'normalQuantity')::numeric END,
                (product->>'modifierN')::numeric,
                (product->>'modifierD')::numeric,
                product->>'modifierRef',
                'quarterly-v1:' || tally_receipt.id::text || ':' || (product->>'recipeId'),
                'quarterly',
                drop_id,
                allocation_ref,
                NULL
              );
              windows := windows || jsonb_build_array(jsonb_build_object(
                'recipeId', product->>'recipeId',
                'windowId', window_id,
                'quantity', product_quantity::text
              ));
            END IF;
          END LOOP;
        END IF;
      END IF;
    END IF;
  END LOOP;

  RETURN app.finish_account_command(
    activation.id,
    true,
    jsonb_build_object(
      'resourceId', p_season,
      'allocationRef', allocation_ref,
      'quantity', quantity::text,
      'windows', windows::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.activate_quarterly_supply_drop(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Backwards-compatible single-call entrypoint (tallies + activates at quarter start).
CREATE OR REPLACE FUNCTION app.finalize_quarterly_supply(p_season uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  RETURN app.activate_quarterly_supply_drop(p_season);
END $$;

REVOKE ALL ON FUNCTION app.finalize_quarterly_supply(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5b. Deferred integrity triggers updated in lockstep for `quarterly-supply-v6`,
--     Crucible auto-drops, clamped `[8%, 32%]` shares, and unified `set_supply_pool`.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.check_quarterly_drop_source() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  expected_share numeric;
  set_order bigint;
  total_quantity numeric;
  source_version text;
  expected_slots integer;
  expected_policy text;
  winner_weight numeric;
  total_w numeric;
  assigned_w numeric;
  leftover_w numeric;
  is_crucible_row boolean := false;
  crucible_count integer := 0;
  crucible_bps integer := 0;
  crucible_total_qty numeric := 0;
  ballot_total_qty numeric := 0;
  crucible_leftover numeric := 0;
  crucible_ord bigint;
  ballot_winners jsonb;
  set_code_upper text;
  expected_pool_ref text;
  stock_sum numeric;
  pool_units numeric;
BEGIN
  SELECT * INTO receipt FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || NEW.season_id::text
    AND scope = 'supply_ballot_result_v1'
    AND state = 'accepted';
  source_version := receipt.normalized_source->>'version';
  IF receipt.id IS NULL
     OR source_version NOT IN ('quarterly-supply-v1', 'quarterly-supply-v6')
     OR NEW.population_snapshot_ref IS DISTINCT FROM 'sha256:' || app.auth_json_hash(receipt.normalized_source) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly allocation requires its accepted normalized source';
  END IF;
  total_quantity := (receipt.normalized_source->>'quantity')::numeric;

  IF source_version = 'quarterly-supply-v6' THEN
    SELECT coalesce((w->>'isCrucibleAuto')::boolean, false)
    INTO is_crucible_row
    FROM jsonb_array_elements(receipt.normalized_source->'winners') w
    WHERE w->>'setId' = NEW.set_id::text
    LIMIT 1;
    IF NOT FOUND THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'drop set is outside the accepted v6 winners';
    END IF;

    expected_policy := CASE WHEN is_crucible_row THEN 'crucible-rotation-auto-v1' ELSE 'quarterly-real-game-v6' END;
    IF NEW.policy_ref IS DISTINCT FROM expected_policy THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly v6 policy_ref mismatch';
    END IF;

    crucible_count := coalesce((receipt.normalized_source->>'crucibleSetCount')::integer, 0);
    IF crucible_count > 0 THEN
      crucible_bps := least(3000, crucible_count * 1200);
      crucible_total_qty := div(total_quantity * crucible_bps::numeric, 10000);
      crucible_leftover := mod(crucible_total_qty, crucible_count::numeric);
    END IF;
    ballot_total_qty := total_quantity - crucible_total_qty;

    IF is_crucible_row THEN
      SELECT ord - 1 INTO crucible_ord
      FROM (
        SELECT w, row_number() OVER (ORDER BY orig_ord ASC) AS ord
        FROM jsonb_array_elements(receipt.normalized_source->'winners') WITH ORDINALITY AS t(w, orig_ord)
        WHERE coalesce((w->>'isCrucibleAuto')::boolean, false)
      ) cw
      WHERE cw.w->>'setId' = NEW.set_id::text;
      expected_share := div(crucible_total_qty, crucible_count::numeric)
        + CASE WHEN crucible_ord < crucible_leftover THEN 1 ELSE 0 END;
    ELSE
      SELECT coalesce(jsonb_agg(w ORDER BY orig_ord ASC), '[]'::jsonb)
      INTO ballot_winners
      FROM jsonb_array_elements(receipt.normalized_source->'winners') WITH ORDINALITY AS t(w, orig_ord)
      WHERE NOT coalesce((w->>'isCrucibleAuto')::boolean, false);

      SELECT sh.share INTO expected_share
      FROM app.compute_v6_ballot_shares(ballot_total_qty, ballot_winners) sh
      WHERE sh.set_id = NEW.set_id;
    END IF;

    IF NEW.quantity <> expected_share THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly v6 set quantity must match accepted allocation';
    END IF;

    IF expected_share > 0 THEN
      SELECT coalesce(sum(starting_quantity), 0) INTO stock_sum
      FROM app.supply_stock
      WHERE drop_id = NEW.id AND origin = 'quarterly' AND allocation_ref = NEW.population_snapshot_ref;

      SELECT upper(code) INTO set_code_upper FROM app.card_set WHERE id = NEW.set_id;
      expected_pool_ref := (CASE WHEN is_crucible_row THEN 'crucible-quarterly:' ELSE 'quarterly-ballot:' END)
        || NEW.season_id::text || ':' || coalesce(set_code_upper, '');

      SELECT coalesce(sum(starting_pack_units), 0) INTO pool_units
      FROM app.set_supply_pool
      WHERE release_ref = expected_pool_ref AND origin = 'quarterly';

      -- Exactly one authoritative ledger must conserve expected_share (never 0, never 2x).
      IF NOT ((stock_sum = expected_share AND pool_units = 0) OR (pool_units = expected_share AND stock_sum = 0)) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly v6 stock or set_supply_pool must conserve accepted allocation';
      END IF;
    END IF;

    IF (SELECT count(*) FROM app.supply_drop WHERE season_id = NEW.season_id AND policy_ref = 'quarterly-real-game-v6') <> 5
       OR (SELECT count(*) FROM app.supply_drop WHERE season_id = NEW.season_id AND policy_ref = 'crucible-rotation-auto-v1') <> crucible_count THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly v6 result requires exact 5 ballot + Crucible slot counts';
    END IF;
    RETURN NULL;
  END IF;

  expected_slots := 5;
  expected_policy := 'quarterly-real-game-v1';
  SELECT ordinal - 1 INTO set_order
  FROM (
    SELECT value, row_number() OVER (ORDER BY value->>'setId') AS ordinal
    FROM jsonb_array_elements(receipt.normalized_source->'winners')
  ) selected
  WHERE value->>'setId' = NEW.set_id::text;
  IF set_order IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'drop set is outside the five accepted winners';
  END IF;
  expected_share := div(total_quantity, 5) + CASE WHEN set_order < mod(total_quantity, 5) THEN 1 ELSE 0 END;

  IF NEW.quantity <> expected_share
     OR (SELECT coalesce(sum(starting_quantity), 0) FROM app.supply_stock WHERE drop_id = NEW.id AND origin = 'quarterly' AND allocation_ref = NEW.population_snapshot_ref) <> expected_share THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly set quantity and product stock must conserve the accepted allocation';
  END IF;
  IF (SELECT count(*) FROM app.supply_drop WHERE season_id = NEW.season_id AND policy_ref = expected_policy) <> expected_slots THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly result requires the exact accepted drop slot count';
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.check_quarterly_drop_source()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.check_quarterly_stock_source() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  drop_row app.supply_drop;
  receipt app.command_receipt;
  opening app.command_receipt;
  candidate jsonb;
  product jsonb;
  total_weight numeric;
  assigned numeric;
  ordinal bigint;
  expected numeric;
BEGIN
  IF NEW.drop_id IS NULL THEN RETURN NULL; END IF;
  SELECT * INTO STRICT drop_row FROM app.supply_drop WHERE id = NEW.drop_id;
  SELECT * INTO receipt FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || drop_row.season_id::text
    AND scope = 'supply_ballot_result_v1'
    AND state = 'accepted';
  IF receipt.id IS NULL OR NEW.origin <> 'quarterly'
     OR NEW.allocation_ref IS DISTINCT FROM drop_row.population_snapshot_ref THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'stock requires its accepted quarterly allocation source';
  END IF;
  SELECT * INTO opening FROM app.command_receipt
  WHERE id = (receipt.normalized_source->>'openingReceiptId')::uuid
    AND state = 'accepted'
    AND scope = 'supply_ballot_open_v1';
  SELECT value INTO candidate
  FROM jsonb_array_elements(opening.normalized_source->'candidates')
  WHERE value->>'setId' = drop_row.set_id::text
  LIMIT 1;

  -- Crucible auto-drop sets excluded from ballot candidates validate directly against
  -- their qualified booster_recipe for drop_row.set_id.
  IF candidate IS NULL AND drop_row.policy_ref = 'crucible-rotation-auto-v1' THEN
    IF NOT EXISTS (
      SELECT 1
      FROM app.booster_recipe r
      JOIN app.booster_product bp ON bp.id = r.product_id
      WHERE r.id = NEW.recipe_id
        AND bp.set_id = drop_row.set_id
        AND r.qualified_at IS NOT NULL
        AND r.opening_qualified_at IS NOT NULL
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'crucible stock recipe is outside qualified set recipes';
    END IF;
    IF NEW.starting_quantity <= 0
       OR (SELECT coalesce(sum(starting_quantity), 0) FROM app.supply_stock WHERE drop_id = drop_row.id) <> drop_row.quantity
       OR EXISTS (SELECT 1 FROM app.supply_stock WHERE drop_id = drop_row.id AND (origin <> 'quarterly' OR allocation_ref IS DISTINCT FROM drop_row.population_snapshot_ref)) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'crucible stock must conserve the immutable set budget';
    END IF;
    RETURN NULL;
  END IF;

  SELECT sum((p->>'weight')::numeric) INTO total_weight
  FROM jsonb_array_elements(candidate->'products') p
  JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid;

  SELECT sum(div(drop_row.quantity * (p->>'weight')::numeric, total_weight)) INTO assigned
  FROM jsonb_array_elements(candidate->'products') p
  JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid;

  SELECT value, index_value - 1 INTO product, ordinal FROM (
    SELECT p AS value, row_number() OVER (ORDER BY r.product_id) AS index_value
    FROM jsonb_array_elements(candidate->'products') p
    JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid
  ) products WHERE value->>'recipeId' = NEW.recipe_id::text;

  IF product IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly stock recipe is outside frozen product configuration';
  END IF;
  expected := div(drop_row.quantity * (product->>'weight')::numeric, total_weight)
    + CASE WHEN ordinal < drop_row.quantity - assigned THEN 1 ELSE 0 END;
  IF expected <= 0 OR NEW.starting_quantity <> expected
     OR (SELECT coalesce(sum(starting_quantity), 0) FROM app.supply_stock WHERE drop_id = drop_row.id) <> drop_row.quantity
     OR EXISTS (SELECT 1 FROM app.supply_stock WHERE drop_id = drop_row.id AND (origin <> 'quarterly' OR allocation_ref IS DISTINCT FROM drop_row.population_snapshot_ref)) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly product weights and stock must conserve the immutable set budget';
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.check_quarterly_stock_source()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 6. Read supply ballot: expose frozen `dropQuantity` immediately once tallied
--    at cutoff and eliminate cutoff-millisecond `open_now` vs `final` race.
-- ---------------------------------------------------------------------------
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
  open_now := final.id IS NULL AND clock_timestamp() < cutoff;
  SELECT state = 'active' INTO active FROM app.account WHERE id = actor;
  qualified := EXISTS(SELECT 1 FROM app.game_participation WHERE account_id = actor AND real_game AND own_turns >= 3 AND completed_at <= clock_timestamp());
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
      'dropQuantity', CASE WHEN final.id IS NOT NULL THEN coalesce(
        (SELECT quantity::text FROM app.supply_drop WHERE season_id = p_season AND set_id = s.id),
        (SELECT w->>'dropQuantity' FROM jsonb_array_elements(final.normalized_source->'winners') w WHERE w->>'setId' = s.id::text LIMIT 1)
      ) END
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

REVOKE ALL ON FUNCTION app.read_supply_ballot(uuid, uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_supply_ballot(uuid, uuid, integer)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 7. Automated Quarterly Sweep:
--    - 1-week breather after quarter start before opening next ballot (UTC +7d)
--    - Instant results publication right at cutoff (start_at - 168h)
--    - Automatic supply drop activation right on quarter start (Day 0) with
--      `SET CONSTRAINTS ... IMMEDIATE` inside the per-season exception handler
--      so any integrity failure is isolated to that season, never rolling back cron.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_quarterly_seasons_and_supply() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  cur_q_utc timestamp := date_trunc('quarter', now_ts AT TIME ZONE 'UTC');
  next_q_utc timestamp := cur_q_utc + interval '3 months';
  after_q_utc timestamp := cur_q_utc + interval '6 months';
  cur_q_start timestamptz := cur_q_utc AT TIME ZONE 'UTC';
  next_q_start timestamptz := next_q_utc AT TIME ZONE 'UTC';
  after_q_start timestamptz := after_q_utc AT TIME ZONE 'UTC';
  template_row record;
  ended_season record;
  upcoming_season record;
  due_tally record;
  due_drop record;
  cutoff_deep date := (now_ts AT TIME ZONE 'UTC')::date - interval '5 years';
  published_crucible_codes text[];
  candidates jsonb;
  candidate_count integer;
  manifest jsonb;
  seasons_created integer := 0;
  seasons_finalized integer := 0;
  ballots_opened integer := 0;
  ballots_tallied integer := 0;
  drops_activated integer := 0;
  waves_unlocked integer := 0;
  sweep_errors integer := 0;
  added integer := 0;
BEGIN
  -- 1a. Retire any superseded older active pools once their event reservations have cleared.
  UPDATE app.set_supply_pool old_p
  SET state = 'retired', updated_at = now_ts
  WHERE old_p.state = 'active'
    AND old_p.reserved_pack_units = 0
    AND EXISTS (
      SELECT 1
      FROM app.set_supply_pool newer
      WHERE upper(newer.set_code) = upper(old_p.set_code)
        AND newer.state = 'active'
        AND (newer.created_at > old_p.created_at OR (newer.created_at = old_p.created_at AND newer.id > old_p.id))
    );

  -- 1b. Advance Wave 2 / Wave 3 unlocks for active wave-gated supply pools.
  waves_unlocked := app.sweep_supply_pool_wave_unlocks();

  -- 2. Ensure current and upcoming quarterly seasons exist (bootstrapping cleanly even on an
  --    empty `app.season` table using the table's canonical default `elo-v1` ranking policy, and
  --    promoting a rolled-over `'planned'` current quarter to `'active'`).
  SELECT policy_ref, ranking_policy INTO template_row
  FROM app.season
  ORDER BY start_at DESC
  LIMIT 1;

  IF FOUND AND template_row.policy_ref IS NOT NULL AND template_row.ranking_policy IS NOT NULL THEN
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      template_row.policy_ref,
      'active',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO UPDATE
      SET state = 'active'
      WHERE app.season.state = 'planned';
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      template_row.policy_ref,
      'planned',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  ELSE
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      'policy:quarterly-supply-v6',
      'active'
    )
    ON CONFLICT (year, quarter) DO UPDATE
      SET state = 'active'
      WHERE app.season.state = 'planned';
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      'policy:quarterly-supply-v6',
      'planned'
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  END IF;

  -- 3. Finalize ended ranked seasons.
  FOR ended_season IN
    SELECT id FROM app.season
    WHERE end_at <= now_ts AND ranks_finalized_at IS NULL
    ORDER BY start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_rank_season(ended_season.id);
      seasons_finalized := seasons_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_rank_season(%) failed: % (%)', ended_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 4a. Cutoff gate (start_at - 168h): tally votes & publish winners IMMEDIATELY when voting closes.
  FOR due_tally IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at - interval '168 hours'
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_ballot_result_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.tally_quarterly_supply(due_tally.id);
      ballots_tallied := ballots_tallied + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'tally_quarterly_supply(%) failed: % (%)', due_tally.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 4b. Quarter-start activation gate (start_at): activate supply drops & set pools on Day 0.
  FOR due_drop IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_drop_activated_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.activate_quarterly_supply_drop(due_drop.id);
      -- Validate all deferred drop/stock/window triggers inside this subtransaction so any
      -- error is isolated to this season and cannot roll back the outer cron sweep.
      SET CONSTRAINTS ALL IMMEDIATE;
      SET CONSTRAINTS ALL DEFERRED;
      drops_activated := drops_activated + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'activate_quarterly_supply_drop(%) failed: % (%)', due_drop.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 5. Symmetrical ballot opening window: open 1 week AFTER the current quarter begins
  --    (UTC-anchored `[quarter_start + 7d, next_quarter_start - 168h)`), aligned with Crucible reveals.
  FOR upcoming_season IN
    SELECT s.id, s.year, s.quarter, s.start_at
    FROM app.season s
    WHERE now_ts >= (((s.start_at AT TIME ZONE 'UTC') - interval '3 months') + interval '7 days') AT TIME ZONE 'UTC'
      AND now_ts < s.start_at - interval '168 hours'
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt r
        WHERE r.principal_key = 'supply-season:' || s.id::text
          AND r.scope = 'supply_ballot_open_v1'
          AND r.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      -- Zero-leak: exclude ONLY Crucible sets whose season reveal is already published.
      published_crucible_codes := app.crucible_incoming_set_codes_for_season(
        upcoming_season.start_at,
        true
      );

      SELECT coalesce(jsonb_agg(c.entry ORDER BY c.set_id), '[]'::jsonb) INTO candidates
      FROM (
        SELECT
          cs.id AS set_id,
          jsonb_build_object(
            'setId', cs.id::text,
            'slotKind', CASE
              WHEN lower(coalesce(cs.set_type, '')) IN (
                'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
                'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
                'archenemy', 'spellbook', 'premium_deck', 'arsenal'
              ) THEN 'supplemental'
              WHEN cs.released_at IS NOT NULL AND cs.released_at <= cutoff_deep THEN 'deep_cut'
              ELSE 'premier'
            END,
            'products', jsonb_build_array(
              jsonb_build_object(
                'recipeId', prod.product_ref::text,
                'weight', '1',
                'normalQuantity', '1000',
                'modifierN', '1',
                'modifierD', '1',
                'modifierRef', 'sha256:' || encode(sha256(convert_to('ballot-mod:' || prod.product_ref::text, 'UTF8')), 'hex')
              )
            )
          ) AS entry
        FROM app.card_set cs
        JOIN LATERAL (
          SELECT coalesce(
            (
              SELECT pr.id
              FROM app.booster_product bp
              JOIN app.booster_recipe pr
                ON pr.product_id = bp.id
               AND pr.qualified_at IS NOT NULL
               AND pr.opening_qualified_at IS NOT NULL
              WHERE bp.set_id = cs.id
              ORDER BY pr.id
              LIMIT 1
            ),
            (
              SELECT sp.id
              FROM app.sealed_product sp
              WHERE upper(sp.set_code) = upper(cs.code)
                AND sp.active
              ORDER BY sp.pack_equivalent_units ASC, sp.id ASC
              LIMIT 1
            )
          ) AS product_ref
        ) prod ON prod.product_ref IS NOT NULL
        WHERE app.catalogue_source_visible(cs.catalogue_receipt_id)
          AND NOT app.is_excluded_non_product_set(cs.code, cs.name)
          AND lower(coalesce(cs.set_type, '')) NOT IN ('token', 'memorabilia', 'minigame', 'alchemy', 'promo', 'treasure_chest')
          AND NOT (upper(coalesce(cs.code, '')) = ANY(published_crucible_codes))
          -- UTC-anchored cooldowns: 6 quarters (eligible again at >= 6q -> strictly > -18m) for Deep-Cut,
          -- 3 quarters (eligible again at >= 3q -> strictly > -9m) for Premier & Supplemental.
          AND NOT EXISTS (
            SELECT 1
            FROM app.season prev
            JOIN app.supply_drop sd ON sd.season_id = prev.id
            WHERE sd.set_id = cs.id
              AND prev.start_at < upcoming_season.start_at
              AND prev.start_at > CASE
                WHEN lower(coalesce(cs.set_type, '')) NOT IN (
                  'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
                  'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
                  'archenemy', 'spellbook', 'premium_deck', 'arsenal'
                ) AND cs.released_at IS NOT NULL AND cs.released_at <= cutoff_deep
                  THEN ((upcoming_season.start_at AT TIME ZONE 'UTC') - interval '18 months') AT TIME ZONE 'UTC'
                ELSE ((upcoming_season.start_at AT TIME ZONE 'UTC') - interval '9 months') AT TIME ZONE 'UTC'
              END
          )
      ) c;

      candidate_count := jsonb_array_length(candidates);
      IF candidate_count >= 5 THEN
        manifest := jsonb_build_object(
          'version', 'supply-ballot-v1',
          'supplyCoefficient', '76',
          'sourceRef', 'sha256:' || encode(
            sha256(convert_to('spellwake-ballot:' || upcoming_season.year || 'Q' || upcoming_season.quarter || ':' || candidate_count, 'UTF8')),
            'hex'
          ),
          'tieSeed', encode(
            sha256(convert_to('spellwake-tie:' || upcoming_season.year || 'Q' || upcoming_season.quarter, 'UTF8')),
            'hex'
          ),
          'candidates', candidates
        );
        PERFORM app.open_supply_ballot(upcoming_season.id, manifest);
        ballots_opened := ballots_opened + 1;
      END IF;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'open_supply_ballot(%) failed: % (%)', upcoming_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'seasonsCreated', seasons_created,
    'seasonsFinalized', seasons_finalized,
    'ballotsOpened', ballots_opened,
    'ballotsTallied', ballots_tallied,
    'dropsActivated', drops_activated,
    'wavesUnlocked', waves_unlocked,
    'errors', sweep_errors
  );
END $$;

REVOKE ALL ON FUNCTION app.sweep_quarterly_seasons_and_supply()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Run the quarterly supply/season sweep every 5 minutes so cutoff results publish
-- immediately, quarter-day drops activate on time, and Day +7 ballots open right
-- alongside Crucible reveals (pure SQL <1ms no-op outside transition windows).
DO $reschedule_supply_sweep$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-supply-and-seasons-hourly',
      '*/5 * * * *',
      $cmd$SELECT app.sweep_quarterly_seasons_and_supply();$cmd$
    );
  END IF;
END $reschedule_supply_sweep$;

NOTIFY pgrst, 'reload schema';

COMMIT;
