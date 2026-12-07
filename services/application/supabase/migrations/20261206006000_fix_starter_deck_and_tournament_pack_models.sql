-- Reclassify classic Starter Decks and Tournament Packs (e.g. Alpha/Beta/Unlimited
-- Starter Decks, Sixth Edition / Invasion / Kamigawa / Lorwyn / Alara Tournament Packs)
-- from `prerelease_pack` to `tournament_pack` / `vintage_deck` so they render with the
-- dedicated vintage deck 3D model instead of the Prerelease Pack box.

BEGIN;

UPDATE app.sealed_product
SET
  product_line = 'tournament_pack',
  physical_model_kind = 'vintage_deck_box'
WHERE physical_model_kind = 'prerelease_pack'
  AND title ~* '(starter deck|tournament pack)';

COMMIT;
