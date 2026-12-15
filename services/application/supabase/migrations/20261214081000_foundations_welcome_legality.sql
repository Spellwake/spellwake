-- The old name fallback picked printings outside Foundations with no Standard
-- legality. Keep the original quantities, land base and one-time grant contract.
DO $foundations$
DECLARE
  src text := pg_get_functiondef('app.claim_starter_welcome_decks(text[])'::regprocedure);
  swap record;
BEGIN
  FOR swap IN SELECT * FROM (VALUES
    ('Air Elemental', 'Icewind Elemental'),
    ('Typhoid Rats', 'Pulse Tracker'),
    ('Phyrexian Rager', 'Vampire Spawn'),
    ('Volcanic Geyser', 'Goblin Negotiation')
  ) AS swaps(old_card, new_card)
  LOOP
    IF strpos(src, quote_literal(swap.old_card)) = 0 THEN
      RAISE EXCEPTION 'Expected Foundations welcome card %', swap.old_card;
    END IF;
    src := replace(src, quote_literal(swap.old_card), quote_literal(swap.new_card));
  END LOOP;
  EXECUTE src;
END
$foundations$;
