-- Persistent server-side cache of rendered 2D WebP/PNG still thumbnails for
-- canonical 3D sealed products (Supply, Collection Packs, and Market).
--
-- Keyed by the deterministic SHA-256 hex digest of the sealed product still
-- signature (`v7|modelKind|productLine|setCode|...`). Once any authenticated
-- client renders a SKU still for the first time and uploads it here, every
-- subsequent player loads the thumbnail directly over HTTP with shared
-- cache headers instead of downloading GLBs and compiling Three.js shaders.

BEGIN;

CREATE TABLE app.sealed_product_still (
  still_key text PRIMARY KEY CHECK (still_key ~ '^[0-9a-f]{64}$'),
  mime_type text NOT NULL CHECK (mime_type IN ('image/webp', 'image/png')),
  image_bytes bytea NOT NULL CHECK (octet_length(image_bytes) BETWEEN 1 AND 262144),
  image_sha256 text NOT NULL CHECK (image_sha256 ~ '^[0-9a-f]{64}$'),
  created_by_account_id uuid NOT NULL REFERENCES app.account (id) ON DELETE RESTRICT,
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX sealed_product_still_account_recent_idx
  ON app.sealed_product_still (created_by_account_id, updated_at DESC);

ALTER TABLE app.sealed_product_still ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_product_still FORCE ROW LEVEL SECURITY;

REVOKE ALL ON app.sealed_product_still
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.read_sealed_product_still(
  p_still_key text
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_row app.sealed_product_still;
BEGIN
  IF p_still_key IS NULL OR p_still_key !~ '^[0-9a-f]{64}$' THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END IF;

  SELECT s.* INTO v_row
  FROM app.sealed_product_still s
  WHERE s.still_key = p_still_key;

  IF NOT FOUND THEN
    RETURN app.api_fail(jsonb_build_object('still', 'not_found'));
  END IF;

  RETURN app.api_success(jsonb_build_object(
    'mimeType', v_row.mime_type,
    'artSha256', v_row.image_sha256,
    'artBase64', encode(v_row.image_bytes, 'base64')
  ));
END $$;

CREATE FUNCTION app.upsert_sealed_product_still(
  p_actor uuid,
  p_still_key text,
  p_mime_type text,
  p_image_base64 text,
  p_image_sha256 text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_bytes bytea;
  v_existing app.sealed_product_still;
  v_recent_uploads integer;
  v_total_rows integer;
BEGIN
  IF p_actor IS NULL OR NOT EXISTS (
    SELECT 1
    FROM app.account a
    WHERE a.id = p_actor
      AND a.state = 'active'
  ) THEN
    RETURN app.api_fail(jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_still_key IS NULL OR p_still_key !~ '^[0-9a-f]{64}$' THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END IF;
  IF p_mime_type IS NULL OR p_mime_type NOT IN ('image/webp', 'image/png') THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid_mime'));
  END IF;
  IF p_image_sha256 IS NULL OR p_image_sha256 !~ '^[0-9a-f]{64}$' THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END IF;
  IF p_image_base64 IS NULL OR length(p_image_base64) = 0 THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END IF;

  -- Short-circuit if the key is already cached so idempotent retries never count
  -- against upload quotas or overwrite the winning row.
  SELECT s.* INTO v_existing
  FROM app.sealed_product_still s
  WHERE s.still_key = p_still_key;

  IF FOUND THEN
    RETURN app.api_success(jsonb_build_object(
      'stillKey', v_existing.still_key,
      'mimeType', v_existing.mime_type,
      'imageSha256', v_existing.image_sha256,
      'inserted', false
    ));
  END IF;

  BEGIN
    v_bytes := decode(p_image_base64, 'base64');
  EXCEPTION WHEN OTHERS THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END;

  IF v_bytes IS NULL OR octet_length(v_bytes) < 1 THEN
    RETURN app.api_fail(jsonb_build_object('still', 'invalid'));
  END IF;
  IF octet_length(v_bytes) > 262144 THEN
    RETURN app.api_fail(jsonb_build_object('still', 'too_large'));
  END IF;

  -- Bound storage growth per account (200/day) and globally (5,000 rows).
  SELECT count(*)::integer INTO v_recent_uploads
  FROM app.sealed_product_still s
  WHERE s.created_by_account_id = p_actor
    AND s.updated_at >= clock_timestamp() - interval '24 hours';

  IF v_recent_uploads >= 200 THEN
    RETURN app.api_fail(jsonb_build_object('still', 'rate_limited'));
  END IF;

  SELECT count(*)::integer INTO v_total_rows
  FROM app.sealed_product_still;

  IF v_total_rows >= 5000 THEN
    RETURN app.api_fail(jsonb_build_object('still', 'capacity_reached'));
  END IF;

  -- First writer wins so no client can overwrite an existing cached still key.
  INSERT INTO app.sealed_product_still (
    still_key, mime_type, image_bytes, image_sha256, created_by_account_id, updated_at
  ) VALUES (
    p_still_key, p_mime_type, v_bytes, p_image_sha256, p_actor, clock_timestamp()
  )
  ON CONFLICT (still_key) DO NOTHING;

  SELECT s.* INTO v_existing
  FROM app.sealed_product_still s
  WHERE s.still_key = p_still_key;

  RETURN app.api_success(jsonb_build_object(
    'stillKey', v_existing.still_key,
    'mimeType', v_existing.mime_type,
    'imageSha256', v_existing.image_sha256,
    'inserted', v_existing.image_sha256 = p_image_sha256
  ));
END $$;

REVOKE ALL ON FUNCTION
  app.read_sealed_product_still(text),
  app.upsert_sealed_product_still(uuid, text, text, text, text)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.read_sealed_product_still(text),
  app.upsert_sealed_product_still(uuid, text, text, text, text)
TO service_role;

COMMIT;
