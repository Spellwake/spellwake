BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES ('e0000007-0002-4000-8000-000000000001', 'pet', 'store-pet-cinder', 'active', false,
        'Cinder', 'Cinder', 'A perched fire dragon that breathes flame when tapped.', 349, 'mythic');

COMMIT;
