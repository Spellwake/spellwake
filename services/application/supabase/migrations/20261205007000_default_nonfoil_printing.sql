-- Prefer the most recent non-foil, non-promo printing when resolving a default
-- printing by definition_id (used for imported decks, cubes, and any entry
-- without an explicit printingId). Falls back cleanly to foil only when a card
-- has no non-foil printing.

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

  SELECT COALESCE(jsonb_agg(entry ORDER BY p.id) FILTER (WHERE entry IS NOT NULL), '[]'::jsonb)
  INTO printings_out
  FROM app.printing p
  CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
  WHERE p.id = ANY(p_ids);

  SELECT COALESCE(jsonb_agg(
    first_printing.entry ORDER BY first_printing.definition_id
  ), '[]'::jsonb)
  INTO definitions_out
  FROM (
    SELECT DISTINCT ON (p.definition_id) p.definition_id, entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE p.definition_id = ANY(d_ids) AND entry IS NOT NULL
    ORDER BY
      p.definition_id,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) = 'nonfoil' THEN 0 ELSE 1 END,
      CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
      s.released_at DESC NULLS LAST,
      p.id
  ) first_printing;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    )
  );
END $function$;
