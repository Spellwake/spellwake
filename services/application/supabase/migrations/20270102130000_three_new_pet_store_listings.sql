BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES
  ('e0000007-000a-4000-8000-000000000001', 'pet', 'store-pet-tock', 'active', false,
   'Tock', 'Tock', 'A porcelain owl built round an alarm clock who winds his own head full circle and rings.', 899, 'mythic'),
  ('e0000007-000b-4000-8000-000000000001', 'pet', 'store-pet-ouro', 'active', false,
   'Ouro', 'Ouro', 'An obsidian and garnet serpent who bites his tail and spins on his edge like a tossed coin.', 949, 'mythic'),
  ('e0000007-000c-4000-8000-000000000001', 'pet', 'store-pet-blot', 'active', false,
   'Blot', 'Blot', 'An ink octopus in a crystal well who writes a glowing rune and wears it when it melts.', 849, 'mythic');

COMMIT;
