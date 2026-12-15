BEGIN;

-- Some catalogue revisions have no individual faces. Return the visible
-- definition's characteristics in the same format as a stored front face.
CREATE OR REPLACE FUNCTION app.card_printing_rich_json(p_printing_id uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  WITH latest_legality AS (
    SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
  )
  SELECT jsonb_build_object(
    'printingId', p.id,
    'definitionId', d.id,
    'oracleRef', d.oracle_ref,
    'name', d.name,
    'externalPrintingRef', p.external_printing_ref,
    'rarity', p.rarity,
    'finish', p.finish,
    'isUniversesBeyond', (COALESCE(p.is_universes_beyond, false) OR COALESCE(d.ub_only_oracle, false)),
    'isGameChanger', COALESCE(d.is_game_changer, false),
    'imageUrl', app.printing_art_url(p.image_ref, p.external_printing_ref),
    'setId', s.id,
    'setName', s.name,
    'setCode', COALESCE(NULLIF(btrim(s.code), ''), s.external_set_ref),
    'rulesTextRef', rev.rules_text_ref,
    'faces', COALESCE((
      SELECT jsonb_agg(
        jsonb_build_object(
          'faceIndex', f.face_index,
          'name', f.name,
          'characteristicsRef',
          CASE
            WHEN f.face_index = 0
              AND d.mana_cost IS NOT NULL
              AND f.characteristics_ref LIKE '{%'
              AND NOT ((f.characteristics_ref::jsonb) ? 'mana_cost')
            THEN (f.characteristics_ref::jsonb || jsonb_build_object('mana_cost', d.mana_cost))::text
            ELSE f.characteristics_ref
          END
        ) ORDER BY f.face_index
      )
      FROM app.card_face f
      WHERE f.definition_revision_id = rev.id
    ), CASE WHEN NULLIF(btrim(d.type_line), '') IS NOT NULL THEN
      jsonb_build_array(jsonb_build_object(
        'faceIndex', 0,
        'name', d.name,
        'characteristicsRef', jsonb_strip_nulls(jsonb_build_object(
          'type_line', d.type_line,
          'mana_cost', d.mana_cost,
          'mana_value', d.mana_value,
          'colors', d.colors,
          'color_identity', d.color_identity
        ))::text
      ))
    ELSE '[]'::jsonb END),
    'legalities', COALESCE((
      SELECT jsonb_object_agg(fmt.key, cl.status)
      FROM app.card_legality cl
      JOIN app.format fmt ON fmt.id = cl.format_id
      JOIN latest_legality ll ON ll.id = cl.legality_revision_id
      WHERE cl.definition_id = d.id
    ), '{}'::jsonb)
  )
  FROM app.printing p
  JOIN app.card_definition d ON d.id = p.definition_id
  JOIN app.card_set s ON s.id = p.set_id
  LEFT JOIN LATERAL (
    SELECT r.id, r.rules_text_ref
    FROM app.card_definition_revision r
    WHERE r.definition_id = d.id
      AND app.catalogue_source_visible(r.catalogue_receipt_id)
    ORDER BY r.id DESC
    LIMIT 1
  ) rev ON TRUE
  WHERE p.id = p_printing_id
    AND app.catalogue_source_visible(p.catalogue_receipt_id)
    AND app.catalogue_source_visible(d.catalogue_receipt_id)
    AND app.catalogue_source_visible(s.catalogue_receipt_id)
$$;

COMMIT;
