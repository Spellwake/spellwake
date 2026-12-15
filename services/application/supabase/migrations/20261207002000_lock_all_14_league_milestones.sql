-- Lock all 14 hand-crafted League Milestones (Welcome v2 + 13 bespoke tracks),
-- retire legacy definitions cleanly (`active = false`) without mutating active
-- player rows, harden starter dedup in `ensure_account_milestones`, and mirror
-- Limited event facts (`native:limited:*`) in `consume_milestone_game_activity`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Retire legacy milestone definitions cleanly
-- ---------------------------------------------------------------------------
UPDATE app.milestone_definition
SET active = false
WHERE key IN (
  'welcome',
  'red-fury',
  'red-deck-wins-v1',
  'green-mastery',
  'black-mastery',
  'stack-and-tempo',
  'alt-win-cons',
  'artifact-mastery',
  'planeswalker-oath',
  'draft-specialist',
  'white-legion'
);

-- ---------------------------------------------------------------------------
-- 2. Insert all 14 locked Milestone Definitions
-- ---------------------------------------------------------------------------
INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES
  ('welcome-v2',          'Welcome',             'e:fdn t:angel',                      'trophy-star',       0, 14, true,  true),
  ('alt-win-cons-v1',     'Alt Win Cons',        'o:"you win the game"',               'crown',          1500, 14, false, true),
  ('red-deck-wins-v2',    'Red Deck Wins',       '!"Lightning Bolt" game:paper',       'fire-flame-curved',1000, 7, false, true),
  ('blood-pact-v1',       'Blood Pact',          '!"Necropotence" game:paper',         'skull',          1250,  7, false, true),
  ('stack-and-tempo-v1',  'Stack & Tempo',       '!"Counterspell" game:paper',         'hourglass-half', 1250,  7, false, true),
  ('white-legion-v1',     'White Legion',        '!"Swords to Plowshares" game:paper', 'sun',            1000,  7, false, true),
  ('force-of-nature-v1',  'Force of Nature',     '!"Craterhoof Behemoth" game:paper',  'trees',          1000,  7, false, true),
  ('metalcraft-v1',       'Metalcraft',          '!"Mox Opal" game:paper',             'gears',          1500,  7, false, true),
  ('planeswalker-oath-v1','Oath of the Walkers', '!"Jace, the Mind Sculptor" game:paper','hat-wizard',   1250, 10, false, true),
  ('draft-specialist-v1', 'Draft Specialist',    'e:fdn t:dragon',                     'dice-d20',       1500, 14, false, true),
  ('storm-count-v1',      'Storm Count',         '!"Tendrils of Agony" game:paper',    'bolt-lightning', 1500,  4, false, true),
  ('compleation-v1',      'Compleation',         '!"Blightsteel Colossus" game:paper', 'skull-crossbones',1000, 3, false, true),
  ('millstone-v1',        'Millstone',           '!"Glimpse the Unthinkable" game:paper','tornado',      1000,  7, false, true),
  ('commander-damage-v1', '21 Lethal',           '!"Sword of Feast and Famine" game:paper','swords',     1000,  7, false, true)
ON CONFLICT (key) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 3. Insert all locked sequential steps for all 14 milestones
-- ---------------------------------------------------------------------------
WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 1. Welcome (welcome-v2): 14d · 0 buy-in · 8 steps · 10,000 total
    ('welcome-v2', 0, 'Play 15 lands',                                'native:land-play',                   NULL, 15,  500, 'mountain'),
    ('welcome-v2', 1, 'Cast 30 spells',                               'native:cast-any',                    NULL, 30,  750, 'sparkles'),
    ('welcome-v2', 2, 'Draw 50 cards',                                'native:card-drawn',                  NULL, 50, 1000, 'cards'),
    ('welcome-v2', 3, 'Deal 80 combat damage',                        'native:combat-damage',               NULL, 80, 1150, 'swords'),
    ('welcome-v2', 4, 'Destroy or exile 15 opponent permanents',      'native:remove-opponent-permanent',   NULL, 15, 1300, 'skull'),
    ('welcome-v2', 5, 'Cast 5 spells on an opponent''s turn',         'native:cast-opponent-turn',          NULL,  5, 1500, 'moon'),
    ('welcome-v2', 6, 'Deal 15+ damage in a single turn',             'native:damage-15-single-turn',       NULL,  1, 1600, 'fire'),
    ('welcome-v2', 7, 'Win 3 games',                                  'native:win-nonconcede',              NULL,  3, 2200, 'trophy-star'),

    -- 2. Alt Win Cons (alt-win-cons-v1): 14d · 1,500 buy-in · 33 steps · 70,000 total
    ('alt-win-cons-v1',  0, 'Win the game with Thassa''s Oracle',                  'native:win-by-card:thassas-oracle',                  'Thassa''s Oracle',                  1,   400, 'crown'),
    ('alt-win-cons-v1',  1, 'Win the game with Laboratory Maniac',                 'native:win-by-card:laboratory-maniac',               'Laboratory Maniac',                 1,   450, 'crown'),
    ('alt-win-cons-v1',  2, 'Win the game with Jace, Wielder of Mysteries',        'native:win-by-card:jace-wielder-of-mysteries',       'Jace, Wielder of Mysteries',        1,   500, 'crown'),
    ('alt-win-cons-v1',  3, 'Win the game with Approach of the Second Sun',        'native:win-by-card:approach-of-the-second-sun',       'Approach of the Second Sun',        1,   550, 'crown'),
    ('alt-win-cons-v1',  4, 'Win the game with Felidar Sovereign',                 'native:win-by-card:felidar-sovereign',               'Felidar Sovereign',                 1,   600, 'crown'),
    ('alt-win-cons-v1',  5, 'Win the game with Test of Endurance',                 'native:win-by-card:test-of-endurance',               'Test of Endurance',                 1,   650, 'crown'),
    ('alt-win-cons-v1',  6, 'Win the game with Simic Ascendancy',                  'native:win-by-card:simic-ascendancy',                'Simic Ascendancy',                  1,   700, 'crown'),
    ('alt-win-cons-v1',  7, 'Win the game with Revel in Riches',                   'native:win-by-card:revel-in-riches',                 'Revel in Riches',                   1,   750, 'crown'),
    ('alt-win-cons-v1',  8, 'Win the game with Mechanized Production',             'native:win-by-card:mechanized-production',           'Mechanized Production',             1,   800, 'crown'),
    ('alt-win-cons-v1',  9, 'Win the game with Maze''s End',                       'native:win-by-card:mazes-end',                       'Maze''s End',                       1,   850, 'crown'),
    ('alt-win-cons-v1', 10, 'Win the game with Hellkite Tyrant',                   'native:win-by-card:hellkite-tyrant',                 'Hellkite Tyrant',                   1,   900, 'crown'),
    ('alt-win-cons-v1', 11, 'Win the game with Halo Fountain',                     'native:win-by-card:halo-fountain',                   'Halo Fountain',                     1,   950, 'crown'),
    ('alt-win-cons-v1', 12, 'Win the game with Biovisionary',                      'native:win-by-card:biovisionary',                    'Biovisionary',                      1,  1000, 'crown'),
    ('alt-win-cons-v1', 13, 'Win the game with Triskaidekaphile',                  'native:win-by-card:triskaidekaphile',                'Triskaidekaphile',                  1,  1100, 'crown'),
    ('alt-win-cons-v1', 14, 'Win the game with Twenty-Toed Toad',                  'native:win-by-card:twenty-toed-toad',                'Twenty-Toed Toad',                  1,  1200, 'crown'),
    ('alt-win-cons-v1', 15, 'Win the game with Epic Struggle',                     'native:win-by-card:epic-struggle',                   'Epic Struggle',                     1,  1300, 'crown'),
    ('alt-win-cons-v1', 16, 'Win the game with Mortal Combat',                     'native:win-by-card:mortal-combat',                   'Mortal Combat',                     1,  1400, 'crown'),
    ('alt-win-cons-v1', 17, 'Win the game with Liliana''s Contract',               'native:win-by-card:lilianas-contract',               'Liliana''s Contract',               1,  1500, 'crown'),
    ('alt-win-cons-v1', 18, 'Win the game with Mayael''s Aria',                    'native:win-by-card:mayaels-aria',                    'Mayael''s Aria',                    1,  1600, 'crown'),
    ('alt-win-cons-v1', 19, 'Win the game with Helix Pinnacle',                    'native:win-by-card:helix-pinnacle',                  'Helix Pinnacle',                    1,  1750, 'crown'),
    ('alt-win-cons-v1', 20, 'Win the game with Darksteel Reactor',                 'native:win-by-card:darksteel-reactor',               'Darksteel Reactor',                 1,  1900, 'crown'),
    ('alt-win-cons-v1', 21, 'Win the game with Fblthp, Impossibly Lost',           'native:win-by-card:fblthp-impossibly-lost',          'Fblthp, Impossibly Lost',           1,  2000, 'crown'),
    ('alt-win-cons-v1', 22, 'Win the game with Call the Spirit Dragons',           'native:win-by-card:call-the-spirit-dragons',         'Call the Spirit Dragons',           1,  2200, 'crown'),
    ('alt-win-cons-v1', 23, 'Win the game with Coalition Victory',                 'native:win-by-card:coalition-victory',               'Coalition Victory',                 1,  2400, 'crown'),
    ('alt-win-cons-v1', 24, 'Win the game with Central Elevator // Promising Stairs','native:win-by-card:central-elevator-promising-stairs','Central Elevator // Promising Stairs',1, 2600, 'crown'),
    ('alt-win-cons-v1', 25, 'Win the game with Chance Encounter',                  'native:win-by-card:chance-encounter',                'Chance Encounter',                  1,  2800, 'crown'),
    ('alt-win-cons-v1', 26, 'Win the game with Azor''s Elocutors',                 'native:win-by-card:azors-elocutors',                 'Azor''s Elocutors',                 1,  3000, 'crown'),
    ('alt-win-cons-v1', 27, 'Win the game with Happily Ever After',                'native:win-by-card:happily-ever-after',              'Happily Ever After',                1,  3400, 'crown'),
    ('alt-win-cons-v1', 28, 'Win the game with Battle of Wits',                    'native:win-by-card:battle-of-wits',                  'Battle of Wits',                    1,  3750, 'crown'),
    ('alt-win-cons-v1', 29, 'Win the game with Celestial Convergence',             'native:win-by-card:celestial-convergence',           'Celestial Convergence',             1,  4500, 'crown'),
    ('alt-win-cons-v1', 30, 'Win the game with Near-Death Experience',             'native:win-by-card:near-death-experience',           'Near-Death Experience',             1,  5500, 'crown'),
    ('alt-win-cons-v1', 31, 'Win the game with Barren Glory',                      'native:win-by-card:barren-glory',                    'Barren Glory',                      1,  7000, 'crown'),
    ('alt-win-cons-v1', 32, 'Win the game with Hedron Alignment',                  'native:win-by-card:hedron-alignment',                'Hedron Alignment',                  1, 10000, 'trophy-star'),

    -- 3. Red Deck Wins (red-deck-wins-v2): 7d · 1,000 buy-in · 8 steps · 10,000 total
    ('red-deck-wins-v2', 0, 'Cast 40 Red spells',                                                'native:cast-color:r',                         NULL,             40,  400, 'fire'),
    ('red-deck-wins-v2', 1, 'Deal 150 combat damage',                                            'native:combat-damage',                        NULL,            150,  500, 'swords'),
    ('red-deck-wins-v2', 2, 'Deal 80 noncombat damage',                                          'native:noncombat-damage',                     NULL,             80,  600, 'fire-flame-curved'),
    ('red-deck-wins-v2', 3, 'Cast Lightning Bolt 12 times',                                      'native:cast-card:lightning-bolt',             'Lightning Bolt', 12,  800, 'bolt-lightning'),
    ('red-deck-wins-v2', 4, 'Drop an opponent to 0 life with 0 cards in hand',                   'native:win-zero-life-hellbent',               NULL,              1, 1000, 'hand-sparkles'),
    ('red-deck-wins-v2', 5, 'Drop an opponent to 0 life with Blood Moon or lethal Price of Progress','native:win-blood-moon-or-price-of-progress',NULL,              1, 1400, 'moon'),
    ('red-deck-wins-v2', 6, 'Drop an opponent to 0 life on turn 3 or earlier',                   'native:win-zero-life-turn-3',                 NULL,              1, 2000, 'bolt'),
    ('red-deck-wins-v2', 7, 'Deal 40+ damage on turn 2',                                         'native:damage-40-on-turn-2',                  NULL,              1, 3300, 'explosion'),

    -- 4. Blood Pact (blood-pact-v1): 7d · 1,250 buy-in · 8 steps · 11,000 total
    ('blood-pact-v1', 0, 'Cast 45 Black spells',                                       'native:cast-color:b',                         NULL, 45,  400, 'book-skull'),
    ('blood-pact-v1', 1, 'Pay 60 life to spells or abilities',                         'native:life-paid',                            NULL, 60,  550, 'droplet'),
    ('blood-pact-v1', 2, 'Make opponents discard 25 cards',                            'native:discard-opponent',                     NULL, 25,  700, 'cards-blank'),
    ('blood-pact-v1', 3, 'Cast Dark Ritual or Thoughtseize 10 times',                  'native:cast-dark-ritual-or-thoughtseize',     NULL, 10,  900, 'skull'),
    ('blood-pact-v1', 4, 'Reanimate 12 creatures from graveyards',                     'native:reanimate-creature',                   NULL, 12, 1150, 'tombstone'),
    ('blood-pact-v1', 5, 'Sacrifice 30 of your own permanents',                        'native:sacrifice',                            NULL, 30, 1400, 'fire-flame-curved'),
    ('blood-pact-v1', 6, 'Drop an opponent to 0 life while at 5 life or less',         'native:win-zero-life-at-5-or-less',           NULL,  1, 2200, 'heart-pulse'),
    ('blood-pact-v1', 7, 'Pay 15+ life in one turn and drop an opponent to 0 that turn','native:win-zero-life-paid-15-same-turn',     NULL,  1, 3700, 'crown'),

    -- 5. Stack & Tempo (stack-and-tempo-v1): 7d · 1,250 buy-in · 8 steps · 11,000 total
    ('stack-and-tempo-v1', 0, 'Cast 45 Blue spells',                                         'native:cast-color:u',             NULL, 45,  400, 'bolt-lightning'),
    ('stack-and-tempo-v1', 1, 'Draw 80 cards',                                               'native:card-drawn',               NULL, 80,  500, 'cards'),
    ('stack-and-tempo-v1', 2, 'Cast 30 spells on an opponent''s turn',                       'native:cast-opponent-turn',       NULL, 30,  650, 'moon'),
    ('stack-and-tempo-v1', 3, 'Cast Counterspell, Brainstorm, or Force of Will 12 times',    'native:cast-blue-staple',         NULL, 12,  850, 'scroll'),
    ('stack-and-tempo-v1', 4, 'Counter 15 opponent spells',                                  'native:spell-countered',          NULL, 15, 1100, 'ban'),
    ('stack-and-tempo-v1', 5, 'Take 3 extra turns',                                          'native:extra-turn-taken',         NULL,  3, 1500, 'hourglass-half'),
    ('stack-and-tempo-v1', 6, 'Win with 7+ cards in hand',                                   'native:win-nonconcede-full-grip', NULL,  1, 2200, 'book-sparkles'),
    ('stack-and-tempo-v1', 7, 'Win without casting a spell on your own turn',                'native:win-nonconcede-draw-go',   NULL,  1, 3800, 'trophy'),

    -- 6. White Legion (white-legion-v1): 7d · 1,000 buy-in · 8 steps · 10,500 total
    ('white-legion-v1', 0, 'Cast 45 White spells',                                            'native:cast-color:w',                     NULL, 45,  400, 'sun'),
    ('white-legion-v1', 1, 'Exile 15 opponent permanents',                                    'native:permanent-exiled',                 NULL, 15,  500, 'ban'),
    ('white-legion-v1', 2, 'Create 35 creature tokens',                                       'native:token-created',                    NULL, 35,  650, 'dove'),
    ('white-legion-v1', 3, 'Cast Swords to Plowshares, Path to Exile, or Wrath of God 10 times','native:cast-white-staple',               NULL, 10,  850, 'swords'),
    ('white-legion-v1', 4, 'Sweep 4+ creatures with a single spell 3 times',                  'native:board-wipe-4-plus',                NULL,  3, 1150, 'shield-halved'),
    ('white-legion-v1', 5, 'Attack with 10+ creatures in a single combat',                    'native:attack-10-plus-creatures',         NULL,  1, 1550, 'flag-checkered'),
    ('white-legion-v1', 6, 'Drop an opponent to 0 life at double starting life',              'native:win-zero-life-double-starting-life',NULL, 1, 2200, 'ankh'),
    ('white-legion-v1', 7, 'Drop an opponent to 0 life untouched below starting life',        'native:win-zero-life-untouched',          NULL,  1, 3200, 'trophy'),

    -- 7. Force of Nature (force-of-nature-v1): 7d · 1,000 buy-in · 8 steps · 10,500 total
    ('force-of-nature-v1', 0, 'Cast 45 Green spells',                                         'native:cast-color:g',                     NULL, 45,  400, 'seedling'),
    ('force-of-nature-v1', 1, 'Add 40 mana from creatures',                                   'native:mana-from-creature',               NULL, 40,  500, 'paw'),
    ('force-of-nature-v1', 2, 'Put 2+ lands onto the battlefield in one turn 8 times',        'native:multi-land-turn',                  NULL,  8,  650, 'mountain'),
    ('force-of-nature-v1', 3, 'Cast Llanowar Elves, Birds of Paradise, or Craterhoof 10 times','native:cast-green-staple',               NULL, 10,  850, 'trees'),
    ('force-of-nature-v1', 4, 'Cast 10 creatures with power 6 or greater',                    'native:cast-power-6-plus',                NULL, 10, 1150, 'claw-marks'),
    ('force-of-nature-v1', 5, 'Deal 20+ combat damage with one creature in a combat',         'native:single-creature-combat-20',        NULL,  1, 1550, 'burst'),
    ('force-of-nature-v1', 6, 'Drop an opponent to 0 life with 10+ lands in play',            'native:win-zero-life-10-lands',           NULL,  1, 2200, 'tree'),
    ('force-of-nature-v1', 7, 'Deal 50+ combat damage in a single combat',                    'native:combat-damage-50-single-combat',   NULL,  1, 3200, 'trophy-star'),

    -- 8. Metalcraft (metalcraft-v1): 7d · 1,500 buy-in · 8 steps · 13,000 total
    ('metalcraft-v1', 0, 'Add 80 mana from artifacts',                                        'native:mana-from-artifact',               NULL, 80,  400, 'bolt'),
    ('metalcraft-v1', 1, 'Cast 25 zero-mana artifacts',                                       'native:cast-artifact-mv-0',               NULL, 25,  550, 'gear'),
    ('metalcraft-v1', 2, 'Cast Sol Ring, Mox Opal, or Sensei''s Divining Top 15 times',       'native:cast-artifact-staple',             NULL, 15,  750, 'ring'),
    ('metalcraft-v1', 3, 'Add 6+ mana from artifacts on turn 1',                              'native:artifact-mana-6-on-turn-1',        NULL,  1, 1050, 'bolt-lightning'),
    ('metalcraft-v1', 4, 'Cast 10+ artifact spells in a single turn',                         'native:cast-10-artifacts-single-turn',    NULL,  1, 1500, 'gears'),
    ('metalcraft-v1', 5, 'Control 25+ artifacts at the same time',                            'native:control-25-artifacts',             NULL,  1, 2000, 'cubes'),
    ('metalcraft-v1', 6, 'Drop an opponent to 0 life casting only colorless spells (8+)',     'native:win-zero-life-colorless-only',     NULL,  1, 2750, 'hammer'),
    ('metalcraft-v1', 7, 'Deal 50+ damage from artifact sources in one turn',                 'native:artifact-source-damage-50-single-turn',NULL,1,4000, 'explosion'),

    -- 9. Oath of the Walkers (planeswalker-oath-v1): 10d · 1,250 buy-in · 8 steps · 12,000 total
    ('planeswalker-oath-v1', 0, 'Cast 12 Planeswalkers',                                      'native:cast-type:planeswalker',           NULL, 12,  450, 'staff'),
    ('planeswalker-oath-v1', 1, 'Activate 40 loyalty abilities',                              'native:loyalty-activated',                NULL, 40,  600, 'wand-magic-sparkles'),
    ('planeswalker-oath-v1', 2, 'Control 3+ Planeswalkers at once',                           'native:control-3-planeswalkers',          NULL,  1,  800, 'hat-wizard'),
    ('planeswalker-oath-v1', 3, 'Cast Jace, Liliana of the Veil, or Teferi 6 times',          'native:cast-walker-staple',               NULL,  6, 1000, 'crystal-ball'),
    ('planeswalker-oath-v1', 4, 'Activate 5+ loyalty abilities in one turn',                  'native:loyalty-5-single-turn',            NULL,  1, 1400, 'sparkles'),
    ('planeswalker-oath-v1', 5, 'Activate a -6 or deeper loyalty ability 3 times',            'native:loyalty-ultimate-6-plus',          NULL,  3, 1850, 'explosion'),
    ('planeswalker-oath-v1', 6, 'Earn 2+ emblems in a single game',                           'native:emblems-2-single-game',            NULL,  1, 2400, 'medal'),
    ('planeswalker-oath-v1', 7, 'Win with 5+ Planeswalkers in play',                          'native:win-nonconcede-5-planeswalkers',   NULL,  1, 3500, 'trophy-star'),

    -- 10. Draft Specialist (draft-specialist-v1): 14d · 1,500 buy-in · 7 steps · 15,000 total
    ('draft-specialist-v1', 0, 'Cast 30 creatures in Limited',                                'native:limited:cast-type:creature',                NULL, 30,  600, 'box-open'),
    ('draft-specialist-v1', 1, 'Cast 12 spells during combat in Limited',                     'native:limited:cast-in-combat',                    NULL, 12,  900, 'swords'),
    ('draft-specialist-v1', 2, 'Destroy or exile 20 creatures in Limited',                    'native:limited:remove-opponent-creature',          NULL, 20, 1250, 'skull'),
    ('draft-specialist-v1', 3, 'Win a Limited game at 5 life or less',                        'native:limited:win-nonconcede-at-5-or-less',       NULL,  1, 1750, 'heart-pulse'),
    ('draft-specialist-v1', 4, 'Win a Limited game after casting a 6+ mana spell',            'native:limited:win-nonconcede-cast-mv-6-plus',     NULL,  1, 2250, 'dragon'),
    ('draft-specialist-v1', 5, 'Win a Limited game casting 3+ colors',                        'native:limited:win-nonconcede-3-colors',           NULL,  1, 3250, 'gem'),
    ('draft-specialist-v1', 6, 'Trophy a Draft (finish undefeated)',                          'native:limited:draft-trophy',                      NULL,  1, 5000, 'trophy-star'),

    -- 11. Storm Count (storm-count-v1): 4d · 1,500 buy-in · 7 steps · 12,000 total
    ('storm-count-v1', 0, 'Cast 35 instant or sorcery spells',                                'native:cast-instant-sorcery',              NULL, 35,  400, 'wand-sparkles'),
    ('storm-count-v1', 1, 'Cast 5+ spells in one turn 4 times',                               'native:storm-5-turn',                      NULL,  4,  650, 'bolt'),
    ('storm-count-v1', 2, 'Cast Grapeshot, Tendrils of Agony, or Brain Freeze 8 times',       'native:cast-storm-staple',                 NULL,  8,  950, 'bolt-lightning'),
    ('storm-count-v1', 3, 'Cast 12+ spells in one turn 3 times',                              'native:storm-12-turn',                     NULL,  3, 1400, 'tornado'),
    ('storm-count-v1', 4, 'Cast 15+ spells in one turn and win that turn',                    'native:win-nonconcede-storm-15-same-turn', NULL,  1, 2100, 'fire-flame-curved'),
    ('storm-count-v1', 5, 'Cast 25+ spells in a single turn',                                 'native:storm-25-turn',                     NULL,  1, 2700, 'explosion'),
    ('storm-count-v1', 6, 'Win on turn 2 or earlier after casting 10+ spells that turn',      'native:win-nonconcede-storm-10-turn-2',    NULL,  1, 3800, 'crown'),

    -- 12. Compleation (compleation-v1): 3d · 1,000 buy-in · 7 steps · 10,000 total
    ('compleation-v1', 0, 'Give opponents 25 poison counters',                                'native:poison-given',               NULL, 25,  350, 'droplet'),
    ('compleation-v1', 1, 'Win 2 games by poison',                                            'native:win-poison',                 NULL,  2,  550, 'skull-crossbones'),
    ('compleation-v1', 2, 'Cast Glistener Elf, Blighted Agent, or Prologue to Phyresis 8 times','native:cast-poison-staple',         NULL,  8,  800, 'skull'),
    ('compleation-v1', 3, 'Give an opponent 10+ poison counters in one turn 3 times',         'native:poison-10-single-turn',      NULL,  3, 1200, 'bolt'),
    ('compleation-v1', 4, 'Win by poison with 0 combat damage',                               'native:win-poison-zero-combat',     NULL,  1, 1800, 'wand-magic-sparkles'),
    ('compleation-v1', 5, 'Give an opponent 20+ poison counters in one turn',                 'native:poison-20-single-turn',      NULL,  1, 2100, 'explosion'),
    ('compleation-v1', 6, 'Win by poison on turn 2 or earlier',                               'native:win-poison-turn-2',          NULL,  1, 3200, 'crown'),

    -- 13. Millstone (millstone-v1): 7d · 1,000 buy-in · 7 steps · 11,000 total
    ('millstone-v1', 0, 'Mill 120 opponent cards',                                            'native:mill-opponent',              NULL, 120,  400, 'tornado'),
    ('millstone-v1', 1, 'Cast Glimpse, Archive Trap, or Maddening Cacophony 8 times',         'native:cast-mill-staple',           NULL,   8,  550, 'cards-blank'),
    ('millstone-v1', 2, 'Mill 20+ opponent cards in one turn 3 times',                        'native:mill-20-single-turn',        NULL,   3,  850, 'wind'),
    ('millstone-v1', 3, 'Deck out 3 opponents',                                               'native:win-deck-out',               NULL,   3, 1250, 'ghost'),
    ('millstone-v1', 4, 'Deck out an opponent with 0 combat damage',                          'native:win-deck-out-zero-combat',   NULL,   1, 1750, 'hand-sparkles'),
    ('millstone-v1', 5, 'Mill 50+ opponent cards in one turn',                                'native:mill-50-single-turn',        NULL,   1, 2400, 'explosion'),
    ('millstone-v1', 6, 'Deck out an opponent on turn 3 or earlier',                          'native:win-deck-out-turn-3',        NULL,   1, 3800, 'crown'),

    -- 14. 21 Lethal (commander-damage-v1): 7d · 1,000 buy-in · 7 steps · 11,000 total
    ('commander-damage-v1', 0, 'Cast your Commander 10 times',                                'native:cast-commander',                     NULL, 10,  400, 'crown'),
    ('commander-damage-v1', 1, 'Deal 40 commander combat damage',                             'native:commander-combat-damage',            NULL, 40,  550, 'swords'),
    ('commander-damage-v1', 2, 'Cast Sol Ring, Arcane Signet, or Lightning Greaves 8 times',  'native:cast-commander-staple',              NULL,  8,  850, 'ring'),
    ('commander-damage-v1', 3, 'Eliminate an opponent with commander damage',                 'native:win-commander-damage',               NULL,  1, 1250, 'skull'),
    ('commander-damage-v1', 4, 'Deal 21+ commander damage in a single combat',                'native:commander-damage-21-single-combat',  NULL,  1, 1850, 'burst'),
    ('commander-damage-v1', 5, 'Eliminate an opponent with commander damage on turn 4 or earlier','native:win-commander-damage-turn-4',      NULL,  1, 2500, 'bolt'),
    ('commander-damage-v1', 6, 'Deal 40+ commander combat damage in one turn',                'native:commander-damage-40-single-turn',    NULL,  1, 3600, 'trophy-star')
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key
)
SELECT d.id, s.step_index, s.objective_text, s.fact_kind, s.fact_subject, s.target, s.reward_coins, s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 4. Harden starter dedup so existing players who had legacy `welcome` do not
--    get double-assigned `welcome-v2`, while new players receive `welcome-v2`.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.ensure_account_milestones(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  today text := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  starter_def app.milestone_definition;
  has_starter boolean;
  existing_offers integer;
  slot_idx integer := 0;
  cand record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN;
  END IF;

  -- 1. Expire any active milestones past their deadline.
  UPDATE app.account_milestone
  SET status = 'expired',
      ended_at = clock_timestamp()
  WHERE account_id = p_actor
    AND status = 'active'
    AND expires_at <= clock_timestamp();

  -- 2. Auto-assign the active starter milestone once per account (never twice across revisions).
  SELECT * INTO starter_def
  FROM app.milestone_definition
  WHERE is_starter = true AND active = true
  ORDER BY created_at DESC
  LIMIT 1;

  IF starter_def.id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1
      FROM app.account_milestone am
      JOIN app.milestone_definition md ON md.id = am.milestone_definition_id
      WHERE am.account_id = p_actor
        AND md.is_starter = true
    ) INTO has_starter;

    IF NOT has_starter THEN
      INSERT INTO app.account_milestone (
        account_id, milestone_definition_id, source_day, status,
        current_step_index, current_step_progress, started_at, expires_at
      )
      VALUES (
        p_actor,
        starter_def.id,
        today,
        'active',
        0,
        0,
        clock_timestamp(),
        clock_timestamp() + make_interval(days => starter_def.duration_days)
      );
    END IF;
  END IF;

  -- 3. Ensure today's 3 daily offers are rolled once per UTC day.
  SELECT count(*) INTO existing_offers
  FROM app.account_milestone_daily_offer
  WHERE account_id = p_actor AND utc_day = today;

  IF existing_offers < 3 THEN
    slot_idx := existing_offers;
    FOR cand IN
      SELECT d.id
      FROM app.milestone_definition d
      WHERE d.active = true
        AND d.is_starter = false
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone am
          WHERE am.account_id = p_actor
            AND am.milestone_definition_id = d.id
            AND am.status = 'active'
        )
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone_daily_offer o
          WHERE o.account_id = p_actor
            AND o.utc_day = today
            AND o.milestone_definition_id = d.id
        )
      ORDER BY md5(p_actor::text || ':' || today || ':' || d.key)
      LIMIT (3 - existing_offers)
    LOOP
      INSERT INTO app.account_milestone_daily_offer (
        account_id, utc_day, slot_index, milestone_definition_id
      )
      VALUES (p_actor, today, slot_idx, cand.id)
      ON CONFLICT DO NOTHING;
      slot_idx := slot_idx + 1;
    END LOOP;
  END IF;
END $$;

-- ---------------------------------------------------------------------------
-- 5. Mirror `native:<suffix>` facts into `native:limited:<suffix>` for
--    Limited / Draft event matches in `consume_milestone_game_activity`.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.consume_milestone_game_activity(
  p_game uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  source_game app.game;
  source_match app.match;
  cursor_row app.activity_consumer_cursor;
  event_row app.game_event;
  fact app.game_activity_fact;
  outcome app.game_result;
  seat_row record;
  actors uuid[];
  is_limited_event boolean := false;
  processed integer := 0;
  rewarded integer := 0;
  next_sequence numeric;
BEGIN
  IF p_game IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 1000 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'bounded game activity batch required';
  END IF;

  SELECT * INTO source_game FROM app.game WHERE id = p_game;
  IF source_game.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'game activity source missing';
  END IF;

  SELECT array_agg(account_id ORDER BY account_id) INTO actors
  FROM app.match_seat
  WHERE match_id = source_game.match_id AND controller_kind = 'human';

  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;

  INSERT INTO app.activity_consumer_cursor (consumer_key, game_id, last_sequence, revision, initialized)
  VALUES ('milestones-v1', p_game, 0, 0, false)
  ON CONFLICT (consumer_key, game_id) DO NOTHING;

  SELECT * INTO STRICT cursor_row
  FROM app.activity_consumer_cursor
  WHERE consumer_key = 'milestones-v1' AND game_id = p_game
  FOR NO KEY UPDATE;

  SELECT * INTO STRICT source_game FROM app.game WHERE id = p_game FOR SHARE;
  SELECT * INTO STRICT source_match FROM app.match WHERE id = source_game.match_id FOR SHARE;
  is_limited_event := (source_match.event_id IS NOT NULL);

  -- Only all-human Collection Play games qualify for League Milestones.
  IF source_match.mode = 'collection'
     AND NOT EXISTS (
       SELECT 1 FROM app.match_seat ai
       WHERE ai.match_id = source_match.id AND ai.controller_kind <> 'human'
     ) THEN
    FOR event_row IN
      SELECT * FROM app.game_event
      WHERE game_id = p_game
        AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence)
      ORDER BY sequence
      LIMIT p_limit
    LOOP
      FOR fact IN
        SELECT * FROM app.game_activity_fact
        WHERE source_event_id = event_row.id
        ORDER BY account_id, kind, fact_revision, id
      LOOP
        IF NOT EXISTS (
          SELECT 1 FROM app.account
          WHERE id = fact.account_id AND state IN ('active', 'deletion_pending')
        ) THEN
          CONTINUE;
        END IF;

        PERFORM app.ensure_account_milestones(fact.account_id);
        rewarded := rewarded + app.apply_milestone_fact(
          fact.account_id,
          fact.kind,
          fact.value::integer,
          event_row.accepted_at,
          fact.id
        );

        IF is_limited_event AND fact.kind LIKE 'native:%' AND fact.kind NOT LIKE 'native:limited:%' THEN
          rewarded := rewarded + app.apply_milestone_fact(
            fact.account_id,
            'native:limited:' || substr(fact.kind, 8),
            fact.value::integer,
            event_row.accepted_at,
            fact.id
          );
        END IF;
      END LOOP;

      SELECT * INTO outcome
      FROM app.game_result
      WHERE source_event_id = event_row.id
      LIMIT 1;

      IF outcome.game_id IS NOT NULL THEN
        FOR seat_row IN
          SELECT ms.account_id, ms.id AS seat_id
          FROM app.match_seat ms
          WHERE ms.match_id = source_match.id
            AND ms.controller_kind = 'human'
            AND ms.account_id IS NOT NULL
        LOOP
          PERFORM app.ensure_account_milestones(seat_row.account_id);
          rewarded := rewarded + app.apply_milestone_fact(
            seat_row.account_id,
            'native:match-played',
            1,
            event_row.accepted_at,
            NULL
          );
          IF outcome.winner_seat_id IS NOT NULL AND outcome.winner_seat_id = seat_row.seat_id THEN
            rewarded := rewarded + app.apply_milestone_fact(
              seat_row.account_id,
              'native:match-won',
              1,
              event_row.accepted_at,
              NULL
            );
          END IF;
        END LOOP;
      END IF;

      processed := processed + 1;
      next_sequence := event_row.sequence;
    END LOOP;
  ELSE
    SELECT max(sequence), count(*)::integer INTO next_sequence, processed
    FROM app.game_event
    WHERE game_id = p_game
      AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence);
  END IF;

  IF processed > 0 AND next_sequence IS NOT NULL THEN
    UPDATE app.activity_consumer_cursor
    SET initialized = true,
        last_sequence = next_sequence,
        revision = revision + 1
    WHERE id = cursor_row.id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'resourceId', cursor_row.id,
      'events', processed::text,
      'rewards', rewarded::text
    )
  );
END $$;

COMMIT;
