-- Lock Wave 2 Archetype League Milestones (#15 through #29):
--   Landfall, Graveyard Shift, Enchantress, High Roller, Token Swarm,
--   Aristocrats, Kindred, Eldrazi, Counter Surge, Flicker, Immortal,
--   Domain, Hammer Time, Grand Larceny, and Lockdown.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES
  ('landfall-v1',        'Landfall',        '!"Primeval Titan" game:paper',        'mountain-sun',        1250,  7, false, true),
  ('graveyard-shift-v1', 'Graveyard Shift', '!"Entomb" game:paper',                'tombstone',           1250,  7, false, true),
  ('enchantress-v1',     'Enchantress',     '!"Argothian Enchantress" game:paper', 'sparkles',            1250, 10, false, true),
  ('high-roller-v1',     'High Roller',     '!"Krark''s Thumb" game:paper',        'dice-d20',            1000,  7, false, true),
  ('token-swarm-v1',     'Token Swarm',     '!"Doubling Season" game:paper',       'layer-group',         1250,  7, false, true),
  ('aristocrats-v1',     'Aristocrats',     '!"Blood Artist" game:paper',          'skull-crossbones',    1250,  7, false, true),
  ('kindred-v1',         'Kindred',         '!"Cavern of Souls" game:paper',       'paw',                 1000,  7, false, true),
  ('eldrazi-v1',         'Eldrazi',         '!"Emrakul, the Aeons Torn" game:paper','meteor',            1250,  7, false, true),
  ('counters-v1',        'Counter Surge',   '!"The Ozolith" game:paper',           'gem',                 1250,  7, false, true),
  ('blink-v1',           'Flicker',         '!"Ephemerate" game:paper',            'wand-magic-sparkles', 1250,  7, false, true),
  ('lifegain-v1',        'Immortal',        '!"Beacon of Immortality" game:paper', 'heart',               1250, 10, false, true),
  ('five-color-v1',      'Domain',          '!"Progenitus" game:paper',            'sun',                 1250,  7, false, true),
  ('hammer-time-v1',     'Hammer Time',     '!"Colossus Hammer" game:paper',       'hammer-war',          1000,  5, false, true),
  ('grand-larceny-v1',   'Grand Larceny',   '!"Bribery" game:paper',               'mask',                1250,  7, false, true),
  ('lockdown-v1',        'Lockdown',        '!"Smokestack" game:paper',            'ban',                 1500, 10, false, true)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 15. Landfall (landfall-v1): 7d · 1,250 buy-in · 8 steps · 12,000 total
    ('landfall-v1', 0, 'Play 25 nonbasic lands',                                          'native:nonbasic-land-play',             NULL, 25,  400, 'mountain'),
    ('landfall-v1', 1, 'Put 2+ lands onto the battlefield in one turn 6 times',           'native:multi-land-turn',                NULL,  6,  550, 'mountain-sun'),
    ('landfall-v1', 2, 'Cast Exploration, Crop Rotation, or Primeval Titan 8 times',      'native:cast-lands-staple',              NULL,  8,  800, 'seedling'),
    ('landfall-v1', 3, 'Play 10 lands from your graveyard',                               'native:land-from-graveyard',            NULL, 10, 1150, 'tombstone'),
    ('landfall-v1', 4, 'Destroy 10 opponent lands',                                       'native:destroy-opponent-land',          NULL, 10, 1500, 'explosion'),
    ('landfall-v1', 5, 'Put 6+ lands onto the battlefield in one turn',                   'native:lands-6-single-turn',            NULL,  1, 2000, 'trees'),
    ('landfall-v1', 6, 'Control 15+ differently named lands at once',                     'native:control-15-distinct-lands',      NULL,  1, 2400, 'tree'),
    ('landfall-v1', 7, 'Put 8+ lands onto the battlefield in one turn and win that turn', 'native:win-nonconcede-lands-8-same-turn',NULL, 1, 3200, 'trophy-star'),

    -- 16. Graveyard Shift (graveyard-shift-v1): 7d · 1,250 buy-in · 8 steps · 12,000 total
    ('graveyard-shift-v1', 0, 'Mill 60 of your own cards',                                'native:self-mill',                         NULL, 60,  400, 'tornado'),
    ('graveyard-shift-v1', 1, 'Cast 12 spells from your graveyard',                       'native:cast-from-graveyard',               NULL, 12,  550, 'book-skull'),
    ('graveyard-shift-v1', 2, 'Cast Entomb, Faithless Looting, or Reanimate 10 times',    'native:cast-graveyard-staple',             NULL, 10,  800, 'skull'),
    ('graveyard-shift-v1', 3, 'Return 12 creatures from graveyards to play',              'native:reanimate-creature',                NULL, 12, 1150, 'tombstone'),
    ('graveyard-shift-v1', 4, 'Have 25+ cards in your graveyard at once',                 'native:graveyard-25-cards',                NULL,  1, 1500, 'cards-blank'),
    ('graveyard-shift-v1', 5, 'Return 3+ creatures from your graveyard in one turn',      'native:reanimate-3-single-turn',           NULL,  1, 2000, 'ghost'),
    ('graveyard-shift-v1', 6, 'Cast 5+ spells from your graveyard in one turn',           'native:cast-from-graveyard-5-single-turn', NULL,  1, 2400, 'fire-flame-curved'),
    ('graveyard-shift-v1', 7, 'Drop an opponent to 0 life with 30+ cards in your graveyard','native:win-zero-life-graveyard-30',        NULL,  1, 3200, 'crown'),

    -- 17. Enchantress (enchantress-v1): 10d · 1,250 buy-in · 8 steps · 12,500 total
    ('enchantress-v1', 0, 'Cast 30 enchantment spells',                                   'native:cast-type:enchantment',             NULL, 30,  400, 'sparkles'),
    ('enchantress-v1', 1, 'Cast 12 Aura or Saga spells',                                  'native:cast-aura-or-saga',                 NULL, 12,  550, 'scroll'),
    ('enchantress-v1', 2, 'Cast Enchantress''s Presence, Sythis, or Argothian Enchantress 8 times','native:cast-enchantress-staple',    NULL,  8,  850, 'book-sparkles'),
    ('enchantress-v1', 3, 'Complete 6 final Saga chapters',                               'native:saga-final-chapter',                NULL,  6, 1150, 'hat-wizard'),
    ('enchantress-v1', 4, 'Cast 6+ enchantment spells in one turn',                       'native:cast-6-enchantments-single-turn',   NULL,  1, 1550, 'wand-sparkles'),
    ('enchantress-v1', 5, 'Draw 12+ cards in one turn with 6+ enchantments in play',      'native:draw-12-with-6-enchantments',       NULL,  1, 2000, 'cards'),
    ('enchantress-v1', 6, 'Control 20+ enchantments at once',                             'native:control-20-enchantments',           NULL,  1, 2500, 'gem'),
    ('enchantress-v1', 7, 'Win having cast only enchantment spells (8+ spells)',          'native:win-nonconcede-enchantments-only',  NULL,  1, 3500, 'trophy-star'),

    -- 18. High Roller (high-roller-v1): 7d · 1,000 buy-in · 7 steps · 12,000 total
    ('high-roller-v1', 0, 'Flip 15 coins or roll 15 dice',                                'native:coin-or-die-rolled',                NULL, 15,  400, 'dice-d20'),
    ('high-roller-v1', 1, 'Win 10 coin flips',                                            'native:coin-flip-won',                     NULL, 10,  550, 'sparkles'),
    ('high-roller-v1', 2, 'Cast Krark''s Thumb, Yusri, or Ancient Copper Dragon 6 times', 'native:cast-high-roller-staple',           NULL,  6,  850, 'dragon'),
    ('high-roller-v1', 3, 'Roll a natural max result 5 times',                            'native:die-roll-max',                      NULL,  5, 1250, 'gem'),
    ('high-roller-v1', 4, 'Win 5 coin flips in a single turn',                            'native:coin-flips-won-5-single-turn',      NULL,  1, 1950, 'bolt'),
    ('high-roller-v1', 5, 'Flip 10+ coins or roll 10+ dice in one turn',                  'native:coin-or-die-10-single-turn',        NULL,  1, 2800, 'explosion'),
    ('high-roller-v1', 6, 'Win with 8+ won coin flips or 3+ natural max rolls',           'native:win-nonconcede-high-roller',        NULL,  1, 4200, 'crown'),

    -- 19. Token Swarm (token-swarm-v1): 7d · 1,250 buy-in · 8 steps · 12,500 total
    ('token-swarm-v1', 0, 'Create 30 tokens of any kind',                                 'native:token-created-any',                 NULL, 30,  400, 'layer-group'),
    ('token-swarm-v1', 1, 'Create 40 creature tokens',                                    'native:token-created',                     NULL, 40,  550, 'dove'),
    ('token-swarm-v1', 2, 'Cast Doubling Season, Parallel Lives, or Anointed Procession 6 times','native:cast-token-staple',            NULL,  6,  850, 'sparkles'),
    ('token-swarm-v1', 3, 'Create 10+ tokens in one turn 3 times',                        'native:tokens-10-single-turn',             NULL,  3, 1150, 'cubes'),
    ('token-swarm-v1', 4, 'Attack with 15+ creature tokens in one combat',                'native:attack-15-tokens',                  NULL,  1, 1550, 'swords'),
    ('token-swarm-v1', 5, 'Control 30+ tokens at once',                                   'native:control-30-tokens',                 NULL,  1, 2000, 'flag-checkered'),
    ('token-swarm-v1', 6, 'Create 25+ tokens in a single turn',                           'native:tokens-25-single-turn',             NULL,  1, 2500, 'burst'),
    ('token-swarm-v1', 7, 'Deal 40+ token combat damage in one combat and drop an opponent to 0','native:win-zero-life-token-combat-40',NULL,  1, 3500, 'trophy-star'),

    -- 20. Aristocrats (aristocrats-v1): 7d · 1,250 buy-in · 8 steps · 12,500 total
    ('aristocrats-v1', 0, 'Sacrifice 25 creatures',                                       'native:sacrifice-creature',                    NULL, 25,  400, 'skull'),
    ('aristocrats-v1', 1, 'Have 35 of your creatures die',                                'native:own-creature-died',                     NULL, 35,  550, 'tombstone'),
    ('aristocrats-v1', 2, 'Cast Blood Artist, Ashnod''s Altar, or Mayhem Devil 8 times',  'native:cast-aristocrats-staple',               NULL,  8,  850, 'droplet'),
    ('aristocrats-v1', 3, 'Sacrifice 6+ creatures in one turn 3 times',                   'native:sacrifice-6-creatures-single-turn',     NULL,  3, 1150, 'fire-flame-curved'),
    ('aristocrats-v1', 4, 'Cause 10+ noncombat opponent life loss in one turn 2 times',   'native:noncombat-life-loss-10-single-turn',    NULL,  2, 1550, 'skull-crossbones'),
    ('aristocrats-v1', 5, 'Sacrifice 12+ creatures in a single turn',                     'native:sacrifice-12-creatures-single-turn',    NULL,  1, 2000, 'explosion'),
    ('aristocrats-v1', 6, 'Drop an opponent to 0 life with 0 combat damage',              'native:win-zero-life-zero-combat',             NULL,  1, 2500, 'hand-sparkles'),
    ('aristocrats-v1', 7, 'Sacrifice 10+ creatures in one turn and drop an opponent to 0','native:win-zero-life-sac-10-same-turn',        NULL,  1, 3500, 'crown'),

    -- 21. Kindred (kindred-v1): 7d · 1,000 buy-in · 8 steps · 11,500 total
    ('kindred-v1', 0, 'Cast 35 creature spells',                                          'native:cast-type:creature',                NULL, 35,  400, 'paw'),
    ('kindred-v1', 1, 'Control 5+ creatures sharing a creature type (3 games)',           'native:control-5-same-tribe',              NULL,  3,  550, 'layer-group'),
    ('kindred-v1', 2, 'Cast Coat of Arms, Aether Vial, or Roaming Throne 8 times',        'native:cast-kindred-staple',               NULL,  8,  800, 'shield-halved'),
    ('kindred-v1', 3, 'Cast 3+ creatures sharing a type in one turn 3 times',             'native:cast-3-same-tribe-single-turn',     NULL,  3, 1100, 'bolt'),
    ('kindred-v1', 4, 'Attack with 8+ creatures sharing a type in one combat',            'native:attack-8-same-tribe',               NULL,  1, 1500, 'swords'),
    ('kindred-v1', 5, 'Control 12+ creatures sharing a creature type at once',            'native:control-12-same-tribe',             NULL,  1, 1950, 'flag-checkered'),
    ('kindred-v1', 6, 'Deal 30+ combat damage with one tribe in a single combat',         'native:combat-30-same-tribe',              NULL,  1, 2300, 'burst'),
    ('kindred-v1', 7, 'Drop an opponent to 0 life with 10+ creatures of one tribe in play','native:win-zero-life-10-same-tribe',        NULL,  1, 2900, 'trophy-star'),

    -- 22. Eldrazi (eldrazi-v1): 7d · 1,250 buy-in · 8 steps · 12,500 total
    ('eldrazi-v1', 0, 'Cast 20 colorless spells',                                         'native:cast-colorless',                    NULL, 20,  400, 'gem'),
    ('eldrazi-v1', 1, 'Cast 12 Eldrazi spells',                                           'native:cast-subtype:eldrazi',              NULL, 12,  550, 'meteor'),
    ('eldrazi-v1', 2, 'Play Eldrazi Temple or Urza''s Tower, or cast Thought-Knot Seer 8 times','native:eldrazi-staple',                NULL,  8,  850, 'mountain'),
    ('eldrazi-v1', 3, 'Assemble Urza''s Tron, or add 10+ colorless mana in one turn',     'native:tron-or-10-colorless-mana',         NULL,  1, 1150, 'bolt'),
    ('eldrazi-v1', 4, 'Cast an Eldrazi with mana value 10+ (3 times)',                    'native:cast-eldrazi-mv-10-plus',           NULL,  3, 1550, 'claw-marks'),
    ('eldrazi-v1', 5, 'Cast a 10+ mana Eldrazi on turn 4 or earlier',                     'native:cast-eldrazi-mv-10-turn-4',         NULL,  1, 2000, 'bolt-lightning'),
    ('eldrazi-v1', 6, 'Make an opponent sacrifice 6+ permanents in one turn',             'native:opponent-sac-6-single-turn',        NULL,  1, 2400, 'explosion'),
    ('eldrazi-v1', 7, 'Cast 2+ Eldrazi with mana value 10+ in a single turn',             'native:cast-2-eldrazi-mv-10-single-turn',  NULL,  1, 3600, 'crown'),

    -- 23. Counter Surge (counters-v1): 7d · 1,250 buy-in · 8 steps · 13,500 total
    ('counters-v1', 0, 'Put 40 counters on permanents',                                   'native:counters-placed',                   NULL, 40,  400, 'gem'),
    ('counters-v1', 1, 'Put 15+ counters on permanents in one turn 2 times',              'native:counters-15-single-turn',           NULL,  2,  550, 'sparkles'),
    ('counters-v1', 2, 'Cast Hardened Scales, The Ozolith, or Walking Ballista 8 times',  'native:cast-counters-staple',              NULL,  8,  800, 'cubes'),
    ('counters-v1', 3, 'Put 25+ counters on permanents in a single turn',                 'native:counters-25-single-turn',           NULL,  1, 1250, 'bolt'),
    ('counters-v1', 4, 'Control a permanent with 50+ counters on it',                     'native:permanent-50-counters',             NULL,  1, 1600, 'burst'),
    ('counters-v1', 5, 'Control 100+ total counters across your permanents at once',      'native:board-100-counters',                NULL,  1, 1900, 'layer-group'),
    ('counters-v1', 6, 'Activate a -6 or deeper ability on the same Planeswalker 3 times in one game','native:same-walker-ult-3-single-game',NULL, 1, 2800, 'hat-wizard'),
    ('counters-v1', 7, 'Win a game controlling a permanent with 1,000+ counters',         'native:win-permanent-1000-counters',       NULL,  1, 4200, 'trophy-star'),

    -- 24. Flicker (blink-v1): 7d · 1,250 buy-in · 8 steps · 12,500 total
    ('blink-v1', 0, 'Blink 12 of your permanents',                                        'native:blink-permanent',                   NULL, 12,  400, 'wand-magic-sparkles'),
    ('blink-v1', 1, 'Trigger 40 enters-the-battlefield abilities',                        'native:etb-triggered',                     NULL, 40,  550, 'sparkles'),
    ('blink-v1', 2, 'Cast Ephemerate, Flickerwisp, or Panharmonicon 8 times',             'native:cast-blink-staple',                 NULL,  8,  850, 'bolt'),
    ('blink-v1', 3, 'Blink a permanent on an opponent''s turn 6 times',                   'native:blink-opponent-turn',               NULL,  6, 1150, 'moon'),
    ('blink-v1', 4, 'Blink 6+ permanents in a single turn',                               'native:blink-6-single-turn',               NULL,  1, 1550, 'wind'),
    ('blink-v1', 5, 'Trigger 20+ enters-the-battlefield abilities in one turn',           'native:etb-20-single-turn',                NULL,  1, 2000, 'bolt-lightning'),
    ('blink-v1', 6, 'Blink the same card 5+ times in a single turn',                      'native:same-card-blinked-5-single-turn',   NULL,  1, 2500, 'hourglass-half'),
    ('blink-v1', 7, 'Trigger 30+ enters-the-battlefield abilities in one turn and win that turn','native:win-etb-30-same-turn',         NULL,  1, 3500, 'trophy-star'),

    -- 25. Immortal (lifegain-v1): 10d · 1,250 buy-in · 8 steps · 13,000 total
    ('lifegain-v1', 0, 'Gain life 20 separate times',                                     'native:lifegain-events',                   NULL, 20,  400, 'heart'),
    ('lifegain-v1', 1, 'Gain life on an opponent''s turn 12 times',                       'native:lifegain-opponent-turn',            NULL, 12,  550, 'moon'),
    ('lifegain-v1', 2, 'Cast Soul Warden, Heliod, Sun-Crowned, or Aetherflux Reservoir 8 times','native:cast-lifegain-staple',          NULL,  8,  850, 'ankh'),
    ('lifegain-v1', 3, 'Gain 30+ life from Lifelink in a single game',                    'native:lifelink-30-single-game',           NULL,  1, 1200, 'heart-pulse'),
    ('lifegain-v1', 4, 'Drop to 5 life or less, then climb back to 30+ life',             'native:lifegain-comeback-5-to-30',         NULL,  1, 1700, 'shield-halved'),
    ('lifegain-v1', 5, 'Gain 80+ life in a single turn',                                  'native:life-gained-80-single-turn',        NULL,  1, 2000, 'sun'),
    ('lifegain-v1', 6, 'Drop an opponent to 0 life while at 100+ life',                   'native:win-zero-life-at-100-plus',         NULL,  1, 2500, 'swords'),
    ('lifegain-v1', 7, 'Win a game with 300+ life',                                       'native:win-at-300-plus-life',              NULL,  1, 3800, 'crown'),

    -- 26. Domain (five-color-v1): 7d · 1,250 buy-in · 8 steps · 12,500 total
    ('five-color-v1', 0, 'Cast 30 multicolor spells',                                     'native:cast-multicolor',                   NULL, 30,  400, 'sparkles'),
    ('five-color-v1', 1, 'Control all 5 basic land types at once (5 games)',              'native:domain-5',                          NULL,  5,  550, 'mountain-sun'),
    ('five-color-v1', 2, 'Cast Chromatic Lantern, Jodah, or Niv-Mizzet Reborn 8 times',   'native:cast-five-color-staple',            NULL,  8,  850, 'dragon'),
    ('five-color-v1', 3, 'Cast a mono-W, mono-U, mono-B, mono-R, and mono-G spell in one game','native:cast-all-5-monocolors-game',     NULL,  1, 1150, 'gem'),
    ('five-color-v1', 4, 'Cast 8 five-color (WUBRG) spells',                              'native:cast-5-color-spell',                NULL,  8, 1550, 'sun'),
    ('five-color-v1', 5, 'Cast 3+ five-color (WUBRG) spells in a single game',            'native:cast-3-wubrg-single-game',          NULL,  1, 2000, 'hat-wizard'),
    ('five-color-v1', 6, 'Cast 5+ spells spanning all 5 colors in a single turn',         'native:cast-5-spells-all-5-colors-turn',   NULL,  1, 2500, 'bolt-lightning'),
    ('five-color-v1', 7, 'Cast 2+ five-color (WUBRG) spells in one turn and win that game','native:win-after-2-wubrg-single-turn',      NULL,  1, 3500, 'crown'),

    -- 27. Hammer Time (hammer-time-v1): 5d · 1,000 buy-in · 7 steps · 11,000 total
    ('hammer-time-v1', 0, 'Cast 20 Equipment spells',                                     'native:cast-subtype:equipment',            NULL, 20,  400, 'hammer'),
    ('hammer-time-v1', 1, 'Attach Equipment to creatures 25 times',                       'native:equip-attached',                    NULL, 25,  550, 'sword'),
    ('hammer-time-v1', 2, 'Attach 3+ Equipment in a single turn 3 times',                 'native:equip-3-single-turn',               NULL,  3,  850, 'bolt'),
    ('hammer-time-v1', 3, 'Deal 15+ combat damage with one equipped creature in a combat','native:equipped-creature-combat-15',       NULL,  1, 1250, 'swords'),
    ('hammer-time-v1', 4, 'Control a creature with 5+ Equipment attached',                'native:creature-5-equipment',              NULL,  1, 1850, 'shield-halved'),
    ('hammer-time-v1', 5, 'Deal 40+ combat damage with one equipped creature in a combat','native:equipped-creature-combat-40',       NULL,  1, 2500, 'burst'),
    ('hammer-time-v1', 6, 'Drop an opponent to 0 life with an equipped creature by turn 2','native:win-zero-life-equipped-turn-2',    NULL,  1, 3600, 'hammer-war'),

    -- 28. Grand Larceny (grand-larceny-v1): 7d · 1,250 buy-in · 8 steps · 13,500 total
    ('grand-larceny-v1', 0, 'Cast 12 spells you don''t own',                              'native:cast-opponent-card',                NULL, 12,  400, 'cards'),
    ('grand-larceny-v1', 1, 'Gain control of 12 permanents you don''t own',               'native:steal-permanent',                   NULL, 12,  550, 'hand-sparkles'),
    ('grand-larceny-v1', 2, 'Copy 12 opponent creatures or spells',                       'native:copy-opponent-card',                NULL, 12,  850, 'ghost'),
    ('grand-larceny-v1', 3, 'Cast 5+ spells you don''t own in a single turn',             'native:cast-5-opponent-cards-single-turn', NULL,  1, 1250, 'bolt'),
    ('grand-larceny-v1', 4, 'Control 10+ permanents you don''t own at once',              'native:control-10-stolen-permanents',      NULL,  1, 1750, 'layer-group'),
    ('grand-larceny-v1', 5, 'Deal 20+ damage in one turn using only cards you don''t own','native:stolen-damage-20-single-turn',      NULL,  1, 2300, 'swords'),
    ('grand-larceny-v1', 6, 'Win casting more opponent spells than your own (5+ stolen)', 'native:win-more-stolen-than-own-casts',    NULL,  1, 2800, 'crown'),
    ('grand-larceny-v1', 7, 'Drop an opponent to 0 with 100% of your damage from stolen cards','native:win-zero-life-only-stolen-damage',NULL, 1, 3600, 'trophy-star'),

    -- 29. Lockdown (lockdown-v1): 10d · 1,500 buy-in · 8 steps · 14,000 total
    ('lockdown-v1', 0, 'Force opponents to sacrifice 20 permanents',                      'native:opponent-sacrificed',               NULL, 20,  400, 'skull'),
    ('lockdown-v1', 1, 'Destroy or exile 15 opponent lands',                              'native:remove-opponent-land',              NULL, 15,  600, 'mountain'),
    ('lockdown-v1', 2, 'Make opponents discard 25 cards',                                 'native:discard-opponent',                  NULL, 25,  850, 'cards-blank'),
    ('lockdown-v1', 3, 'Lock an opponent out of casting spells for 5 consecutive turns',  'native:opponent-5-turns-no-casts',         NULL,  1, 1250, 'hourglass-half'),
    ('lockdown-v1', 4, 'Destroy or exile 5+ opponent lands in a single turn',             'native:remove-5-opponent-lands-single-turn',NULL, 1, 1750, 'explosion'),
    ('lockdown-v1', 5, 'Win on turn 8+ while an opponent controls 0 lands',               'native:win-turn-8-opponent-zero-lands',    NULL,  1, 2350, 'ban'),
    ('lockdown-v1', 6, 'Win on turn 6+ where an opponent cast 3 or fewer total spells',   'native:win-turn-6-opponent-max-3-casts',   NULL,  1, 2900, 'shield-halved'),
    ('lockdown-v1', 7, 'Win on turn 6+ with an opponent at 0 permanents and 0 cards in hand','native:win-turn-6-opponent-nothing',      NULL,  1, 3900, 'crown')
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key
)
SELECT d.id, s.step_index, s.objective_text, s.fact_kind, s.fact_subject, s.target, s.reward_coins, s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

COMMIT;
