-- Lock Wave 4 Character Story League Milestones (#37 through #42):
--   Liliana's Bargain, Elspeth's Ascension, The Mind Sculptor (Jace),
--   Heart of Fire (Chandra), Soul of Zendikar (Nissa), and Harbinger of Stone (Nahiri).

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES
  ('liliana-story-v1', 'Liliana''s Bargain',    '!"Liliana of the Veil" game:paper',        'skull-crossbones',  1500, 10, false, true),
  ('elspeth-story-v1', 'Elspeth''s Ascension',   '!"Archangel Elspeth" game:paper',          'shield-halved',     1500, 10, false, true),
  ('jace-story-v1',    'The Mind Sculptor',      '!"Jace, the Mind Sculptor" game:paper',    'hat-wizard',        1500, 10, false, true),
  ('chandra-story-v1', 'Heart of Fire',          '!"Chandra, Torch of Defiance" game:paper', 'fire-flame-curved', 1500, 10, false, true),
  ('nissa-story-v1',   'Soul of Zendikar',       '!"Nissa, Who Shakes the World" game:paper','tree',              1500, 10, false, true),
  ('nahiri-story-v1',  'Harbinger of Stone',     '!"Nahiri, the Harbinger" game:paper',      'hammer-war',        1500, 10, false, true)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 37. Liliana's Bargain (liliana-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total
    ('liliana-story-v1', 0, 'Transform Liliana, Heretical Healer into Liliana, Defiant Necromancer',                                'native:story:liliana-transform-heretical-healer',      NULL, 1,  600, 'sparkles'),
    ('liliana-story-v1', 1, 'Resolve 3 modes of Demonic Pact in the same game and win',                                             'native:story:liliana-demonic-pact-3-win',              NULL, 1,  900, 'scroll'),
    ('liliana-story-v1', 2, 'Cause Kothophed, Soul Hoarder to be sacrificed to Liliana of the Veil',                                'native:story:liliana-kothophed-sac-lotv',              NULL, 1, 1200, 'skull'),
    ('liliana-story-v1', 3, 'Return Griselbrand to the battlefield from exile with Helvault',                                       'native:story:liliana-griselbrand-helvault',            NULL, 1, 1500, 'gem'),
    ('liliana-story-v1', 4, 'Win a game with Oath of Liliana on the battlefield',                                                   'native:story:liliana-oath-win',                        NULL, 1, 1800, 'book-skull'),
    ('liliana-story-v1', 5, 'Have Razaketh, the Foulblooded die to Zombie combat damage or a Liliana ability',                      'native:story:liliana-razaketh-die',                    NULL, 1, 2100, 'skull-crossbones'),
    ('liliana-story-v1', 6, 'Kill Demonlord Belzenlok with Blackblade Reforged combat damage, or exile it with Settle the Score',   'native:story:liliana-belzenlok-blackblade-or-settle',  NULL, 1, 2400, 'swords'),
    ('liliana-story-v1', 7, 'Resolve Command the Dreadhorde taking 15+ damage to return 4+ creatures or planeswalkers',             'native:story:liliana-command-dreadhorde-15',           NULL, 1, 2700, 'tombstone'),
    ('liliana-story-v1', 8, 'Resolve Gideon''s Sacrifice choosing a Gideon while controlling a Liliana and redirect damage to him', 'native:story:liliana-gideons-sacrifice',               NULL, 1, 3100, 'shield-halved'),
    ('liliana-story-v1', 9, 'Reduce an opponent to 0 or less life with Professor Onyx''s Magecraft ability',                        'native:story:liliana-professor-onyx-lethal',           NULL, 1, 3700, 'crown'),

    -- 38. Elspeth's Ascension (elspeth-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total
    ('elspeth-story-v1', 0, 'Deal 10+ combat damage in one game with creatures boosted by Elspeth, Knight-Errant',                  'native:story:elspeth-knight-errant-10-combat',         NULL, 1,  600, 'swords'),
    ('elspeth-story-v1', 1, 'Control Elspeth Tirel alongside a Karn, Koth, or Venser planeswalker at the same time',                'native:story:elspeth-mirrodin-allies',                 NULL, 1,  900, 'shield-halved'),
    ('elspeth-story-v1', 2, 'Destroy 4+ creatures with a single activation of Elspeth, Sun''s Champion''s -3 ability',              'native:story:elspeth-suns-champion-wipe-4',            NULL, 1, 1200, 'sun'),
    ('elspeth-story-v1', 3, 'Exile Xenagos, God of Revels with Deicide or Godsend',                                                 'native:story:elspeth-exile-xenagos',                   NULL, 1, 1500, 'burst'),
    ('elspeth-story-v1', 4, 'Cast Elspeth, Sun''s Nemesis for its Escape cost while controlling Shadowspear',                       'native:story:elspeth-escape-with-shadowspear',         NULL, 1, 1800, 'tombstone'),
    ('elspeth-story-v1', 5, 'Exile an opponent''s Heliod or return an Elspeth card from your graveyard with Elspeth Conquers Death','native:story:elspeth-conquers-death',                  NULL, 1, 2100, 'scroll'),
    ('elspeth-story-v1', 6, 'Control Giada, Font of Hope and equip Luxior, Giada''s Gift to an Elspeth',                            'native:story:elspeth-giada-luxior',                    NULL, 1, 2400, 'sparkles'),
    ('elspeth-story-v1', 7, 'Activate The Filigree Sylex''s 10-oil-counter ability while controlling an Elspeth',                   'native:story:elspeth-filigree-sylex-10',               NULL, 1, 2700, 'explosion'),
    ('elspeth-story-v1', 8, 'Have an Elesh Norn die or be exiled by your spell or ability while controlling Archangel Elspeth',      'native:story:elspeth-elesh-norn-fall',                 NULL, 1, 3100, 'trophy-star'),
    ('elspeth-story-v1', 9, 'Reduce an opponent to 0 or less life with Archangel Elspeth equipped with Luxior, Giada''s Gift',      'native:story:elspeth-archangel-luxior-lethal',         NULL, 1, 3700, 'crown'),

    -- 39. The Mind Sculptor (jace-story-v1): 10d · 1,500 buy-in · 12 steps · 24,000 total
    ('jace-story-v1',  0, 'Transform Jace, Vryn''s Prodigy into Jace, Telepath Unbound',                                            'native:story:jace-transform-vryns-prodigy',            NULL, 1,  600, 'sparkles'),
    ('jace-story-v1',  1, 'Draw 10+ cards in a single turn while controlling Alhammarret''s Archive and a Jace',                    'native:story:jace-alhammarrets-archive-10-draw',       NULL, 1,  850, 'cards'),
    ('jace-story-v1',  2, 'Counter a Tezzeret spell while controlling a Jace',                                                      'native:story:jace-counter-tezzeret',                   NULL, 1, 1100, 'ban'),
    ('jace-story-v1',  3, 'Activate Eye of Ugin''s {7} ability while controlling Jace, the Mind Sculptor',                          'native:story:jace-eye-of-ugin-jtms',                   NULL, 1, 1400, 'meteor'),
    ('jace-story-v1',  4, 'Win a game with Maze''s End while controlling Jace, the Living Guildpact',                               'native:story:jace-mazes-end-living-guildpact',         NULL, 1, 1700, 'mountain-sun'),
    ('jace-story-v1',  5, 'Win a game with Oath of Jace on the battlefield',                                                        'native:story:jace-oath-win',                           NULL, 1, 1900, 'scroll'),
    ('jace-story-v1',  6, 'Control Jace, Cunning Castaway alongside a Vraska planeswalker and The Immortal Sun',                    'native:story:jace-ixalan-castaway-vraska-sun',         NULL, 1, 2100, 'water'),
    ('jace-story-v1',  7, 'Win a game with Jace, Wielder of Mysteries''s empty-library effect',                                     'native:win-by-card:jace-wielder-of-mysteries',         NULL, 1, 2400, 'hat-wizard'),
    ('jace-story-v1',  8, 'Mill 30+ cards in a single game with Jace, the Perfected Mind',                                          'native:story:jace-perfected-mind-mill-30',             NULL, 1, 2650, 'tornado'),
    ('jace-story-v1',  9, 'Cast a spell Plotted by Jace Reawakened while controlling Loot, the Key to Everything',                  'native:story:jace-reawakened-plot-loot',               NULL, 1, 2900, 'wand-sparkles'),
    ('jace-story-v1', 10, 'Exile Stillness in Motion with its empty-library trigger while controlling a Jace',                      'native:story:jace-stillness-in-motion-exile',          NULL, 1, 3100, 'hourglass'),
    ('jace-story-v1', 11, 'Destroy, exile, or sacrifice The Theorist, Jace Beleren with Vraska''s Final Mercy or any Vraska card',  'native:story:jace-theorist-vraska-end',                NULL, 1, 3300, 'crown'),

    -- 40. Heart of Fire (chandra-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total
    ('chandra-story-v1', 0, 'Transform Chandra, Fire of Kaladesh into Chandra, Roaring Flame',                                      'native:story:chandra-transform-fire-of-kaladesh',      NULL, 1,  600, 'fire-flame-curved'),
    ('chandra-story-v1', 1, 'Deal 15+ damage total with a single Chandra''s Ignition',                                              'native:story:chandra-ignition-15-damage',              NULL, 1,  900, 'explosion'),
    ('chandra-story-v1', 2, 'Win a game with Oath of Chandra on the battlefield',                                                   'native:story:chandra-oath-win',                        NULL, 1, 1200, 'scroll'),
    ('chandra-story-v1', 3, 'Kill an Eldrazi creature with Fall of the Titans cast for its Surge cost with X = 10+',                'native:story:chandra-fall-of-titans-surge-10-eldrazi', NULL, 1, 1500, 'meteor'),
    ('chandra-story-v1', 4, 'Kill or destroy Baral, Chief of Compliance with a Chandra spell or ability',                           'native:story:chandra-kill-baral',                      NULL, 1, 1800, 'bolt'),
    ('chandra-story-v1', 5, 'Create Chandra, Torch of Defiance''s -7 emblem and deal 15+ damage with it in one game',               'native:story:chandra-torch-emblem-15-damage',          NULL, 1, 2100, 'burst'),
    ('chandra-story-v1', 6, 'Destroy or exile The Immortal Sun while controlling a Chandra planeswalker',                           'native:story:chandra-destroy-immortal-sun',            NULL, 1, 2400, 'sun'),
    ('chandra-story-v1', 7, 'Reduce an opponent to 0 or less life with a Chandra, Awakened Inferno emblem',                         'native:story:chandra-awakened-inferno-emblem-lethal',  NULL, 1, 2700, 'skull-crossbones'),
    ('chandra-story-v1', 8, 'Copy an instant or sorcery spell with Chandra, Hope''s Beacon while controlling a Nissa',              'native:story:chandra-hopes-beacon-copy-with-nissa',    NULL, 1, 3100, 'sparkles'),
    ('chandra-story-v1', 9, 'Attach The Aetherspark to a Nissa creature while controlling Chandra, Spark Hunter and win that game', 'native:story:chandra-aetherspark-nissa-win',           NULL, 1, 3700, 'crown'),

    -- 41. Soul of Zendikar (nissa-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total
    ('nissa-story-v1', 0, 'Transform Nissa, Vastwood Seer into Nissa, Sage Animist',                                                'native:story:nissa-transform-vastwood-seer',           NULL, 1,  600, 'seedling'),
    ('nissa-story-v1', 1, 'Activate Nissa Revane''s -7 ultimate to put 5+ Elves onto the battlefield',                              'native:story:nissa-revane-ult-5-elves',                NULL, 1,  900, 'trees'),
    ('nissa-story-v1', 2, 'Win a game with Oath of Nissa on the battlefield',                                                       'native:story:nissa-oath-win',                          NULL, 1, 1200, 'scroll'),
    ('nissa-story-v1', 3, 'Create Nissa, Vital Force''s -6 emblem and draw 8+ cards from it in one game',                           'native:story:nissa-vital-force-emblem-8-draw',         NULL, 1, 1500, 'cards'),
    ('nissa-story-v1', 4, 'Put Kefnet the Mindful onto the battlefield with Nissa, Steward of Elements''s 0 ability',               'native:story:nissa-steward-kefnet',                    NULL, 1, 1800, 'wand-sparkles'),
    ('nissa-story-v1', 5, 'Animate a land with Nissa, Who Shakes the World, cast Awakening of Vitu-Ghazi on it, and attack at 12+ power', 'native:story:nissa-vitu-ghazi-12-attack',      NULL, 1, 2100, 'tree'),
    ('nissa-story-v1', 6, 'Return Ashaya, Soul of the Wild from your graveyard to the battlefield with Nissa of Shadowed Boughs',   'native:story:nissa-shadowed-boughs-ashaya',            NULL, 1, 2400, 'tombstone'),
    ('nissa-story-v1', 7, 'Activate Realmbreaker, the Invasion Tree''s {10} to put 1+ Praetor into play while controlling Nissa, Ascended Animist', 'native:story:nissa-realmbreaker-praetor', NULL, 1, 2700, 'skull-crossbones'),
    ('nissa-story-v1', 8, 'Reduce an opponent to 0 or less life on the turn you activate Nissa, Ascended Animist''s -7 ability',    'native:story:nissa-ascended-animist-ult-lethal',       NULL, 1, 3100, 'swords'),
    ('nissa-story-v1', 9, 'Trigger Nissa, Resurgent Animist''s Landfall ability 4+ times in one turn and win that game',            'native:story:nissa-resurgent-landfall-4-win',          NULL, 1, 3700, 'crown'),

    -- 42. Harbinger of Stone (nahiri-story-v1): 10d · 1,500 buy-in · 9 steps · 20,000 total
    ('nahiri-story-v1', 0, 'Equip a Kor with Stoneforged Blade',                                                                    'native:story:nahiri-equip-kor-stoneforged-blade',      NULL, 1,  700, 'hammer-war'),
    ('nahiri-story-v1', 1, 'Have Aligned Hedron Network enter the battlefield while controlling a Nahiri, a Sorin, and an Ugin',    'native:story:nahiri-aligned-hedron-the-three',         NULL, 1, 1100, 'gem'),
    ('nahiri-story-v1', 2, 'Return a Nahiri from exile to the battlefield with Helvault''s ability',                                'native:story:nahiri-helvault-return',                  NULL, 1, 1400, 'shield-halved'),
    ('nahiri-story-v1', 3, 'Exile a Vampire with Declaration in Stone',                                                             'native:story:nahiri-declaration-in-stone-vampire',     NULL, 1, 1700, 'ban'),
    ('nahiri-story-v1', 4, 'Put an Emrakul onto the battlefield with Nahiri, the Harbinger''s -8',                                  'native:story:nahiri-harbinger-emrakul',                NULL, 1, 2100, 'meteor'),
    ('nahiri-story-v1', 5, 'Enchant a Sorin planeswalker with Nahiri''s Binding',                                                   'native:story:nahiri-binding-sorin',                    NULL, 1, 2500, 'droplet'),
    ('nahiri-story-v1', 6, 'Copy Nahiri''s Lithoforming with Lithoform Engine',                                                     'native:story:nahiri-copy-lithoforming-engine',         NULL, 1, 2900, 'mountain-sun'),
    ('nahiri-story-v1', 7, 'Reduce an opponent to 0 or less life with a hasty token copy created by Nahiri, the Unforgiving''s 0',  'native:story:nahiri-unforgiving-token-lethal',         NULL, 1, 3500, 'explosion'),
    ('nahiri-story-v1', 8, 'Cast Nahiri, Forged in Fury for {R}{W} (Affinity), cast 2+ free Equipment off her trigger, and win',    'native:story:nahiri-forged-in-fury-win',               NULL, 1, 4100, 'crown')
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
