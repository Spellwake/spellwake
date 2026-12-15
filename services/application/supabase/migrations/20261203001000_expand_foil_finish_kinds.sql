-- Expand app.sealed_product_sheet.finish_kind to cover all 18 v3 WebGL2 foil treatments.
BEGIN;

ALTER TABLE app.sealed_product_sheet
  DROP CONSTRAINT IF EXISTS sealed_product_sheet_finish_kind_check,
  ADD CONSTRAINT sealed_product_sheet_finish_kind_check CHECK (finish_kind IN (
    'nonfoil',
    'traditional',
    'etched',
    'galaxy',
    'surge',
    'fractured',
    'halo',
    'gilded',
    'neon_ink',
    'pattern_foil',
    'double_rainbow',
    'confetti',
    'oil_slick',
    'textured',
    'raised_foil',
    'ripple',
    'first_place',
    'silver_scroll'
  ));

COMMIT;
