-- Reclassify misrouted sealed product SKUs so they render with the matching
-- physical 3D form (Play Packs, Compleat Edition Booster, Final Fantasy Deck
-- Builder Box, Secret Lair Festival in a Box, and individual Archenemy /
-- Battle Royale theme decks).

UPDATE app.sealed_product
SET
  product_line = 'play_booster',
  physical_model_kind = 'booster_pack'
WHERE lower(title) LIKE '%play pack%'
  AND (product_line <> 'play_booster' OR physical_model_kind <> 'booster_pack');

UPDATE app.sealed_product
SET
  product_line = 'collector_booster',
  physical_model_kind = 'booster_pack'
WHERE lower(title) LIKE '%compleat edition booster%'
  AND (product_line <> 'collector_booster' OR physical_model_kind <> 'booster_pack');

UPDATE app.sealed_product
SET
  product_line = 'bundle',
  physical_model_kind = 'bundle_box'
WHERE lower(title) LIKE '%deck builder box%'
  AND (product_line <> 'bundle' OR physical_model_kind <> 'bundle_box');

UPDATE app.sealed_product
SET
  product_line = 'box_set',
  physical_model_kind = 'collector_vault_box'
WHERE lower(title) LIKE '%festival in a box%'
  AND (product_line <> 'box_set' OR physical_model_kind <> 'collector_vault_box');

UPDATE app.sealed_product
SET
  product_line = 'precon_deck',
  physical_model_kind = 'vintage_deck_box'
WHERE (lower(title) LIKE 'archenemy theme deck %' OR lower(title) LIKE 'battle royale theme deck %')
  AND lower(title) NOT LIKE '%set of%'
  AND lower(title) NOT LIKE '%box set%'
  AND (product_line <> 'precon_deck' OR physical_model_kind <> 'vintage_deck_box');
