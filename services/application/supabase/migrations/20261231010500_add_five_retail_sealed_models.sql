-- Extend sealed_product.physical_model_kind with the five new retail 3D forms
-- (`modern_deck_box`, `draft_multipack`, `collector_tin`, `toolkit_box`,
-- `multi_deck_display`) and backfill matching catalog SKUs in lockstep with
-- `resolveSealedModelKind` in packages/sealed-products/src/product-spec.ts.

ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_physical_model_kind_check;

ALTER TABLE app.sealed_product
  ADD CONSTRAINT sealed_product_physical_model_kind_check
  CHECK (
    physical_model_kind = ANY (ARRAY[
      'booster_pack'::text,
      'theme_booster'::text,
      'prerelease_pack'::text,
      'booster_box'::text,
      'collector_display_box'::text,
      'bundle_box'::text,
      'commander_precon_box'::text,
      'planeswalker_window_box'::text,
      'starter_kit_box'::text,
      'secret_lair_sleeve'::text,
      'scene_box'::text,
      'spellbook_vault'::text,
      'collector_vault_box'::text,
      'vintage_deck_box'::text,
      'multiplayer_board_box'::text,
      'master_carton'::text,
      'modern_deck_box'::text,
      'draft_multipack'::text,
      'collector_tin'::text,
      'toolkit_box'::text,
      'multi_deck_display'::text
    ])
  );

-- 1. Collector Tins (outer packaging precedes single deck/box fallbacks)
UPDATE app.sealed_product
SET physical_model_kind = 'collector_tin'
WHERE product_line NOT IN ('sealed_case', 'secret_lair')
  AND lower(title) ~ '\mtins?\M'
  AND physical_model_kind <> 'collector_tin';

-- 2. Deck Builder's Toolkits, Starter Collections, Storage Boxes, and Gift Boxes
UPDATE app.sealed_product
SET physical_model_kind = 'toolkit_box'
WHERE product_line NOT IN ('sealed_case', 'secret_lair')
  AND physical_model_kind <> 'collector_tin'
  AND (
    lower(title) ~ '\m(toolkit|starter collection|deck builder box|storage box|land station)\M'
    OR lower(btrim(title)) ~ '\mgift box$'
  )
  AND physical_model_kind <> 'toolkit_box';

-- 3. Multi-Deck Retail Displays and Set-of-N Deck Packs
UPDATE app.sealed_product
SET physical_model_kind = 'multi_deck_display'
WHERE product_line NOT IN ('sealed_case', 'secret_lair')
  AND physical_model_kind NOT IN ('collector_tin', 'toolkit_box')
  AND lower(title) ~ '\m(decks?|intro packs?)\M'
  AND lower(title) ~ '\m(display|set of ([2-9]|[1-9][0-9]+))\M'
  AND physical_model_kind <> 'multi_deck_display';

-- 4. 3-Booster Draft Packs, Multipacks, and Retail Blister Packs
UPDATE app.sealed_product
SET physical_model_kind = 'draft_multipack'
WHERE product_line = 'prerelease_pack'
  AND physical_model_kind NOT IN ('collector_tin', 'toolkit_box', 'multi_deck_display')
  AND lower(title) ~ '\m(3[- ]booster|draft pack|blister pack|multipack)\M'
  AND physical_model_kind <> 'draft_multipack';

-- 5. Modern Precon / Welcome / Challenger / Event / Post-2002 Theme Decks
UPDATE app.sealed_product AS sp
SET physical_model_kind = 'modern_deck_box'
FROM app.card_set AS cs
WHERE sp.set_id = cs.id
  AND sp.product_line = 'precon_deck'
  AND sp.physical_model_kind = 'vintage_deck_box'
  AND (cs.released_at IS NULL OR EXTRACT(YEAR FROM cs.released_at) > 2002);

-- Catch any precon_deck without a linked card_set row that isn't a classic <=2002 set
UPDATE app.sealed_product
SET physical_model_kind = 'modern_deck_box'
WHERE set_id IS NULL
  AND product_line = 'precon_deck'
  AND physical_model_kind = 'vintage_deck_box'
  AND lower(title) !~ '^(199[0-9]|200[0-2]|tempest|stronghold|exodus|urza''s (saga|legacy|destiny)|mercadian masques|nemesis|prophecy|invasion|planeshift|apocalypse|odyssey|torment|judgment|onslaught|seventh edition)\M';
