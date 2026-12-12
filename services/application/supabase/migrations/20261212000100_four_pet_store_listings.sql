BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES
  ('e0000007-0006-4000-8000-000000000001', 'pet', 'store-pet-hollow', 'active', false,
   'Hollow', 'Hollow', 'A pocket black hole that draws its glowing disk inward and flares when tapped.', 849, 'mythic'),
  ('e0000007-0007-4000-8000-000000000001', 'pet', 'store-pet-morrow', 'active', false,
   'Morrow', 'Morrow', 'A silver-adorned raven who circles the table and glides back to his perch.', 649, 'mythic'),
  ('e0000007-0008-4000-8000-000000000001', 'pet', 'store-pet-opal', 'active', false,
   'Opal', 'Opal', 'A translucent cube of curious treasures that slosh about when tapped.', 799, 'mythic'),
  ('e0000007-0009-4000-8000-000000000001', 'pet', 'store-pet-vesper', 'active', false,
   'Vesper', 'Vesper', 'A moonlit moth who scatters into luminous dust and gathers herself back together.', 749, 'mythic');

COMMIT;
