-- Phase 3: Resolve or materialize a card asset_definition UUID from an exact
-- Scryfall external_printing_ref + finish so marketplace buy orders can target
-- any printing/finish in the Spellwake catalogue even before a copy is owned/listed.
CREATE OR REPLACE FUNCTION app.resolve_or_ensure_card_asset(
  p_external_printing_ref text,
  p_finish text
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  found_printing_id uuid;
  resolved_asset_id uuid;
BEGIN
  IF p_external_printing_ref IS NULL
    OR length(p_external_printing_ref) NOT BETWEEN 1 AND 128
    OR p_finish IS NULL
    OR p_finish NOT IN ('nonfoil', 'foil', 'etched') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('order', 'invalid'));
  END IF;

  SELECT p.id INTO found_printing_id
  FROM app.printing p
  WHERE p.external_printing_ref = p_external_printing_ref
    AND p.finish = p_finish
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

REVOKE ALL ON FUNCTION app.resolve_or_ensure_card_asset(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_or_ensure_card_asset(text, text) TO service_role;
