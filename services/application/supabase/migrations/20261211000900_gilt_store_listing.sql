BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES ('e0000007-0004-4000-8000-000000000001', 'pet', 'store-pet-gilt', 'active', false,
        'Gilt', 'Gilt', 'A treasure chest mimic who flips a coin with his tongue and snaps shut when tapped.', 999, 'mythic');

COMMIT;
