-- Lock Yawgmoth Character Story League Milestone (#48):
--   The Father of Machines (yawgmoth-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'yawgmoth-story-v1',
  'The Father of Machines',
  '!"Yawgmoth, Thran Physician" game:paper',
  'skull-crossbones',
  1500,
  16,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 48. The Father of Machines (yawgmoth-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total
    ('yawgmoth-story-v1',  0, 'Kill a creature with Phthisis, or put 3+ -1/-1 counters on creatures in one turn with Yawgmoth, Thran Physician',        'native:story:yawgmoth-phthisis-halcyon',       NULL, 1,  400, 'biohazard'),
    ('yawgmoth-story-v1',  1, 'Tutor a card with Planar Portal while controlling Yawgmoth, Thran Physician',                                       'native:story:yawgmoth-dyfed-portal',           NULL, 1,  500, 'sparkles'),
    ('yawgmoth-story-v1',  2, 'Destroy 3+ nonartifact creatures with Phyrexian Scriptures Ch. II while controlling the Ch. I artifact',                  'native:story:yawgmoth-phyrexian-scriptures',   NULL, 1,  600, 'scroll'),
    ('yawgmoth-story-v1',  3, 'Destroy 6+ lands with Fall of the Thran Ch. I while controlling an artifact or Rebbec, Architect of Ascension',           'native:story:yawgmoth-fall-of-the-thran',      NULL, 1,  700, 'shield'),
    ('yawgmoth-story-v1',  4, 'Draw 3+ cards in a game with Gix, Yawgmoth Praetor, or cast Priest of Gix and Gix, Yawgmoth Praetor in one turn',         'native:story:yawgmoth-gix-praetor-cult',       NULL, 1,  800, 'eye'),
    ('yawgmoth-story-v1',  5, 'Reanimate a creature with The Cruelty of Gix Ch. III and deal combat damage to an opponent with it',                      'native:story:yawgmoth-cruelty-of-gix',         NULL, 1,  900, 'skull-crossbones'),
    ('yawgmoth-story-v1',  6, 'Meld Mishra, Claimed by Gix and Phyrexian Dragon Engine into Mishra, Lost to Phyrexia',                                   'native:story:yawgmoth-mishra-lost-to-phyrexia',NULL, 1, 1000, 'flame'),
    ('yawgmoth-story-v1',  7, 'Give an opponent Sleeper Agent and have it deal 4+ upkeep damage in one game while controlling a Phyrexian',              'native:story:yawgmoth-sleeper-infiltration',   NULL, 1, 1100, 'eye'),
    ('yawgmoth-story-v1',  8, 'Deal 5+ combat damage to an opponent with Phyrexian Negator or Phyrexian Dreadnought',                                    'native:story:yawgmoth-negator-dreadnought',    NULL, 1, 1200, 'bolt'),
    ('yawgmoth-story-v1',  9, 'Pay 8+ life into Phyrexian Processor and create a Phyrexian Minion token while controlling K''rrik, Son of Yawgmoth',     'native:story:yawgmoth-krrik-breeding-vats',    NULL, 1, 1300, 'droplet'),
    ('yawgmoth-story-v1', 10, 'Pump Volrath the Fallen for +6/+6 or more in one turn, or recur 2+ creatures in a game with Volrath''s Stronghold',       'native:story:yawgmoth-volrath-stronghold',     NULL, 1, 1400, 'castle'),
    ('yawgmoth-story-v1', 11, 'Cast Ascendant Evincar the turn Volrath the Fallen or Crovax the Cursed dies',                                            'native:story:yawgmoth-usurpation-of-rath',     NULL, 1, 1500, 'crown'),
    ('yawgmoth-story-v1', 12, 'Counter 2+ spells in one game using Ertai, the Corrupted''s {U}, {T}, sacrifice ability',                                 'native:story:yawgmoth-ertai-corrupted',        NULL, 1, 1600, 'ban'),
    ('yawgmoth-story-v1', 13, 'Sacrifice 3+ creatures in one turn to Phyrexian Plaguelord or Phyrexian Tower and kill 2+ creatures',                     'native:story:yawgmoth-phyrexian-tower-plague', NULL, 1, 1700, 'flame'),
    ('yawgmoth-story-v1', 14, 'Reanimate a creature with mana value 6+ using Phyrexian Delver''s enter trigger',                                         'native:story:yawgmoth-phyrexian-delver',       NULL, 1, 1800, 'ghost'),
    ('yawgmoth-story-v1', 15, 'Destroy a legendary creature with Tsabo Tavoc''s {B}{B} ability and deal 7+ combat damage with her in one game',          'native:story:yawgmoth-tsabo-tavoc-hunt',       NULL, 1, 1900, 'swords'),
    ('yawgmoth-story-v1', 16, 'Return 3+ lands with Planar Overlay while controlling Urborg, Tomb of Yawgmoth and Volrath''s Stronghold',                'native:story:yawgmoth-rathi-overlay',          NULL, 1, 2050, 'castle'),
    ('yawgmoth-story-v1', 17, 'Use Yawgmoth''s Vile Offering to reanimate Hanna, Ship''s Navigator and destroy any Urza',                                'native:story:yawgmoth-vile-offering',          NULL, 1, 2200, 'heart-crack'),
    ('yawgmoth-story-v1', 18, 'Resolve Yawgmoth''s Will and cast 5+ spells from your graveyard in that same turn',                                       'native:story:yawgmoth-will-graveyard',         NULL, 1, 2350, 'book'),
    ('yawgmoth-story-v1', 19, 'Control Yawgmoth and Urborg, Tomb of Yawgmoth, wipe 5+ creatures with Toxic Deluge (X = 5+) or Planar Despair, and win',  'native:story:yawgmoth-death-cloud-finale-win', NULL, 1, 3000, 'trophy-star')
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
