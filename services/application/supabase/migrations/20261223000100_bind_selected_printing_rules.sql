-- Keep gameplay-relevant printing facts private to preparation. Existing
-- matches read their sealed Initial. No lookup of today's art occurs on replay.
-- SQL NULL denotes an older writer omitting the field. JSON null explicitly
-- clears facts. Resolve omission against the locked row in ON CONFLICT, never
-- a pre-lock SELECT which could overwrite a concurrent printing correction.
ALTER TABLE app.printing ADD COLUMN printing_rules jsonb
  CHECK (printing_rules IS NULL OR printing_rules = 'null'::jsonb OR (
    jsonb_typeof(printing_rules) = 'object'
    AND printing_rules ?& ARRAY['isAcorn', 'watermarks', 'borderColor']
    AND printing_rules - ARRAY['isAcorn', 'watermarks', 'borderColor'] = '{}'::jsonb
    AND jsonb_typeof(printing_rules->'isAcorn') = 'boolean'
    AND jsonb_typeof(printing_rules->'borderColor') IN ('string', 'null')
    AND jsonb_typeof(printing_rules->'watermarks') = 'array'
    AND jsonb_array_length(printing_rules->'watermarks') BETWEEN 1 AND 8
    AND NOT jsonb_path_exists(printing_rules, '$.watermarks[*] ? (@.type() != "null" && @.type() != "string")')
    AND octet_length(printing_rules::text) <= 2048
  ));

-- Preserve the current set-based ingestion plan, deduplication, permissions and
-- admission source contract. Fail migration if a later definition has drifted.
DO $migration$
DECLARE
  src text;
  patch record;
BEGIN
  src := replace(pg_get_functiondef('app.upsert_dynamic_catalogue_cards(jsonb,jsonb)'::regprocedure), chr(13), '');
  FOR patch IN SELECT * FROM (VALUES
    ($a$'printingsUpserted', printings_upserted$a$,
     $b$'printingsUpserted', printings_upserted, 'printingRulesVersion', 1$b$, 1),
    ($a$ AS border_color,$a$, $b$ AS border_color, item->'printingRules' AS printing_rules,$b$, 1),
    ($a$rp.border_color,$a$, $b$rp.border_color, rp.printing_rules,$b$, 1),
    (E'\n        border_color,\n', E'\n        border_color, printing_rules,\n', 2),
    ($a$border_color = COALESCE(EXCLUDED.border_color, app.printing.border_color),$a$,
     $b$border_color = COALESCE(EXCLUDED.border_color, app.printing.border_color),
          printing_rules = COALESCE(EXCLUDED.printing_rules, app.printing.printing_rules),$b$, 1)
  ) AS p(before_text, after_text, occurrences) LOOP
    IF (length(src) - length(replace(src, patch.before_text, ''))) <> length(patch.before_text) * patch.occurrences THEN
      RAISE EXCEPTION 'unexpected dynamic printing source';
    END IF;
    src := replace(src, patch.before_text, patch.after_text);
  END LOOP;
  EXECUTE src;

  src := replace(pg_get_functiondef('app.native_deck_source(uuid,uuid)'::regprocedure), chr(13), '');
  IF strpos(src, $a$'setId', printing.set_id$a$) = 0 OR strpos(src, 'printing.id = e.printing_id') = 0 THEN
    RAISE EXCEPTION 'unexpected native printing source';
  END IF;
  src := replace(src, $a$'setId', printing.set_id$a$ || E'\n    ) END,',
    $b$'setId', printing.set_id
    ) || CASE WHEN NULLIF(printing.printing_rules, 'null'::jsonb) IS NULL THEN '{}'::jsonb
              ELSE jsonb_build_object('rules', printing.printing_rules) END END,$b$);
  IF strpos(src, 'printing.printing_rules') = 0 THEN
    RAISE EXCEPTION 'missing physical rules projection';
  END IF;
  EXECUTE src;
END;
$migration$;
