-- Fix app.claim_starter_welcome_decks so Foundations starter decks always
-- select FDN printings by cs.code = 'fdn' (not external_set_ref) and use the
-- exact canonical unlimited nonfoil basic land collector numbers (Plains 273,
-- Island 274, Swamp 276, Mountain 278, Forest 281).
BEGIN;

DO $$
DECLARE
  fn_def text;
BEGIN
  SELECT pg_get_functiondef('app.claim_starter_welcome_decks(text[])'::regprocedure)
    INTO fn_def;

  -- Fix set code lookup (external_set_ref is 'scryfall:set:fdn', cs.code is 'fdn').
  fn_def := replace(
    fn_def,
    'lower(coalesce(cs.external_set_ref, '''')) = ''fdn''',
    'lower(coalesce(cs.code, '''')) = ''fdn'''
  );

  -- Pin basic land selection to the canonical unlimited nonfoil collector number.
  fn_def := replace(
    fn_def,
    'WHERE lower(cd.name) = lower(basic_name)
      ORDER BY
        (CASE WHEN lower(coalesce(cs.code, '''')) = ''fdn'' THEN 0 ELSE 1 END),
        (CASE WHEN p.finish = ''nonfoil'' THEN 0 ELSE 1 END),
        p.id',
    'WHERE lower(cd.name) = lower(basic_name)
      ORDER BY
        (CASE WHEN lower(coalesce(cs.code, '''')) = ''fdn''
                   AND p.finish = ''nonfoil''
                   AND p.collector_number = (CASE basic_name
                     WHEN ''Plains'' THEN ''273''
                     WHEN ''Island'' THEN ''274''
                     WHEN ''Swamp'' THEN ''276''
                     WHEN ''Mountain'' THEN ''278''
                     WHEN ''Forest'' THEN ''281''
                   END)
              THEN 0 ELSE 1 END),
        (CASE WHEN lower(coalesce(cs.code, '''')) = ''fdn'' THEN 0 ELSE 1 END),
        (CASE WHEN p.finish = ''nonfoil'' THEN 0 ELSE 1 END),
        p.id'
  );

  EXECUTE fn_def;
END
$$;

COMMIT;
