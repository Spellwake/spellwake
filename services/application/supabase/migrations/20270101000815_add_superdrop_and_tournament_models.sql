-- Keep stored model kinds in sync with the two retail refinements.
ALTER TABLE app.sealed_product
  DROP CONSTRAINT sealed_product_physical_model_kind_check,
  ADD CONSTRAINT sealed_product_physical_model_kind_check
  CHECK (physical_model_kind IN (
    'booster_pack', 'theme_booster', 'prerelease_pack', 'booster_box',
    'collector_display_box', 'bundle_box', 'commander_precon_box',
    'planeswalker_window_box', 'starter_kit_box', 'secret_lair_sleeve',
    'scene_box', 'spellbook_vault', 'collector_vault_box', 'vintage_deck_box',
    'multiplayer_board_box', 'master_carton', 'modern_deck_box', 'draft_multipack',
    'collector_tin', 'toolkit_box', 'multi_deck_display',
    'secret_lair_bundle_box', 'modern_tournament_pack'
  ));

UPDATE app.sealed_product
SET physical_model_kind = 'secret_lair_bundle_box'
WHERE (product_line = 'secret_lair' OR title ~* '\msecret lair\M')
  AND product_line NOT IN ('sealed_case', 'commander_deck')
  AND title !~* 'festival in a box'
  AND title ~* '\m(bundle|superdrop|drop collection|secret lair collection|collection of drops|set of ([2-9]|[1-9][0-9]+))\M'
  AND physical_model_kind <> 'secret_lair_bundle_box';

-- Standalone packs only. A display or shipping case keeps its outer form.
UPDATE app.sealed_product AS sp
SET physical_model_kind = 'modern_tournament_pack'
WHERE (sp.product_line = 'tournament_pack' OR sp.title ~* '\mtournament pack\M')
  AND sp.product_line <> 'sealed_case'
  AND sp.title !~* '\m(display|case|carton|box)\M'
  AND sp.physical_model_kind <> 'modern_tournament_pack'
  AND COALESCE(
    (SELECT cs.released_at >= DATE '2003-01-01' FROM app.card_set AS cs WHERE cs.id = sp.set_id),
    upper(sp.set_code) IN ('MRD', 'CHK', 'RAV', 'TSP', 'LRW', 'SHM', 'ALA')
      OR sp.title ~* '^(mirrodin|champions of kamigawa|ravnica|time spiral|lorwyn|shadowmoor|shards of alara)\M'
  );
