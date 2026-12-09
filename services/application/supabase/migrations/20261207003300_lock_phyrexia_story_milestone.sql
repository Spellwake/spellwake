-- Lock New Phyrexia & Five Praetors Story League Milestone (#50):
--   All Will Be One (phyrexia-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'phyrexia-story-v1',
  'All Will Be One',
  '!"Elesh Norn, Mother of Machines" game:paper',
  'biohazard',
  1500,
  16,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 50. All Will Be One (phyrexia-story-v1): 16d · 1,500 buy-in · 20 steps · 28,000 total
    ('phyrexia-story-v1',  0, 'Cast Ichor Rats and proliferate 2+ times in the same game',                                                            'native:story:phyrexia-ichor-rats-spread',       NULL, 1,  400, 'biohazard'),
    ('phyrexia-story-v1',  1, 'Return 2+ artifacts with Glissa, the Traitor, or put 4+ +1/+1 counters with Ezuri, Claw of Progress in one game',        'native:story:phyrexia-fallen-champions',        NULL, 1,  500, 'skull-crossbones'),
    ('phyrexia-story-v1',  2, 'Survive at 0 or less life with Phyrexian Unlife, or kill 4+ creatures with Black Sun''s Zenith (X = 3+)',                'native:story:phyrexia-unlife-black-sun',        NULL, 1,  600, 'sun'),
    ('phyrexia-story-v1',  3, 'Force 3+ sacrifices with Phyrexian Obliterator, or deal 4+ poison with Blightsteel Colossus or Skithiryx',               'native:story:phyrexia-core-horrors',            NULL, 1,  700, 'skull-crossbones'),
    ('phyrexia-story-v1',  4, 'Trigger Vorinclex, Voice of Hunger 3+ times in one turn, or attack with 3+ creatures under Urabrask the Hidden',         'native:story:phyrexia-vorinclex-urabrask',      NULL, 1,  800, 'flame'),
    ('phyrexia-story-v1',  5, 'Draw 7 cards with Jin-Gitaxias, Core Augur, or reanimate 2+ creatures with Sheoldred, Whispering One in one game',       'native:story:phyrexia-jin-sheoldred',           NULL, 1,  900, 'eye'),
    ('phyrexia-story-v1',  6, 'Kill 2+ creatures with Elesh Norn, Grand Cenobite''s -2/-2, or deal 12+ combat damage with creatures she boosts',        'native:story:phyrexia-grand-cenobite',          NULL, 1, 1000, 'crown'),
    ('phyrexia-story-v1',  7, 'Proliferate 6+ counters total in one game with Atraxa, Praetors'' Voice''s end step trigger',                            'native:story:phyrexia-atraxa-praetors-voice',   NULL, 1, 1100, 'feather'),
    ('phyrexia-story-v1',  8, 'Place 6+ counters in one turn with Vorinclex, Monstrous Raider, or draw with Cosmos Elixir alongside him',               'native:story:phyrexia-kaldheim-vorinclex',      NULL, 1, 1200, 'gem'),
    ('phyrexia-story-v1',  9, 'Copy 2+ artifact, instant, or sorcery spells in one game with Jin-Gitaxias, Progress Tyrant',                            'native:story:phyrexia-kamigawa-jin-gitaxias',   NULL, 1, 1300, 'sparkles'),
    ('phyrexia-story-v1', 10, 'Cast 2+ spells from your library via The Reality Chip, or copy a permanent with Tamiyo, Compleated Sage''s -X',          'native:story:phyrexia-reality-chip-tamiyo',     NULL, 1, 1400, 'book'),
    ('phyrexia-story-v1', 11, 'Play 3+ cards exiled by Urabrask, Heretic Praetor in one game',                                                          'native:story:phyrexia-capenna-urabrask',        NULL, 1, 1500, 'bolt'),
    ('phyrexia-story-v1', 12, 'Create Ajani, Sleeper Agent''s -6 emblem and give opponents 4+ poison counters with it in one game',                     'native:story:phyrexia-ajani-sleeper-agent',     NULL, 1, 1600, 'shield'),
    ('phyrexia-story-v1', 13, 'Drain opponents for 12+ life with Sheoldred, the Apocalypse in one game',                                                'native:story:phyrexia-sheoldred-apocalypse',    NULL, 1, 1700, 'droplet'),
    ('phyrexia-story-v1', 14, 'Deal 10+ damage in one turn with All Will Be One, or create 6+ tokens in one turn with Mondrak, Glory Dominus',          'native:story:phyrexia-all-will-be-one-mondrak', NULL, 1, 1800, 'flame'),
    ('phyrexia-story-v1', 15, 'Trigger 6+ enters abilities in one turn while controlling Elesh Norn, Mother of Machines',                               'native:story:phyrexia-mother-of-machines',      NULL, 1, 1900, 'cog'),
    ('phyrexia-story-v1', 16, 'Put 4+ cards into your hand with Atraxa, Grand Unifier, or give 9+ poison via Vraska, Betrayal''s Sting''s -9',          'native:story:phyrexia-grand-unifier-vraska',    NULL, 1, 2050, 'swords'),
    ('phyrexia-story-v1', 17, 'Resolve Breach the Multiverse and put creatures or planeswalkers with total mana value 10+ into play',                   'native:story:phyrexia-breach-the-multiverse',   NULL, 1, 2200, 'sparkles'),
    ('phyrexia-story-v1', 18, 'Transform any March of the Machine Praetor into its Saga and complete its Chapter III',                                  'native:story:phyrexia-praetor-saga-ch3',        NULL, 1, 2350, 'scroll'),
    ('phyrexia-story-v1', 19, 'Put 3+ Praetors onto the battlefield with Realmbreaker, the Invasion Tree and win that game',                            'native:story:phyrexia-realmbreaker-finale-win', NULL, 1, 3000, 'trophy-star')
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
