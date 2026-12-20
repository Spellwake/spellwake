-- Allow supplemental catalogue creature-subtype vocabularies (`CR-YYYYMMDD+extra-subtypes`)
-- produced by `creature_rules::catalogue()` during dynamic Commander release refresh.
DO $migration$
DECLARE
  target regprocedure := 'app.register_dynamic_commander_release(uuid,text,text,text,text,text)'::regprocedure;
  definition text := pg_get_functiondef(target);
  old_pattern text := $old$'^CR-[0-9]{8}$'$old$;
  new_pattern text := $new$'^CR-[0-9]{8}(\+extra-subtypes)?$'$new$;
BEGIN
  IF strpos(definition, new_pattern) > 0 THEN
    RETURN;
  END IF;
  IF array_length(string_to_array(definition, old_pattern), 1) <> 2 THEN
    RAISE EXCEPTION 'Unexpected rules_revision regex in %', target;
  END IF;
  EXECUTE replace(definition, old_pattern, new_pattern);
END
$migration$;
