-- Lock Wave 3 Iconic Tribes League Milestones (#30 through #36):
--   Goblin Horde, Tide of Atlantis, Sacred Order, Elven Court,
--   Crimson Court, Dragonstorm, and Knight's Oath.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES
  ('goblin-horde-v1',  'Goblin Horde',     '!"Krenko, Mob Boss" game:paper',        'fire-flame-curved', 1250, 5, false, true),
  ('merfolk-tide-v1',  'Tide of Atlantis', '!"Lord of Atlantis" game:paper',        'water',             1250, 5, false, true),
  ('clerics-order-v1', 'Sacred Order',     '!"Westvale Abbey" game:paper',          'sun',               1250, 5, false, true),
  ('elven-court-v1',   'Elven Court',      '!"Elvish Archdruid" game:paper',        'tree',              1250, 5, false, true),
  ('crimson-court-v1', 'Crimson Court',    '!"Sorin Markov" game:paper',            'droplet',           1250, 5, false, true),
  ('dragonstorm-v1',   'Dragonstorm',      '!"Dragonstorm" game:paper',             'dragon',            1250, 5, false, true),
  ('knights-oath-v1',  'Knight''s Oath',   '!"The Circle of Loyalty" game:paper',   'shield-halved',     1250, 5, false, true)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 30. Goblin Horde (goblin-horde-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('goblin-horde-v1', 0, 'Cast 35 Goblin spells',                                              'native:cast-subtype:goblin',                NULL, 35,  400, 'fire-flame-curved'),
    ('goblin-horde-v1', 1, 'Deal 80 combat damage with Goblins',                                 'native:combat-damage-subtype:goblin',       NULL, 80,  600, 'swords'),
    ('goblin-horde-v1', 2, 'Sacrifice 30 Goblins',                                               'native:sacrifice-subtype:goblin',           NULL, 30,  900, 'skull'),
    ('goblin-horde-v1', 3, 'Attack with 12+ Goblins in a single combat',                         'native:attack-12-goblins-single-combat',    NULL,  1, 1250, 'burst'),
    ('goblin-horde-v1', 4, 'Deal 40 noncombat damage with Goblins or Goblin spells',             'native:noncombat-damage-goblin-source',     NULL, 40, 1600, 'bolt'),
    ('goblin-horde-v1', 5, 'Control 25+ Goblins at once',                                        'native:control-25-goblins',                 NULL,  1, 2000, 'layer-group'),
    ('goblin-horde-v1', 6, 'Drop an opponent to 0 life with Goblin Charbelcher',                 'native:win-zero-life-goblin-charbelcher',   NULL,  1, 2750, 'explosion'),
    ('goblin-horde-v1', 7, 'Deal 40+ damage with Goblins in one turn to drop an opponent to 0',  'native:win-zero-life-goblin-40-single-turn',NULL,  1, 3500, 'crown'),

    -- 31. Tide of Atlantis (merfolk-tide-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('merfolk-tide-v1', 0, 'Cast 35 Merfolk spells',                                             'native:cast-subtype:merfolk',               NULL, 35,  400, 'water'),
    ('merfolk-tide-v1', 1, 'Draw 45 cards while controlling 3+ Merfolk',                         'native:draw-with-3-merfolk',                NULL, 45,  600, 'cards'),
    ('merfolk-tide-v1', 2, 'Counter 15 opponent spells while controlling a Merfolk',             'native:counter-with-merfolk',               NULL, 15,  900, 'ban'),
    ('merfolk-tide-v1', 3, 'Control 5+ Merfolk with 5+ power at once',                           'native:control-5-merfolk-power-5',          NULL,  1, 1250, 'swords'),
    ('merfolk-tide-v1', 4, 'Turn 10 opponent lands into Islands',                                'native:turn-opponent-land-island',          NULL, 10, 1600, 'mountain-sun'),
    ('merfolk-tide-v1', 5, 'Tap or untap 10+ permanents in one turn with Merfolk',               'native:merfolk-tap-untap-10-single-turn',   NULL,  1, 2000, 'wand-sparkles'),
    ('merfolk-tide-v1', 6, 'Win countering 4+ spells while only casting Merfolk creatures',      'native:win-merfolk-only-counter-4',         NULL,  1, 2750, 'trophy-star'),
    ('merfolk-tide-v1', 7, 'Deal 30+ Merfolk combat damage in one turn to drop an opponent to 0 while they control an Island', 'native:win-zero-life-merfolk-30-island', NULL, 1, 3500, 'crown'),

    -- 32. Sacred Order (clerics-order-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('clerics-order-v1', 0, 'Cast 35 Cleric spells',                                             'native:cast-subtype:cleric',                NULL,  35,  400, 'sun'),
    ('clerics-order-v1', 1, 'Gain 100 life while controlling 3+ Clerics',                        'native:lifegain-with-3-clerics',            NULL, 100,  600, 'heart'),
    ('clerics-order-v1', 2, 'Return 20 Clerics from your graveyard to the battlefield',          'native:reanimate-subtype:cleric',           NULL,  20,  900, 'tombstone'),
    ('clerics-order-v1', 3, 'Drop an opponent to 0 life with Ormendahl, Profane Prince',         'native:win-zero-life-ormendahl',            NULL,   1, 1250, 'skull-crossbones'),
    ('clerics-order-v1', 4, 'Drain opponents for 25+ noncombat life in one turn with 3+ Clerics','native:cleric-drain-25-single-turn',        NULL,   1, 1600, 'droplet'),
    ('clerics-order-v1', 5, 'Summon a Demon via Shadowborn Apostle or Scion via Dark Supplicant','native:cleric-cult-summon',                 NULL,   1, 2000, 'book-skull'),
    ('clerics-order-v1', 6, 'Control 6+ Clerics and have 60+ life at once',                      'native:control-6-clerics-at-60-life',       NULL,   1, 2750, 'shield-halved'),
    ('clerics-order-v1', 7, 'Drop an opponent to 0 life with noncombat life loss while only casting Cleric creatures', 'native:win-zero-life-cleric-only-drain', NULL, 1, 3500, 'crown'),

    -- 33. Elven Court (elven-court-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('elven-court-v1', 0, 'Cast 35 Elf spells',                                                  'native:cast-subtype:elf',                   NULL, 35,  400, 'seedling'),
    ('elven-court-v1', 1, 'Untap Elves 25 times with abilities',                                 'native:untap-elf-by-ability',               NULL, 25,  600, 'sparkles'),
    ('elven-court-v1', 2, 'Put a creature with mana value 7+ into play without casting it while controlling 3+ Elves', 'native:elf-cheat-mv-7-creature', NULL, 1, 900, 'tree'),
    ('elven-court-v1', 3, 'Cast an X-spell with X = 10+ using mana produced by Elves',           'native:elf-mana-x-10-spell',                NULL,  1, 1250, 'wand-sparkles'),
    ('elven-court-v1', 4, 'Control an Elf with 20+ power',                                       'native:control-elf-power-20',               NULL,  1, 1600, 'swords'),
    ('elven-court-v1', 5, 'Put 10+ Elves into play without casting them in a single turn',       'native:elves-noncast-10-single-turn',       NULL,  1, 2000, 'trees'),
    ('elven-court-v1', 6, 'Drop an opponent to 0 life with Shaman of the Pack or Lathril',       'native:win-zero-life-shaman-or-lathril',    NULL,  1, 2750, 'skull-crossbones'),
    ('elven-court-v1', 7, 'Win a game while controlling 15+ permanents that are both Lands and Elves', 'native:win-15-land-elves',            NULL,  1, 3500, 'crown'),

    -- 34. Crimson Court (crimson-court-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('crimson-court-v1', 0, 'Cast 35 Vampire spells',                                            'native:cast-subtype:vampire',               NULL, 35,  400, 'droplet'),
    ('crimson-court-v1', 1, 'Put 40 +1/+1 counters on Vampires',                                 'native:plus-one-counters-vampire',          NULL, 40,  600, 'gem'),
    ('crimson-court-v1', 2, 'Sacrifice 20 Blood tokens',                                         'native:sacrifice-blood-token',              NULL, 20,  900, 'skull'),
    ('crimson-court-v1', 3, 'Put a Vampire with mana value 6+ into play without casting it',     'native:vampire-noncast-mv-6',               NULL,  1, 1250, 'ghost'),
    ('crimson-court-v1', 4, 'Transform 5 Vampires',                                              'native:transform-vampire',                  NULL,  5, 1600, 'sparkles'),
    ('crimson-court-v1', 5, 'Drain opponents for 25+ noncombat life in one turn with 4+ Vampires','native:vampire-drain-25-single-turn',       NULL,  1, 2000, 'heart'),
    ('crimson-court-v1', 6, 'Drop an opponent to 0 life with a Sorin planeswalker',              'native:win-zero-life-sorin',                NULL,  1, 2750, 'swords'),
    ('crimson-court-v1', 7, 'Win a game while controlling 3+ Vampires you don''t own',           'native:win-3-stolen-vampires',              NULL,  1, 3500, 'crown'),

    -- 35. Dragonstorm (dragonstorm-v1): 5d · 1,250 buy-in · 8 steps · 13,500 total
    ('dragonstorm-v1', 0, 'Cast 25 Dragon spells',                                               'native:cast-subtype:dragon',                NULL, 25,  400, 'dragon'),
    ('dragonstorm-v1', 1, 'Create 30 Treasure tokens while controlling a Dragon',                'native:treasure-with-dragon',               NULL, 30,  600, 'gem'),
    ('dragonstorm-v1', 2, 'Deal 30 noncombat damage with Dragons',                               'native:noncombat-damage-subtype:dragon',    NULL, 30,  900, 'fire-flame-curved'),
    ('dragonstorm-v1', 3, 'Put 4+ Dragons into play without casting them in a single turn',      'native:dragons-noncast-4-single-turn',      NULL,  1, 1250, 'burst'),
    ('dragonstorm-v1', 4, 'Put a Dragon into play with Dragonstorm or Dragon''s Approach',       'native:dragon-via-storm-or-approach',       NULL,  1, 1750, 'tornado'),
    ('dragonstorm-v1', 5, 'Control a Dragon with 20+ power',                                     'native:control-dragon-power-20',            NULL,  1, 2100, 'explosion'),
    ('dragonstorm-v1', 6, 'Win a game while controlling Form of the Dragon',                     'native:win-form-of-the-dragon',             NULL,  1, 2750, 'trophy-star'),
    ('dragonstorm-v1', 7, 'Win a game while controlling 5+ Elder Dragons',                       'native:win-5-elder-dragons',                NULL,  1, 3750, 'crown'),

    -- 36. Knight's Oath (knights-oath-v1): 5d · 1,250 buy-in · 8 steps · 13,000 total
    ('knights-oath-v1', 0, 'Cast 35 Knight spells',                                              'native:cast-subtype:knight',                NULL, 35,  400, 'shield-halved'),
    ('knights-oath-v1', 1, 'Kill 20 opponent creatures in combat with Knights that survive',     'native:knight-combat-kill-survive',         NULL, 20,  600, 'swords'),
    ('knights-oath-v1', 2, 'Attack with 8+ First Strike, Double Strike, or Vigilance Knights in one combat', 'native:attack-8-keyword-knights', NULL, 1, 900, 'flag-checkered'),
    ('knights-oath-v1', 3, 'Cast 5+ Knight spells from your graveyard in a single game',         'native:cast-5-knights-graveyard-game',      NULL,  1, 1250, 'tombstone'),
    ('knights-oath-v1', 4, 'Deal 20+ combat damage with a single attacking Knight in one combat','native:single-knight-combat-20',            NULL,  1, 1600, 'burst'),
    ('knights-oath-v1', 5, 'Cast Josu Vess, Lich Knight twice in the same game with Kicker paid','native:cast-2-kicked-josu-vess-game',       NULL,  1, 2000, 'skull-crossbones'),
    ('knights-oath-v1', 6, 'Win a game as the Monarch while controlling 5+ Knights',             'native:win-monarch-5-knights',              NULL,  1, 2750, 'trophy-star'),
    ('knights-oath-v1', 7, 'Win a game while controlling The Circle of Loyalty and 4+ Legendary Knights', 'native:win-circle-of-loyalty-4-legendary-knights', NULL, 1, 3500, 'crown')
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id,
  step_index,
  objective_text,
  fact_kind,
  fact_subject,
  target,
  reward_coins,
  icon_key
)
SELECT
  d.id,
  s.step_index,
  s.objective_text,
  s.fact_kind,
  s.fact_subject,
  s.target,
  s.reward_coins,
  s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

COMMIT;
