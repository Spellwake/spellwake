BEGIN;

-- The catalogue sets terms for new checkouts. Existing purchases keep their quoted amounts.
UPDATE app.cosmetic SET price_cents = 899
WHERE id = 'e0000007-0001-4000-8000-000000000001' AND kind = 'pet' AND asset_ref = 'store-pet-wick';

UPDATE app.cosmetic SET price_cents = 749
WHERE id = 'e0000007-0002-4000-8000-000000000001' AND kind = 'pet' AND asset_ref = 'store-pet-cinder';

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES ('e0000007-0003-4000-8000-000000000001', 'pet', 'store-pet-rattle', 'active', false,
        'Rattle', 'Rattle', 'A little skeleton who falls apart and pulls himself back together when tapped.', 799, 'mythic');

COMMIT;
