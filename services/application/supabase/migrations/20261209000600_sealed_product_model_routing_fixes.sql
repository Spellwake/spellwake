-- Full sealed_product 3D model routing alignment:
-- Brings app.sealed_product into 100% agreement with classifyMtgjsonProductLine()
-- and resolveSealedModelKind() across all 3,618 SKUs (16 physical 3D models).

-- 0. Expand physical_model_kind CHECK constraint to cover all 16 authentic 3D models
ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_physical_model_kind_check,
  ADD CONSTRAINT sealed_product_physical_model_kind_check CHECK (physical_model_kind IN (
    'booster_pack',
    'theme_booster',
    'prerelease_pack',
    'booster_box',
    'collector_display_box',
    'bundle_box',
    'commander_precon_box',
    'planeswalker_window_box',
    'starter_kit_box',
    'secret_lair_sleeve',
    'scene_box',
    'spellbook_vault',
    'collector_vault_box',
    'vintage_deck_box',
    'multiplayer_board_box',
    'master_carton'
  ));
--   1. Secret Lair Bundles & Drop Decks -> secret_lair / secret_lair_sleeve
--      (preserving Secret Lair Commander Decks on commander_deck / commander_precon_box)
--   2. Classic 1993-2008 Starter Decks & Tournament Packs -> tournament_pack / vintage_deck_box
--   3. Gift Bundles & special Bundles -> gift_bundle / bundle_box (foil Bundle silhouette)
--   4. Deck Builder's Toolkits -> bundle / bundle_box
--   5. Draft Night, Archenemy, Planechase, Explorers of Ixalan, Clue Edition, Battle Royale
--      -> multiplayer_box / multiplayer_board_box
--   6. Commander Kits / Packs & Brawl Decks -> commander_deck / commander_precon_box
--   7. Booster Battle Packs & Two-Player Starters -> starter_kit / starter_kit_box
--   8. Mythic Editions -> booster_box / booster_box
--   9. Single-deck Duels of the Planeswalkers & Starter 1999 Theme Decks -> precon_deck / vintage_deck_box

-- 1. Secret Lair Bundles & Drop Decks (not Commander Decks) -> secret_lair / secret_lair_sleeve
UPDATE app.sealed_product
SET product_line = 'secret_lair',
    physical_model_kind = 'secret_lair_sleeve',
    is_container = (title ~* '\mSet of [0-9]+\M'),
    pack_count = CASE
      WHEN title ~* '\mSet of [0-9]+\M'
      THEN least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
      ELSE NULL
    END
WHERE (lower(title) LIKE '%secret lair%' OR lower(set_code) = 'sld')
  AND lower(title) NOT LIKE '%commander deck%'
  AND (product_line <> 'secret_lair' OR physical_model_kind <> 'secret_lair_sleeve');

-- 2. Classic 1993-2008 Starter Decks & Tournament Packs -> tournament_pack / vintage_deck_box
UPDATE app.sealed_product
SET product_line = 'tournament_pack',
    physical_model_kind = 'vintage_deck_box',
    is_container = false,
    pack_count = NULL,
    card_count = CASE
      WHEN coalesce(card_count, 0) < 60 THEN
        CASE WHEN lower(title) LIKE '%tournament%' THEN 75 ELSE 60 END
      ELSE card_count
    END
WHERE (
    lower(title) LIKE '%tournament pack%'
    OR (
      lower(title) LIKE '%starter deck%'
      AND lower(title) NOT LIKE '%commander%'
      AND lower(title) NOT LIKE '%two-player%'
      AND lower(title) NOT LIKE '%two player%'
    )
  )
  AND (product_line <> 'tournament_pack' OR physical_model_kind <> 'vintage_deck_box');

-- 3. Gift Bundles & special Bundles -> bundle_box (retires collector_vault_box for bundles)
UPDATE app.sealed_product
SET physical_model_kind = 'bundle_box'
WHERE product_line = 'gift_bundle'
  AND physical_model_kind <> 'bundle_box';

UPDATE app.sealed_product
SET product_line = 'gift_bundle',
    physical_model_kind = 'bundle_box'
WHERE (
    lower(title) LIKE '%gift bundle%'
    OR lower(title) LIKE '%gift box%'
    OR lower(title) LIKE '%chocobo bundle%'
    OR lower(title) LIKE '%codex bundle%'
    OR lower(title) LIKE '%arcanum bundle%'
    OR lower(title) LIKE '%beam me up bundle%'
    OR lower(title) LIKE '%compleat%'
  )
  AND lower(title) NOT LIKE '%land pack%'
  AND lower(title) NOT LIKE '%secret lair%'
  AND (product_line <> 'gift_bundle' OR physical_model_kind <> 'bundle_box');

-- 4. Deck Builder's Toolkits -> bundle / bundle_box
UPDATE app.sealed_product
SET product_line = 'bundle',
    physical_model_kind = 'bundle_box',
    is_container = false,
    pack_count = NULL
WHERE lower(title) LIKE '%toolkit%'
  AND (product_line <> 'bundle' OR physical_model_kind <> 'bundle_box');

-- 5. Multiplayer / Draft Night / Planechase / Archenemy / Clue Edition / Battle Royale -> multiplayer_board_box
UPDATE app.sealed_product
SET product_line = 'multiplayer_box',
    physical_model_kind = 'multiplayer_board_box',
    is_container = (title ~* '\mSet of [0-9]+\M'),
    pack_count = CASE
      WHEN title ~* '\mSet of [0-9]+\M'
      THEN least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
      ELSE NULL
    END
WHERE (
    lower(title) LIKE '%draft night%'
    OR lower(title) LIKE '%planechase%'
    OR lower(title) LIKE '%archenemy%'
    OR lower(title) LIKE '%explorers of ixalan%'
    OR lower(title) LIKE '%clue edition%'
    OR lower(title) LIKE '%battle royale%'
    OR lower(title) LIKE '%game night%'
    OR lower(title) LIKE '%beginner box%'
  )
  AND lower(title) NOT LIKE '%box topper%'
  AND lower(title) NOT LIKE '%booster%'
  AND (product_line <> 'multiplayer_box' OR physical_model_kind <> 'multiplayer_board_box');

-- 5b. Restore any Archenemy / Clue Edition booster packs or booster boxes to booster_pack / booster_box
UPDATE app.sealed_product
SET product_line = 'booster_box',
    physical_model_kind = 'booster_box',
    is_container = true
WHERE lower(title) LIKE '%booster box%'
  AND (product_line <> 'booster_box' OR physical_model_kind NOT IN ('booster_box', 'collector_display_box'));

UPDATE app.sealed_product
SET product_line = 'draft_booster',
    physical_model_kind = 'booster_pack',
    is_container = false,
    pack_count = 1
WHERE (lower(title) LIKE '%archenemy%booster%' OR lower(title) LIKE '%clue edition%booster%')
  AND lower(title) NOT LIKE '%booster box%'
  AND (product_line <> 'draft_booster' OR physical_model_kind <> 'booster_pack');

-- 5c. Deckmasters 2001 Garfield vs Finkel Tin -> duel_deck / starter_kit_box
UPDATE app.sealed_product
SET product_line = 'duel_deck',
    physical_model_kind = 'starter_kit_box'
WHERE lower(title) LIKE '%garfield vs%finkel%'
  AND (product_line <> 'duel_deck' OR physical_model_kind <> 'starter_kit_box');

-- 6. Commander Kits/Packs & Brawl Decks -> commander_deck / commander_precon_box
UPDATE app.sealed_product
SET product_line = 'commander_deck',
    physical_model_kind = 'commander_precon_box',
    is_container = (title ~* '\mSet of [0-9]+\M'),
    pack_count = CASE
      WHEN title ~* '\mSet of [0-9]+\M'
      THEN least(12, greatest(2, (regexp_match(title, 'Set of (\d+)', 'i'))[1]::integer))
      ELSE NULL
    END,
    card_count = CASE WHEN coalesce(card_count, 0) < 60 THEN 100 ELSE card_count END
WHERE (
    lower(title) LIKE '%commander kit%'
    OR lower(title) LIKE '%commander pack%'
    OR lower(title) LIKE '%brawl deck%'
  )
  AND (product_line <> 'commander_deck' OR physical_model_kind <> 'commander_precon_box');

-- 7. Booster Battle Packs & Two-Player Starter Boxes -> starter_kit / starter_kit_box
UPDATE app.sealed_product
SET product_line = 'starter_kit',
    physical_model_kind = 'starter_kit_box',
    is_container = false,
    pack_count = NULL
WHERE (
    lower(title) LIKE '%booster battle pack%'
    OR lower(title) LIKE '%two-player starter%'
    OR lower(title) LIKE '%two player starter%'
    OR lower(title) LIKE '%clash pack%'
  )
  AND (product_line <> 'starter_kit' OR physical_model_kind <> 'starter_kit_box');

-- 8. Mythic Editions -> booster_box / booster_box
UPDATE app.sealed_product
SET product_line = 'booster_box',
    physical_model_kind = 'booster_box',
    is_container = true,
    pack_count = 24
WHERE lower(title) LIKE '%mythic edition%'
  AND (product_line <> 'booster_box' OR physical_model_kind <> 'booster_box');

-- 9. Single-deck Duels of the Planeswalkers & Starter 1999 Theme Decks -> precon_deck / vintage_deck_box
UPDATE app.sealed_product
SET product_line = 'precon_deck',
    physical_model_kind = 'vintage_deck_box'
WHERE (
    (lower(set_code) = 'dpa' AND lower(title) LIKE '%deck%')
    OR (lower(set_code) = 's99' AND lower(title) LIKE '%theme deck%')
  )
  AND (product_line <> 'precon_deck' OR physical_model_kind <> 'vintage_deck_box');

-- 10. Collector Booster Displays -> collector_display_box
UPDATE app.sealed_product
SET physical_model_kind = 'collector_display_box'
WHERE product_line = 'booster_box'
  AND lower(title) LIKE '%collector%'
  AND physical_model_kind <> 'collector_display_box';

-- 11. Planeswalker Decks & Intro Packs -> planeswalker_window_box
UPDATE app.sealed_product
SET physical_model_kind = 'planeswalker_window_box'
WHERE product_line = 'precon_deck'
  AND (lower(title) LIKE '%planeswalker%' OR lower(title) LIKE '%intro pack%')
  AND physical_model_kind <> 'planeswalker_window_box';

-- 12. Theme Boosters -> theme_booster
UPDATE app.sealed_product
SET physical_model_kind = 'theme_booster'
WHERE product_line = 'theme_booster'
  AND physical_model_kind <> 'theme_booster';

-- 13. Scene Boxes -> scene_box
UPDATE app.sealed_product
SET physical_model_kind = 'scene_box'
WHERE product_line = 'box_set'
  AND lower(title) LIKE '%scene box%'
  AND physical_model_kind <> 'scene_box';

-- 14. From the Vault & Signature Spellbook -> spellbook_vault
UPDATE app.sealed_product
SET physical_model_kind = 'spellbook_vault'
WHERE product_line IN ('box_set', 'anthology_box')
  AND (
    lower(title) LIKE '%from the vault%'
    OR lower(title) LIKE '%signature spellbook%'
    OR lower(title) LIKE '%spellbook%'
  )
  AND physical_model_kind <> 'spellbook_vault';
