-- Rotate only the Crucible half of future welcome claims. Preserve existing grants,
-- the Foundations list, the claim's access checks and the canonical basic lands.
DO $m11$
DECLARE
  src text := pg_get_functiondef('app.claim_starter_welcome_decks(text[])'::regprocedure);
  first_line int := strpos(src, 'WITH m12_half_cards(color, card_name, qty) AS (');
  last_line int := strpos(src, 'FROM m12_half_cards hc');
BEGIN
  IF first_line = 0 OR last_line <= first_line THEN
    RAISE EXCEPTION 'Unexpected Crucible starter claim definition';
  END IF;

  src := left(src, first_line - 1) || $cards$WITH m11_half_cards(color, card_name, qty) AS (
        VALUES
          ('white', 'Elite Vanguard', 2),
          ('white', 'Blinding Mage', 2),
          ('white', 'Stormfront Pegasus', 2),
          ('white', 'Silvercoat Lion', 2),
          ('white', 'Wild Griffin', 2),
          ('white', 'Serra Angel', 2),
          ('white', 'Pacifism', 2),
          ('white', 'Mighty Leap', 2),
          ('white', 'Angelic Arbiter', 1),
          ('blue', 'Unsummon', 2),
          ('blue', 'Augury Owl', 2),
          ('blue', 'Maritime Guard', 2),
          ('blue', 'Aether Adept', 2),
          ('blue', 'Scroll Thief', 2),
          ('blue', 'Azure Drake', 2),
          ('blue', 'Air Servant', 2),
          ('blue', 'Ice Cage', 2),
          ('blue', 'Conundrum Sphinx', 1),
          ('black', 'Child of Night', 2),
          ('black', 'Barony Vampire', 2),
          ('black', 'Liliana''s Specter', 2),
          ('black', 'Gravedigger', 2),
          ('black', 'Rotting Legion', 2),
          ('black', 'Assassinate', 2),
          ('black', 'Stabbing Pain', 2),
          ('black', 'Disentomb', 2),
          ('black', 'Royal Assassin', 1),
          ('red', 'Goblin Balloon Brigade', 2),
          ('red', 'Goblin Piker', 2),
          ('red', 'Fiery Hellhound', 2),
          ('red', 'Canyon Minotaur', 2),
          ('red', 'Vulshok Berserker', 2),
          ('red', 'Chandra''s Outrage', 2),
          ('red', 'Thunder Strike', 2),
          ('red', 'Fireball', 2),
          ('red', 'Ancient Hellkite', 1),
          ('green', 'Sylvan Ranger', 2),
          ('green', 'Runeclaw Bear', 2),
          ('green', 'Sacred Wolf', 2),
          ('green', 'Giant Spider', 2),
          ('green', 'Spined Wurm', 2),
          ('green', 'Greater Basilisk', 2),
          ('green', 'Giant Growth', 2),
          ('green', 'Nature''s Spiral', 2),
          ('green', 'Mitotic Slime', 1)
      )
      SELECT hc.card_name, hc.qty
      $cards$ || substr(src, last_line);
  src := replace(replace(replace(src, 'm12', 'm11'), 'M12', 'M11'), 'Magic 2012', 'Magic 2011');
  EXECUTE src;
END
$m11$;

-- Bootstrap a fresh installation before its first catalogue sync. The release
-- publisher owns later rotations and never rewinds a different active pool.
UPDATE app.crucible_active_set SET set_code = 'M11', updated_at = clock_timestamp()
WHERE set_code = 'M12' AND (
  SELECT array_agg(set_code ORDER BY set_code) FROM app.crucible_active_set
) = ARRAY['BNG','EVE','JOU','LRW','M12','MOR','SHM','THS']::text[];
