-- Normalize `scryfall:` prefix on printing external refs for prediction price
-- preflight and allow service_role to record live Scryfall card price probes
-- when no Temporal daily collector worker is configured.
BEGIN;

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
  manifest := app.read_price_manifest((evidence->>'manifestId')::uuid);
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
      AND m.scope = 'price_slot'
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

CREATE OR REPLACE FUNCTION app.read_my_prediction_probe_basis(p_printing uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  printing app.printing;
  external_id uuid;
  current_slot date := ((clock_timestamp() AT TIME ZONE 'UTC' - interval '12 hours')::date);
  candidate record;
  manifest jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF NOT EXISTS(SELECT 1 FROM app.account WHERE id = actor AND state = 'active') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO printing
  FROM app.printing
  WHERE id = p_printing AND app.catalogue_source_visible(catalogue_receipt_id);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('printing', 'unavailable'));
  END IF;
  IF printing.finish NOT IN ('nonfoil', 'foil', 'etched') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('price', 'unavailable'));
  END IF;

  BEGIN
    external_id := regexp_replace(printing.external_printing_ref, '^scryfall:', '')::uuid;
  EXCEPTION WHEN invalid_text_representation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('printing', 'unavailable'));
  END;
  IF external_id IS NULL OR external_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('printing', 'unavailable'));
  END IF;

  FOR candidate IN
    SELECT r.id, r.target_ref
    FROM app.command_receipt r
    WHERE r.principal_key = 'collector:scryfall-v1'
      AND r.scope = 'price_slot'
      AND r.state = 'accepted'
      AND r.target_ref IN (current_slot::text, (current_slot - 1)::text)
    ORDER BY r.target_ref DESC
  LOOP
    manifest := app.read_price_manifest(candidate.id);
    IF manifest->>'state' = 'valid'
      AND (manifest->>'acquiredAt')::timestamptz
        BETWEEN clock_timestamp() - interval '24 hours' AND clock_timestamp()
    THEN
      RETURN jsonb_build_object(
        'status', 'success',
        'data', jsonb_build_object(
          'accountId', actor,
          'basis', jsonb_build_object(
            'printingId', printing.id,
            'externalPrintingId', external_id,
            'slot', candidate.target_ref
          )
        )
      );
    END IF;
  END LOOP;

  -- Allow live Scryfall probe preparation for today's UTC slot when no daily
  -- collector manifest has been acquired yet.
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'basis', jsonb_build_object(
        'printingId', printing.id,
        'externalPrintingId', external_id,
        'slot', current_slot::text
      )
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.record_live_scryfall_price_probe(p_slot date, p_card jsonb) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET DateStyle = 'ISO, YMD' SET TimeZone = 'UTC' AS $$
DECLARE
  slot_ref text := p_slot::text;
  manifest_id uuid;
  manifest_payload jsonb;
  manifest_digest text;
BEGIN
  IF p_slot IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'price slot required';
  END IF;

  SELECT r.id INTO manifest_id
  FROM app.command_receipt r
  WHERE r.principal_key = 'collector:scryfall-v1'
    AND r.scope = 'price_slot'
    AND r.state = 'accepted'
    AND r.request_ref = slot_ref
    AND r.target_ref = slot_ref
  LIMIT 1;

  IF manifest_id IS NULL THEN
    manifest_payload := jsonb_build_object(
      'version', 'scryfall-slot-v1',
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
      slot_ref,
      'price_slot',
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
        AND r.scope = 'price_slot'
        AND r.request_ref = slot_ref
        AND r.target_ref = slot_ref;
    END IF;
  END IF;

  RETURN app.record_price_probe(manifest_id, p_card);
END $$;

REVOKE ALL ON FUNCTION app.record_live_scryfall_price_probe(date, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.record_live_scryfall_price_probe(date, jsonb) TO service_role;

COMMIT;
