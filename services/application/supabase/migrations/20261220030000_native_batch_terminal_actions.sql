-- One terminal action list for preparation and commit. Only a mana activation
-- may precede the last command, including when a player banks several taps.
DO $migration$
DECLARE
  target regprocedure;
  definition text;
  prior_list text;
  action_list constant text := $actions$'activate-mana',
      'cast-untargeted', 'cast-targeted', 'cast-with-resources', 'cast-face-down',
      'turn-face-up', 'activate-ability', 'activate-untargeted-ability',
      'activate-modal-ability', 'pay-to-ignore-static', 'activate-emblem',
      'companion-put-into-hand', 'augment', 'activate-with-cost-objects',
      'activate-permanent-targets', 'activate-untargeted-x', 'activate-loyalty-x',
      'cycle', 'transmute', 'ninjutsu'$actions$;
BEGIN
  FOREACH target IN ARRAY ARRAY[
    'app.native_player_prepared_is_valid(jsonb,jsonb,uuid)'::regprocedure,
    'app.submit_native_player_cast_batch(uuid,uuid,uuid,numeric,text,jsonb)'::regprocedure
  ] LOOP
    definition := pg_get_functiondef(target);
    prior_list := substring(definition FROM $pattern$action_kind NOT IN \(([^)]*'cast-untargeted'[^)]*)\)$pattern$);
    IF prior_list IS NULL OR strpos(prior_list, '''ninjutsu''') = 0
       OR array_length(string_to_array(definition, prior_list), 1) <> 2 THEN
      RAISE EXCEPTION 'Unexpected batch action list in %', target;
    END IF;
    IF prior_list <> action_list THEN
      EXECUTE replace(definition, prior_list, action_list);
    END IF;
  END LOOP;
END
$migration$;
