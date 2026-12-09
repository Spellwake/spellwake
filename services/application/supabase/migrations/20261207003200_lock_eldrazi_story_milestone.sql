-- Lock Eldrazi Titans Story League Milestone (#49):
--   Titans of the Blind Eternities (eldrazi-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'eldrazi-story-v1',
  'Titans of the Blind Eternities',
  '!"Rise of the Eldrazi" game:paper',
  'eye',
  1500,
  16,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 49. Titans of the Blind Eternities (eldrazi-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total
    ('eldrazi-story-v1',  0, 'Play 3+ Wastes and cast an Eldrazi spell in the same game',                                       'native:story:eldrazi-wastes-pre-zendikar',     NULL, 1,  400, 'mountain'),
    ('eldrazi-story-v1',  1, 'Exile an Eldrazi creature with Aligned Hedron Network',                                           'native:story:eldrazi-hedron-network-trap',     NULL, 1,  500, 'ban'),
    ('eldrazi-story-v1',  2, 'Win a game with Eldrazi Monument on the battlefield',                                             'native:story:eldrazi-monument-slumber-win',    NULL, 1,  600, 'shield'),
    ('eldrazi-story-v1',  3, 'Search for an Eldrazi creature with Eye of Ugin and cast it in the same game',                    'native:story:eldrazi-eye-of-ugin-release',     NULL, 1,  700, 'eye'),
    ('eldrazi-story-v1',  4, 'Control Awakening Zone, sacrifice 3+ Eldrazi Spawn or Scions in one turn, and cast an Eldrazi',   'native:story:eldrazi-awakening-zone-brood',    NULL, 1,  800, 'sparkles'),
    ('eldrazi-story-v1',  5, 'Resolve All Is Dust forcing 4+ colored permanents to be sacrificed while controlling an Eldrazi', 'native:story:eldrazi-all-is-dust-sea-gate',    NULL, 1,  900, 'flame'),
    ('eldrazi-story-v1',  6, 'Cast Ulamog, the Infinite Gyre or Kozilek, Butcher of Truth and attack with it',                  'native:story:eldrazi-original-titans-attack',  NULL, 1, 1000, 'swords'),
    ('eldrazi-story-v1',  7, 'Exile 4+ opponent permanents with Bane of Bala Ged in a single game',                             'native:story:eldrazi-bane-of-bala-ged',        NULL, 1, 1100, 'skull-crossbones'),
    ('eldrazi-story-v1',  8, 'Create 2+ Zombie tokens with Kalitas, Traitor of Ghet while controlling an Eldrazi',              'native:story:eldrazi-kalitas-betrayal',        NULL, 1, 1200, 'ghost'),
    ('eldrazi-story-v1',  9, 'Attack with Ulamog, the Ceaseless Hunger and exile 20 cards from an opponent''s library',         'native:story:eldrazi-ulamog-ceaseless-hunger', NULL, 1, 1300, 'hourglass'),
    ('eldrazi-story-v1', 10, 'Destroy a creature with Ob Nixilis Reignited''s -3 while controlling any Ulamog',                 'native:story:eldrazi-ob-nixilis-break-ring',   NULL, 1, 1400, 'heart-crack'),
    ('eldrazi-story-v1', 11, 'Exile Kozilek''s Return from your graveyard by casting a 7+ mana Eldrazi and kill 2+ creatures',  'native:story:eldrazi-kozileks-return-erupt',   NULL, 1, 1500, 'bolt'),
    ('eldrazi-story-v1', 12, 'Cast Kozilek, the Great Distortion and counter a spell with his discard ability',                 'native:story:eldrazi-kozilek-great-distortion',NULL, 1, 1600, 'gem'),
    ('eldrazi-story-v1', 13, 'Control both an Ulamog and a Kozilek on the battlefield and attack with one of them',             'native:story:eldrazi-twin-titans-attack',      NULL, 1, 1700, 'crown'),
    ('eldrazi-story-v1', 14, 'Transform Cryptolith Fragment into Aurora of Emrakul',                                            'native:story:eldrazi-cryptolith-aurora',       NULL, 1, 1800, 'sun'),
    ('eldrazi-story-v1', 15, 'Meld Hanweir Garrison and Hanweir Battlements into Hanweir, the Writhing Township',               'native:story:eldrazi-hanweir-meld',            NULL, 1, 1900, 'castle'),
    ('eldrazi-story-v1', 16, 'Meld Bruna, the Fading Light and Gisela, the Broken Blade into Brisela, Voice of Nightmares',     'native:story:eldrazi-brisela-meld',            NULL, 1, 2050, 'feather'),
    ('eldrazi-story-v1', 17, 'Cast Emrakul, the Promised End and take control of an opponent''s turn with her trigger',         'native:story:eldrazi-emrakul-promised-end',    NULL, 1, 2200, 'brain'),
    ('eldrazi-story-v1', 18, 'Enchant Emrakul, the Promised End with Imprisoned in the Moon while controlling any Tamiyo',      'native:story:eldrazi-imprisoned-in-the-moon',  NULL, 1, 2350, 'moon'),
    ('eldrazi-story-v1', 19, 'Resolve Rise of the Eldrazi and win the game during that extra turn',                             'native:story:eldrazi-rise-extra-turn-win',     NULL, 1, 3000, 'trophy-star')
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
