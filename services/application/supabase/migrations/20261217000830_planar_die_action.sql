-- Admit planar rolls through both native command submission and receipt lookup.
-- Legality, payment and the die result are determined by the native engine.
DO $upgrade$
DECLARE
  definition text := pg_get_functiondef('app.native_player_original_is_valid(jsonb)'::regprocedure);
  anchor text := $kind$'discard-special-action'$kind$;
BEGIN
  IF strpos(definition, $kind$'roll-planar-die'$kind$) = 0 THEN
    IF cardinality(string_to_array(definition, anchor)) <> 2 THEN
      RAISE EXCEPTION 'unexpected player action validator';
    END IF;
    EXECUTE replace(definition, anchor, anchor || $kind$,'roll-planar-die'$kind$);
  END IF;
END
$upgrade$;
