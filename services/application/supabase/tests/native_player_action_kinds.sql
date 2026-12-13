BEGIN;
DO $test$
DECLARE
  game_id uuid := gen_random_uuid();
  context_id uuid := gen_random_uuid();
  original jsonb := jsonb_build_object('requestId',gen_random_uuid(),
    'basis',jsonb_build_object('gameId',game_id,'contextId',context_id,'epoch','1','revision','22'),
    'action',jsonb_build_object('kind','activate-untargeted-ability',
      'source','object:fetch','ability','ability:fetch','payment',null));
  envelope jsonb := jsonb_build_object('gameId',game_id,'contextId',context_id);
  action_kind text;
BEGIN
  FOREACH action_kind IN ARRAY ARRAY[
    'cast-face-down',
    'turn-face-up',
    'cast-with-resources',
    'plot',
    'foretell',
    'suspend',
    'cast-untargeted',
    'cast-targeted',
    'activate-with-creatures',
    'activate-with-cost-objects',
    'activate-untargeted-ability',
    'cycle',
    'ninjutsu',
    'transmute',
    'activate-emblem',
    'activate-permanent-targets',
    'activate-untargeted-x',
    'activate-loyalty-x',
    'activate-ability',
    'activate-modal-ability',
    'activate-mana',
    'activate-mana-with-cost-objects',
    'activate-mana-for-player',
    'activate-mana-with-payment',
    'activate-hybrid-mana',
    'activate-mana-with-bundle',
    'play-land',
    'play-land-with-entry-color',
    'play-land-with-entry-reveal',
    'discard-special-action',
    'pass',
    'choose',
    'concede'
  ] LOOP
    original := jsonb_set(original,'{action,kind}',to_jsonb(action_kind));
    IF app.native_player_original_is_valid(original) IS NOT TRUE OR
       app.native_receipt_query_is_valid(envelope || jsonb_build_object('outstanding',jsonb_build_array(original))) IS NOT TRUE THEN
      RAISE EXCEPTION 'valid action kind rejected at receipt preflight: %', action_kind;
    END IF;
  END LOOP;
  IF app.native_player_original_is_valid(original || '{"actor":"fake"}')
    OR app.native_player_original_is_valid(original || '{"basis":{}}')
    OR app.native_player_original_is_valid(original || '{"requestId":"invalid"}')
    OR app.native_player_original_is_valid(original || '{"action":{"kind":"unknown"}}')
    OR app.native_receipt_query_is_valid(envelope || jsonb_build_object('outstanding',jsonb_build_array(original,original))) THEN
    RAISE EXCEPTION 'invalid envelope or action accepted';
  END IF;
END
$test$;
ROLLBACK;
