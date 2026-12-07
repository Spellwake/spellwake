-- Persistent server-side baked face images for Custom Card Studio revisions.
--
-- When a player saves a custom card revision, the client renders the finished
-- card face (WebP/PNG) once and uploads it here keyed by `(revision_id, face_index)`.
-- Gallery tiles, inspectors, and future match surfaces fetch the pre-baked image
-- directly with immutable cache headers instead of re-compositing frames on every scroll.

BEGIN;

CREATE TABLE app.custom_card_revision_baked_face (
  revision_id uuid NOT NULL REFERENCES app.custom_card_revision(id) ON DELETE CASCADE,
  face_index smallint NOT NULL CHECK (face_index BETWEEN 0 AND 1),
  mime_type text NOT NULL CHECK (mime_type IN ('image/webp', 'image/png')),
  image_bytes bytea NOT NULL CHECK (octet_length(image_bytes) BETWEEN 1 AND 524288),
  image_sha256 text NOT NULL CHECK (image_sha256 ~ '^[0-9a-f]{64}$'),
  visual_signature text NOT NULL CHECK (visual_signature ~ '^[0-9a-zA-Z_-]{1,64}$'),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (revision_id, face_index)
);

ALTER TABLE app.custom_card_revision_baked_face ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.custom_card_revision_baked_face FORCE ROW LEVEL SECURITY;

REVOKE ALL ON app.custom_card_revision_baked_face
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Extend revision serializer with lightweight baked-face metadata (never bytes)
-- so clients know immediately whether a pre-baked image exists for a visualSignature.
CREATE OR REPLACE FUNCTION app.custom_card_revision_json(p_rev app.custom_card_revision) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT jsonb_build_object(
    'revisionId', p_rev.id,
    'customCardId', p_rev.custom_card_id,
    'revisionNumber', p_rev.revision_number::text,
    'rulesSha256', p_rev.rules_sha256,
    'name', p_rev.name,
    'layout', p_rev.layout,
    'rarity', p_rev.rarity,
    'faces', p_rev.faces_rules_json,
    'visualFrameAccents', p_rev.visual_frame_accents_json,
    'flavorTexts', p_rev.flavor_texts_json,
    'collectorNote', p_rev.collector_note,
    'stage1Parsed', p_rev.stage1_parsed,
    'stage2Playable', p_rev.stage2_playable,
    'compilerRevision', p_rev.compiler_revision,
    'art', COALESCE((
      SELECT jsonb_agg(jsonb_build_object(
        'faceIndex', a.face_index,
        'mimeType', a.mime_type,
        'artSha256', a.art_sha256,
        'hasArt', a.art_bytes IS NOT NULL,
        'cropX', a.crop_x,
        'cropY', a.crop_y,
        'zoom', a.zoom,
        'artist', a.artist
      ) ORDER BY a.face_index)
      FROM app.custom_card_revision_art a
      WHERE a.revision_id = p_rev.id
    ), '[]'::jsonb),
    'bakedFaces', COALESCE((
      SELECT jsonb_agg(jsonb_build_object(
        'faceIndex', b.face_index,
        'mimeType', b.mime_type,
        'imageSha256', b.image_sha256,
        'visualSignature', b.visual_signature
      ) ORDER BY b.face_index)
      FROM app.custom_card_revision_baked_face b
      WHERE b.revision_id = p_rev.id
    ), '[]'::jsonb),
    'createdAt', to_char(p_rev.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
  )
$$;

CREATE FUNCTION app.upsert_custom_card_baked_face_for_owner(
  p_actor uuid,
  p_revision_id uuid,
  p_face_index smallint,
  p_mime_type text,
  p_image_base64 text,
  p_image_sha256 text,
  p_visual_signature text
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_bytes bytea;
BEGIN
  IF p_face_index NOT IN (0, 1) THEN
    RETURN app.api_fail(jsonb_build_object('face', 'invalid'));
  END IF;
  IF p_mime_type NOT IN ('image/webp', 'image/png') THEN
    RETURN app.api_fail(jsonb_build_object('art', 'invalid_mime'));
  END IF;
  IF p_image_sha256 IS NULL OR p_image_sha256 !~ '^[0-9a-f]{64}$' THEN
    RETURN app.api_fail(jsonb_build_object('art', 'invalid'));
  END IF;
  IF p_visual_signature IS NULL OR p_visual_signature !~ '^[0-9a-zA-Z_-]{1,64}$' THEN
    RETURN app.api_fail(jsonb_build_object('visualSignature', 'invalid'));
  END IF;

  IF NOT EXISTS (
    SELECT 1
    FROM app.custom_card_revision r
    JOIN app.custom_card c ON c.id = r.custom_card_id
    WHERE r.id = p_revision_id
      AND c.account_id = p_actor
  ) THEN
    RETURN app.api_fail(jsonb_build_object('card', 'not_found'));
  END IF;

  BEGIN
    v_bytes := decode(p_image_base64, 'base64');
  EXCEPTION WHEN OTHERS THEN
    RETURN app.api_fail(jsonb_build_object('art', 'invalid'));
  END;

  IF v_bytes IS NULL OR octet_length(v_bytes) < 1 OR octet_length(v_bytes) > 524288 THEN
    RETURN app.api_fail(jsonb_build_object('art', 'too_large'));
  END IF;

  INSERT INTO app.custom_card_revision_baked_face (
    revision_id, face_index, mime_type, image_bytes, image_sha256, visual_signature, updated_at
  ) VALUES (
    p_revision_id, p_face_index, p_mime_type, v_bytes, p_image_sha256, p_visual_signature, clock_timestamp()
  )
  ON CONFLICT (revision_id, face_index) DO UPDATE
    SET mime_type = EXCLUDED.mime_type,
        image_bytes = EXCLUDED.image_bytes,
        image_sha256 = EXCLUDED.image_sha256,
        visual_signature = EXCLUDED.visual_signature,
        updated_at = clock_timestamp();

  RETURN app.api_success(jsonb_build_object(
    'revisionId', p_revision_id,
    'faceIndex', p_face_index,
    'mimeType', p_mime_type,
    'imageSha256', p_image_sha256,
    'visualSignature', p_visual_signature
  ));
END $$;

CREATE FUNCTION app.read_custom_card_baked_face_for_owner(
  p_actor uuid,
  p_revision_id uuid,
  p_face_index smallint
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_row app.custom_card_revision_baked_face;
BEGIN
  IF p_face_index NOT IN (0, 1) THEN
    RETURN app.api_fail(jsonb_build_object('face', 'invalid'));
  END IF;

  SELECT b.* INTO v_row
  FROM app.custom_card_revision_baked_face b
  JOIN app.custom_card_revision r ON r.id = b.revision_id
  JOIN app.custom_card c ON c.id = r.custom_card_id
  WHERE b.revision_id = p_revision_id
    AND b.face_index = p_face_index
    AND c.account_id = p_actor;

  IF NOT FOUND THEN
    RETURN app.api_fail(jsonb_build_object('art', 'not_found'));
  END IF;

  RETURN app.api_success(jsonb_build_object(
    'mimeType', v_row.mime_type,
    'artSha256', v_row.image_sha256,
    'artBase64', encode(v_row.image_bytes, 'base64')
  ));
END $$;

REVOKE ALL ON FUNCTION
  app.upsert_custom_card_baked_face_for_owner(uuid, uuid, smallint, text, text, text, text),
  app.read_custom_card_baked_face_for_owner(uuid, uuid, smallint)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.upsert_custom_card_baked_face_for_owner(uuid, uuid, smallint, text, text, text, text),
  app.read_custom_card_baked_face_for_owner(uuid, uuid, smallint)
TO service_role;

COMMIT;
