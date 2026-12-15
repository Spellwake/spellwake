-- Batch 1 infrastructure fixes:
-- 1. Isolate live Scryfall price-probe manifests under `scope = 'live_price_slot'`
--    so they never collide with daily bulk `scope = 'price_slot'` settlement slots
--    and never weaken `price_slot_commit_window`.
-- 2. Normalize `scryfall:` prefix in resolve_or_ensure_card_asset (buy orders),
--    record_prediction_observation, read_prediction_extraction_page, and scryfall_image_url.
-- 3. Paginate sweep_prediction_maintenance with per-market exception isolation.
BEGIN;

-- Restore strict 12:00-13:00 UTC commit window on bulk `price_slot` manifests.
CREATE OR REPLACE FUNCTION app.check_price_slot_commit_window() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  manifest jsonb;
  started timestamptz;
BEGIN
  IF NEW.principal_key = 'collector:scryfall-v1' AND NEW.scope = 'price_slot' THEN
    manifest := NEW.result_ref::jsonb;
    IF manifest->>'state' = 'valid' THEN
      started := app.price_slot_start((manifest->>'slot')::date);
      IF clock_timestamp() < started OR clock_timestamp() >= started + interval '1 hour' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'artifact acceptance window passed before commit';
      END IF;
    END IF;
  END IF;
  RETURN NULL;
END $$;

-- Read either a daily bulk `price_slot` manifest or an isolated `live_price_slot`
-- publication manifest. Only publication-preflight helpers call this; settlement
-- (`record_prediction_observation`, `prediction_outcome`, `commit_price_slot`)
-- continues to read exclusively `scope = 'price_slot'` via `app.read_price_manifest`.
CREATE OR REPLACE FUNCTION app.read_publication_price_manifest(p_manifest uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  receipt app.command_receipt;
  manifest jsonb;
BEGIN
  SELECT * INTO STRICT receipt FROM app.command_receipt WHERE id = p_manifest;
  IF receipt.scope = 'price_slot' THEN
    RETURN app.read_price_manifest(p_manifest);
  END IF;

  manifest := receipt.result_ref::jsonb;
  IF receipt.principal_key <> 'collector:scryfall-v1'
    OR receipt.scope <> 'live_price_slot'
    OR receipt.state <> 'accepted'
    OR receipt.account_id IS NOT NULL
    OR receipt.controller_grant_id IS NOT NULL
    OR receipt.operation_id IS NOT NULL
    OR manifest->>'slot' <> receipt.target_ref
    OR manifest->>'version' <> 'scryfall-live-slot-v1'
    OR manifest->>'state' <> 'valid'
    OR receipt.payload_hash <> encode(sha256(convert_to(manifest::text, 'UTF8')), 'hex')
  THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'invalid publication price manifest';
  END IF;

  RETURN manifest;
END $$;

REVOKE ALL ON FUNCTION app.read_publication_price_manifest(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.check_prediction_publication_cutoff() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  evidence jsonb;
  manifest jsonb;
BEGIN
  IF NEW.publication_probe_id IS NOT NULL AND clock_timestamp() >= NEW.trading_closes_at THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'publication trading cutoff passed before commit';
  END IF;
  IF NEW.publication_probe_id IS NOT NULL THEN
    SELECT result_ref::jsonb INTO STRICT evidence
    FROM app.command_receipt
    WHERE id = NEW.publication_probe_id;
    manifest := app.read_publication_price_manifest((evidence->>'manifestId')::uuid);
    IF (manifest->>'acquiredAt')::timestamptz < clock_timestamp() - interval '24 hours' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'publication evidence became stale before commit';
    END IF;
  END IF;
  RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION app.record_price_probe(p_manifest uuid, p_card jsonb) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  manifest jsonb;
  projection jsonb;
  digest text;
  result uuid;
  reference uuid;
BEGIN
  manifest := app.read_publication_price_manifest(p_manifest);
  IF manifest->>'state' <> 'valid'
    OR (manifest->>'acquiredAt')::timestamptz < clock_timestamp() - interval '24 hours'
    OR jsonb_typeof(p_card) <> 'object'
    OR p_card->>'object' <> 'card'
    OR octet_length(p_card::text) > 262144
    OR jsonb_typeof(p_card->'finishes') IS DISTINCT FROM 'array'
    OR jsonb_typeof(p_card->'prices') IS DISTINCT FROM 'object'
  THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'usable current price evidence required';
  END IF;

  reference := (p_card->>'id')::uuid;
  IF reference IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'printing identity required';
  END IF;

  projection := jsonb_build_object(
    'manifestId', p_manifest,
    'printingRef', reference,
    'finishes', p_card->'finishes',
    'prices', jsonb_build_object(
      'usd', p_card->'prices'->'usd',
      'usd_foil', p_card->'prices'->'usd_foil',
      'usd_etched', p_card->'prices'->'usd_etched'
    )
  );
  digest := encode(sha256(convert_to(projection::text, 'UTF8')), 'hex');

  INSERT INTO app.command_receipt (
    principal_key,
    request_ref,
    scope,
    target_ref,
    payload_hash,
    state,
    result_ref
  )
  VALUES (
    'collector:scryfall-v1',
    p_manifest::text || ':' || reference::text,
    'price_probe',
    reference::text,
    digest,
    'accepted',
    projection::text
  )
  ON CONFLICT DO NOTHING
  RETURNING id INTO result;

  IF FOUND THEN
    RETURN result;
  END IF;

  SELECT id INTO STRICT result
  FROM app.command_receipt
  WHERE principal_key = 'collector:scryfall-v1'
    AND scope = 'price_probe'
    AND request_ref = p_manifest::text || ':' || reference::text
    AND payload_hash = digest;

  RETURN result;
END $$;

CREATE OR REPLACE FUNCTION app.prediction_publication_price(p_printing uuid, p_probe uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  printing app.printing;
  probe app.command_receipt;
  evidence jsonb;
  manifest jsonb;
  field text;
  norm_printing_ref text;
BEGIN
  SELECT * INTO printing
  FROM app.printing
  WHERE id = p_printing AND app.catalogue_source_visible(catalogue_receipt_id);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('printing', 'printing unavailable'));
  END IF;

  field := CASE printing.finish
    WHEN 'nonfoil' THEN 'usd'
    WHEN 'foil' THEN 'usd_foil'
    WHEN 'etched' THEN 'usd_etched'
  END;

  SELECT * INTO probe
  FROM app.command_receipt
  WHERE id = p_probe
    AND principal_key = 'collector:scryfall-v1'
    AND scope = 'price_probe'
    AND state = 'accepted';
  IF NOT FOUND OR field IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('price', 'qualified printing price unavailable'));
  END IF;

  evidence := probe.result_ref::jsonb;
  manifest := app.read_publication_price_manifest((evidence->>'manifestId')::uuid);
  norm_printing_ref := regexp_replace(printing.external_printing_ref, '^scryfall:', '');

  IF regexp_replace(probe.target_ref, '^scryfall:', '') <> norm_printing_ref
    OR regexp_replace(evidence->>'printingRef', '^scryfall:', '') <> norm_printing_ref
    OR probe.payload_hash <> encode(sha256(convert_to(evidence::text, 'UTF8')), 'hex')
    OR manifest->>'state' <> 'valid'
    OR (manifest->>'acquiredAt')::timestamptz > clock_timestamp()
    OR (manifest->>'acquiredAt')::timestamptz < clock_timestamp() - interval '24 hours'
    OR NOT (evidence->'finishes' ? printing.finish)
    OR jsonb_typeof(evidence->'prices'->field) <> 'string'
    OR NOT app.price_decimal_valid(evidence->'prices'->>field)
  THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('price', 'usable current exact-printing price required'));
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printingId', printing.id,
      'probeId', p_probe,
      'priceMetric', 'scryfall:' || field,
      'currentUsd', evidence->'prices'->>field,
      'acquiredAt', (manifest->>'acquiredAt')::timestamptz,
      'usableUntil', (manifest->>'acquiredAt')::timestamptz + interval '24 hours'
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_my_prediction_publication_source(p_printing uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  printing app.printing;
  norm_ref text;
  candidate uuid;
  result jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO printing
  FROM app.printing
  WHERE id = p_printing AND app.catalogue_source_visible(catalogue_receipt_id);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('printing', 'unavailable'));
  END IF;

  norm_ref := regexp_replace(printing.external_printing_ref, '^scryfall:', '');

  FOR candidate IN
    SELECT p.id
    FROM app.command_receipt p
    JOIN app.command_receipt m
      ON m.id = (
        CASE
          WHEN p.principal_key = 'collector:scryfall-v1'
            AND p.scope = 'price_probe'
            AND p.state = 'accepted'
          THEN p.result_ref::jsonb->>'manifestId'
        END
      )::uuid
    WHERE p.principal_key = 'collector:scryfall-v1'
      AND p.scope = 'price_probe'
      AND p.state = 'accepted'
      AND p.target_ref IN (printing.external_printing_ref, norm_ref)
      AND m.principal_key = 'collector:scryfall-v1'
      AND m.scope IN ('price_slot', 'live_price_slot')
      AND m.state = 'accepted'
      AND m.result_ref::jsonb->>'state' = 'valid'
      AND (m.result_ref::jsonb->>'acquiredAt')::timestamptz
        BETWEEN clock_timestamp() - interval '24 hours' AND clock_timestamp()
    ORDER BY (m.result_ref::jsonb->>'acquiredAt')::timestamptz DESC, p.id
  LOOP
    result := app.prediction_publication_price(p_printing, candidate);
    IF result->>'status' = 'success' THEN
      RETURN jsonb_build_object(
        'status', 'success',
        'data', jsonb_build_object('accountId', actor, 'source', result->'data')
      );
    END IF;
  END LOOP;

  RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('price', 'unavailable'));
END $$;

CREATE OR REPLACE FUNCTION app.record_live_scryfall_price_probe(p_slot date, p_card jsonb) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  slot_ref text := p_slot::text;
  hour_key text := slot_ref || ':' || to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYYMMDDHH24');
  manifest_id uuid;
  manifest_payload jsonb;
  manifest_digest text;
BEGIN
  IF p_slot IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'price slot required';
  END IF;

  -- Reuse any fresh live_price_slot manifest for this UTC hour; never touch bulk `price_slot`.
  SELECT r.id INTO manifest_id
  FROM app.command_receipt r
  WHERE r.principal_key = 'collector:scryfall-v1'
    AND r.scope = 'live_price_slot'
    AND r.state = 'accepted'
    AND r.request_ref = hour_key
    AND r.target_ref = slot_ref
    AND r.result_ref::jsonb->>'state' = 'valid'
    AND (r.result_ref::jsonb->>'acquiredAt')::timestamptz >= clock_timestamp() - interval '24 hours'
  LIMIT 1;

  IF manifest_id IS NULL THEN
    manifest_payload := jsonb_build_object(
      'version', 'scryfall-live-slot-v1',
      'slot', slot_ref,
      'state', 'valid',
      'acquiredAt', clock_timestamp()
    );
    manifest_digest := encode(sha256(convert_to(manifest_payload::text, 'UTF8')), 'hex');

    INSERT INTO app.command_receipt (
      principal_key,
      request_ref,
      scope,
      target_ref,
      payload_hash,
      state,
      result_ref
    )
    VALUES (
      'collector:scryfall-v1',
      hour_key,
      'live_price_slot',
      slot_ref,
      manifest_digest,
      'accepted',
      manifest_payload::text
    )
    ON CONFLICT DO NOTHING
    RETURNING id INTO manifest_id;

    IF manifest_id IS NULL THEN
      SELECT r.id INTO STRICT manifest_id
      FROM app.command_receipt r
      WHERE r.principal_key = 'collector:scryfall-v1'
        AND r.scope = 'live_price_slot'
        AND r.request_ref = hour_key
        AND r.target_ref = slot_ref;
    END IF;
  END IF;

  RETURN app.record_price_probe(manifest_id, p_card);
END $$;

CREATE OR REPLACE FUNCTION app.resolve_or_ensure_card_asset(
  p_external_printing_ref text,
  p_finish text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  norm_ref text;
  norm_finish text;
  found_printing_id uuid;
  resolved_asset_id uuid;
BEGIN
  IF p_external_printing_ref IS NULL
    OR length(btrim(p_external_printing_ref)) NOT BETWEEN 1 AND 128
    OR p_finish IS NULL
    OR lower(btrim(p_finish)) NOT IN ('nonfoil', 'foil', 'etched')
  THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('order', 'invalid'));
  END IF;

  norm_ref := regexp_replace(btrim(p_external_printing_ref), '^scryfall:', '');
  norm_finish := lower(btrim(p_finish));

  SELECT p.id INTO found_printing_id
  FROM app.printing p
  WHERE p.external_printing_ref IN (p_external_printing_ref, norm_ref, 'scryfall:' || norm_ref)
    AND lower(p.finish) = norm_finish
  ORDER BY p.id
  LIMIT 1;

  IF found_printing_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('asset', 'unavailable'));
  END IF;

  INSERT INTO app.asset_definition (kind, printing_id)
  VALUES ('card', found_printing_id)
  ON CONFLICT (printing_id) DO NOTHING;

  SELECT d.id INTO STRICT resolved_asset_id
  FROM app.asset_definition d
  WHERE d.kind = 'card' AND d.printing_id = found_printing_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('assetId', resolved_asset_id)
  );
END $$;

CREATE OR REPLACE FUNCTION app.record_prediction_observation(p_market uuid, p_manifest uuid, p_card jsonb) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  market app.prediction_market;
  printing app.printing;
  manifest jsonb;
  date_slot date;
  field text;
  required_finish text;
  disposition text;
  value text;
  evidence text;
  existing app.price_observation;
  result uuid;
BEGIN
  SELECT * INTO STRICT market FROM app.prediction_market WHERE id = p_market;
  manifest := app.read_price_manifest(p_manifest);
  date_slot := (manifest->>'slot')::date;
  IF NOT EXISTS(SELECT 1 FROM app.prediction_slots(market) s WHERE s.slot = date_slot)
    OR clock_timestamp() < app.price_slot_start(date_slot) + interval '1 hour'
  THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'observation slot is not final or in market terms';
  END IF;

  SELECT * INTO STRICT printing FROM app.printing WHERE id = market.printing_id;
  field := split_part(market.price_metric_ref, ':', 2);
  required_finish := CASE field
    WHEN 'usd' THEN 'nonfoil'
    WHEN 'usd_foil' THEN 'foil'
    WHEN 'usd_etched' THEN 'etched'
  END;
  IF market.price_metric_ref NOT IN ('scryfall:usd', 'scryfall:usd_foil', 'scryfall:usd_etched')
    OR required_finish IS NULL
  THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market has no qualified price metric';
  END IF;

  disposition := 'missing';
  value := NULL;
  IF manifest->>'state' = 'valid' AND p_card IS NOT NULL THEN
    disposition := 'invalid';
    IF jsonb_typeof(p_card) = 'object'
      AND octet_length(p_card::text) <= 262144
      AND p_card->>'object' = 'card'
      AND regexp_replace(coalesce(p_card->>'id', ''), '^scryfall:', '') = regexp_replace(printing.external_printing_ref, '^scryfall:', '')
      AND lower(printing.finish) = required_finish
      AND jsonb_typeof(p_card->'finishes') = 'array'
      AND p_card->'finishes' ? required_finish
      AND jsonb_typeof(p_card->'prices'->field) = 'string'
      AND app.price_decimal_valid(p_card->'prices'->>field)
    THEN
      disposition := 'valid';
      value := p_card->'prices'->>field;
    END IF;
  END IF;

  evidence := encode(
    sha256(
      convert_to(
        jsonb_build_object(
          'manifestId', p_manifest,
          'printingId', market.printing_id,
          'field', field,
          'state', disposition,
          'price', value
        )::text,
        'UTF8'
      )
    ),
    'hex'
  );

  SELECT * INTO existing
  FROM app.price_observation
  WHERE market_id = p_market AND scheduled_slot_ref = date_slot::text;
  IF FOUND THEN
    IF existing.manifest_id IS DISTINCT FROM p_manifest OR existing.evidence_ref <> evidence THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'observation cannot be replaced';
    END IF;
    RETURN existing.id;
  END IF;

  INSERT INTO app.price_observation (
    market_id,
    printing_id,
    source_ref,
    observed_at,
    scheduled_slot_ref,
    source_artifact_updated_at,
    price_field,
    price_usd_decimal,
    evidence_ref,
    state,
    manifest_id
  )
  VALUES (
    p_market,
    market.printing_id,
    'scryfall:all_cards',
    CASE
      WHEN manifest->>'state' = 'valid' THEN (manifest->>'acquiredAt')::timestamptz
      ELSE app.price_slot_start(date_slot) + interval '1 hour'
    END,
    date_slot::text,
    (manifest->>'sourceUpdatedAt')::timestamptz,
    field,
    value,
    evidence,
    disposition,
    p_manifest
  )
  ON CONFLICT (market_id, scheduled_slot_ref) DO NOTHING
  RETURNING id INTO result;

  IF NOT FOUND THEN
    SELECT * INTO STRICT existing
    FROM app.price_observation
    WHERE market_id = p_market AND scheduled_slot_ref = date_slot::text;
    IF existing.manifest_id IS DISTINCT FROM p_manifest OR existing.evidence_ref <> evidence THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'observation cannot be replaced';
    END IF;
    RETURN existing.id;
  END IF;

  RETURN result;
END $$;

CREATE OR REPLACE FUNCTION app.read_prediction_extraction_page(p_slot date, p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  result jsonb;
  started timestamptz;
BEGIN
  IF p_slot IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid extraction page bounds';
  END IF;
  started := app.price_slot_start(p_slot);
  IF clock_timestamp() < started + interval '1 hour' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'source slot acceptance has not closed';
  END IF;

  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result
  FROM (
    SELECT
      m.id,
      jsonb_build_object(
        'marketId', m.id,
        'printingRef', regexp_replace(p.external_printing_ref, '^scryfall:', '')
      ) AS entry
    FROM app.prediction_market m
    JOIN app.printing p ON p.id = m.printing_id
    WHERE m.state IN ('open', 'closed')
      AND m.rules_revision = 'scryfall-sampled-gte-v1'
      AND m.sampling_policy_ref = 'scryfall-daily-12-13-utc-v1'
      AND (m.condition = 'reached_by' OR m.terminal_slot_ref = p_slot::text)
      AND (p_after IS NULL OR m.id > p_after)
      AND started >= m.observation_starts_at
      AND started + interval '1 hour' <= m.deadline
      AND NOT EXISTS (
        SELECT 1
        FROM app.price_observation o
        WHERE o.market_id = m.id AND o.scheduled_slot_ref = p_slot::text
      )
    ORDER BY m.id
    LIMIT p_limit
  ) page;

  RETURN jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'marketId' ELSE NULL END
  );
END $$;

CREATE OR REPLACE FUNCTION app.scryfall_image_url(p_external text, p_version text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT CASE
    WHEN p_external IS NULL
      OR p_version IS NULL
      OR p_version NOT IN ('art_crop', 'normal')
      OR regexp_replace(p_external, '^scryfall:', '') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
    THEN NULL
    ELSE 'https://cards.scryfall.io/' || p_version || '/front/'
      || substr(regexp_replace(p_external, '^scryfall:', ''), 1, 1) || '/'
      || substr(regexp_replace(p_external, '^scryfall:', ''), 2, 1) || '/'
      || regexp_replace(p_external, '^scryfall:', '') || '.jpg'
  END
$$;

CREATE OR REPLACE FUNCTION app.sweep_prediction_maintenance(p_limit integer DEFAULT 50) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  page jsonb;
  market_id uuid;
  cursor_id uuid := NULL;
  pages integer := 0;
  processed integer := 0;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN 0;
  END IF;

  LOOP
    page := app.read_prediction_maintenance_page(cursor_id, p_limit);
    IF page IS NULL OR jsonb_typeof(page->'items') <> 'array' THEN
      EXIT;
    END IF;
    FOR market_id IN
      SELECT value::text::uuid
      FROM jsonb_array_elements_text(page->'items') AS t(value)
    LOOP
      BEGIN
        PERFORM app.maintain_prediction_market(market_id);
        processed := processed + 1;
      EXCEPTION WHEN OTHERS THEN
        RAISE WARNING 'prediction maintenance skipped market %: %', market_id, SQLERRM;
      END;
    END LOOP;
    pages := pages + 1;
    IF page->>'nextCursor' IS NULL OR pages >= 20 THEN
      EXIT;
    END IF;
    cursor_id := (page->>'nextCursor')::uuid;
  END LOOP;

  RETURN processed;
END $$;

COMMIT;
