BEGIN;

-- Keep the pet ID, entitlements, price, and all equipped deck and account references.
DO $$
BEGIN
  UPDATE app.cosmetic
     SET asset_ref = 'store-pet-bracken',
         display_name = 'Bracken',
         name = 'Bracken',
         description = 'A tiny hermit crab who carries a mossy wizard tower and casts a shower of stars with his wand.'
   WHERE id = 'e0000007-0007-4000-8000-000000000001'
     AND kind = 'pet' AND asset_ref = 'store-pet-morrow';
  IF NOT FOUND THEN
    RAISE EXCEPTION 'Expected the original pet in the seventh companion slot';
  END IF;
END $$;

COMMIT;
