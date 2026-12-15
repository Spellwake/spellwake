BEGIN;

-- Keep ownership and equipped decks attached to the original rainbow glass.
DO $$
BEGIN
  UPDATE app.cosmetic
     SET display_name = 'Prism Mosaic',
         name = 'Prism Mosaic',
         description = 'A wheel of rainbow glass set in two fine rings of lead.'
   WHERE id = 'e0000005-0001-4000-8000-000000000035'
     AND kind = 'sleeve' AND asset_ref = 'store-sleeve-cathedral-stained';
  IF NOT FOUND THEN
    RAISE EXCEPTION 'Missing original stained glass sleeve';
  END IF;
END $$;

INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity
) VALUES (
  'e0000005-0001-4000-8000-000000000051', 'sleeve', 'store-sleeve-cathedral-rose', 'active', false,
  'Cathedral Stained Glass', 'Cathedral Stained Glass',
  'A gilded rose window framed by five arches of jewel-toned glass.', 449, 'mythic'
);

COMMIT;
