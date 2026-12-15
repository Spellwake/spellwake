-- Lock Sorin Markov Character Story League Milestone (#46):
--   Lord of Innistrad (sorin-story-v1): 12d · 1,500 buy-in · 12 steps · 24,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'sorin-story-v1',
  'Lord of Innistrad',
  '!"Sorin, Lord of Innistrad" game:paper',
  'droplet',
  1500,
  12,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 46. Lord of Innistrad (sorin-story-v1): 12d · 1,500 buy-in · 12 steps · 24,000 total
    ('sorin-story-v1',  0, 'Transform Sorin of House Markov into Sorin, Ravenous Neonate while controlling Edgar Markov or Shilgengar',             'native:story:sorin-transform-ravenous-neonate', NULL, 1,  600, 'droplet'),
    ('sorin-story-v1',  1, 'Put a Vampire with mana value 5+ from your hand onto the battlefield with Sorin, Imperious Bloodlord''s -3',           'native:story:sorin-imperious-bloodlord-cheat-5',NULL, 1,  850, 'crown'),
    ('sorin-story-v1',  2, 'Activate Eye of Ugin''s {7} ability while controlling a Sorin, a Nahiri, and an Ugin',                                'native:story:sorin-eye-of-ugin-the-three',      NULL, 1, 1100, 'eye'),
    ('sorin-story-v1',  3, 'Put an Avacyn creature onto the battlefield with The Creation of Avacyn Ch. III',                                          'native:story:sorin-creation-of-avacyn',         NULL, 1, 1400, 'feather'),
    ('sorin-story-v1',  4, 'Exile a Nahiri creature (e.g. Nahiri, Forged in Fury) with Helvault',                                                     'native:story:sorin-helvault-seal-nahiri',       NULL, 1, 1700, 'ban'),
    ('sorin-story-v1',  5, 'Drop an opponent from 11+ to 10 life with Sorin Markov''s -3 and reduce them to 0 or less life with Sorin''s Vengeance','native:story:sorin-markov-ten-vengeance',     NULL, 1, 1900, 'skull-crossbones'),
    ('sorin-story-v1',  6, 'Return 2+ creatures or planeswalkers to the battlefield under your control with Sorin, Lord of Innistrad''s -6',      'native:story:sorin-lord-of-innistrad-ult',      NULL, 1, 2100, 'ghost'),
    ('sorin-story-v1',  7, 'Return an Ugin from your graveyard with Haven of the Spirit Dragon',                                                      'native:story:sorin-tarkir-haven-ugin',          NULL, 1, 2400, 'dragon'),
    ('sorin-story-v1',  8, 'Transform Archangel Avacyn into Avacyn, the Purifier, then exile her with Anguished Unmaking',                            'native:story:sorin-anguished-unmaking-avacyn',  NULL, 1, 2650, 'heart-crack'),
    ('sorin-story-v1',  9, 'Drain 5+ life with Sorin, Grim Nemesis''s +1 and kill a Nahiri planeswalker with his -X in one game',                 'native:story:sorin-grim-nemesis-duel',          NULL, 1, 2900, 'swords'),
    ('sorin-story-v1', 10, 'Resolve Single Combat keeping Sorin, Vengeful Bloodlord (3+ sacrificed) and reanimate a creature with his -X',        'native:story:sorin-single-combat-vengeful',     NULL, 1, 3100, 'shield'),
    ('sorin-story-v1', 11, 'Deal 13 damage with Sorin the Mirthless''s -7 controlling an Edgar, Olivia, or Wedding Announcement, and win',        'native:story:sorin-crimson-vow-finale-win',     NULL, 1, 3300, 'trophy-star')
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
