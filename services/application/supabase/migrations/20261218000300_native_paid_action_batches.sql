-- Permit the same engine-checked final actions as the native batch bridge.
-- All intermediate steps remain restricted to mana activations.
DO $migration$
DECLARE
  target regprocedure;
  definition text;
  last_kind text := $old$'activate-untargeted-ability'$old$;
  expanded text := $new$'activate-untargeted-ability', 'activate-modal-ability', 'pay-to-ignore-static', 'companion-put-into-hand', 'augment', 'activate-with-cost-objects', 'activate-permanent-targets', 'activate-untargeted-x', 'activate-loyalty-x', 'cycle', 'transmute', 'ninjutsu'$new$;
BEGIN
  FOREACH target IN ARRAY ARRAY[
    'app.native_player_prepared_is_valid(jsonb,jsonb,uuid)'::regprocedure,
    'app.submit_native_player_cast_batch(uuid,uuid,uuid,numeric,text,jsonb)'::regprocedure
  ] LOOP
    definition := pg_get_functiondef(target);
    IF strpos(definition, expanded) > 0 THEN
      CONTINUE;
    END IF;
    IF array_length(string_to_array(definition, last_kind), 1) <> 2 THEN
      RAISE EXCEPTION 'Unexpected native action list in %', target;
    END IF;
    EXECUTE replace(definition, last_kind, expanded);
  END LOOP;
END
$migration$;
