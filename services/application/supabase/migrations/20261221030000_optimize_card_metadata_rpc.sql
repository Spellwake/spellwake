-- Optimize app.read_card_metadata(uuid[], uuid[]) and add covering indexes for hot reads:
-- 1. Select DISTINCT ON (p.definition_id) p.id BEFORE calling app.card_printing_rich_json(p.id),
--    and inline the unlimited basic land check against p and s instead of re-joining printing/card_set
--    inside app.is_unlimited_basic_land_printing(p.id) for every printing of basic lands/staples.
-- 2. Add covering indexes for latest legality_revision lookup and unread DM notification counts.

CREATE INDEX IF NOT EXISTS legality_revision_latest_idx
  ON app.legality_revision (effective_at DESC, imported_at DESC);

CREATE INDEX IF NOT EXISTS notification_unread_dm_recipient_idx
  ON app.notification (recipient_id, source_ref)
  WHERE source_kind = 'dm_message' AND read_at IS NULL;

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
    SELECT COALESCE(jsonb_agg(card.entry ORDER BY p.id) FILTER (WHERE card.entry IS NOT NULL), '[]'::jsonb)
    INTO printings_out
    FROM app.printing p
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE p.id = ANY(p_ids);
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
    SELECT COALESCE(
      jsonb_agg(card.entry ORDER BY picked.definition_id) FILTER (WHERE card.entry IS NOT NULL),
      '[]'::jsonb
    )
    INTO definitions_out
    FROM picked
    CROSS JOIN LATERAL app.card_printing_rich_json(picked.printing_id) AS card(entry);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.read_card_metadata(uuid[], uuid[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_card_metadata(uuid[], uuid[]) TO authenticated;
