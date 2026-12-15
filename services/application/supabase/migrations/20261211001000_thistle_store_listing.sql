BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES ('e0000007-0005-4000-8000-000000000001', 'pet', 'store-pet-thistle', 'active', false,
        'Thistle', 'Thistle', 'A moss-backed woodland rabbit who thumps a hind paw and brings wildflowers into bloom.', 799, 'mythic');

COMMIT;
