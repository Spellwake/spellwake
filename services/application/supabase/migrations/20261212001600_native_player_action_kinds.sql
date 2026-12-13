-- Receipt lookup and submission must accept the same discriminants as
-- player_wire::PlayerAction. Keep the original envelope checks and any local
-- debug-only developer entry. The API validates payloads and authority.
BEGIN;
DO $upgrade$
DECLARE
  definition text := pg_get_functiondef('app.native_player_original_is_valid(jsonb)'::regprocedure);
  anchor text := $old$'activate-ability','activate-mana','play-land'$old$;
BEGIN
  IF cardinality(string_to_array(definition, anchor)) <> 2 THEN
    RAISE EXCEPTION 'unexpected player action validator';
  END IF;
  EXECUTE replace(definition,anchor,$actions$'activate-ability','activate-mana','play-land',
    'cast-face-down',
    'turn-face-up',
    'cast-with-resources',
    'plot',
    'foretell',
    'suspend',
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
    'activate-modal-ability',
    'activate-mana-with-cost-objects',
    'activate-mana-for-player',
    'activate-mana-with-payment',
    'activate-hybrid-mana',
    'activate-mana-with-bundle',
    'play-land-with-entry-color',
    'play-land-with-entry-reveal',
    'discard-special-action'$actions$);
END
$upgrade$;
COMMIT;
