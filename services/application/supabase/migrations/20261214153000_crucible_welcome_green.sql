-- Keep future green welcome claims within the qualified M11 card pool.
-- Do not rewrite owned cards, existing decks or previously claimed rewards.
DO $green$
DECLARE
  src text := pg_get_functiondef('app.claim_starter_welcome_decks(text[])'::regprocedure);
  old_line text := $card$('green', 'Spined Wurm', 2)$card$;
  new_line text := $card$('green', 'Yavimaya Wurm', 2)$card$;
BEGIN
  IF strpos(src, 'WITH m11_half_cards') = 0 OR strpos(src, old_line) = 0 THEN
    RAISE EXCEPTION 'Unexpected M11 welcome claim definition';
  END IF;
  EXECUTE replace(src, old_line, new_line);
END
$green$;
