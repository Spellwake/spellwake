-- Lock in the hand-crafted "Red Deck Wins" milestone (4 days, 1,000 buy-in, 8,500 total payout)
-- and retire legacy `red-fury` (`active = false`) without mutating any active player milestones.

BEGIN;

-- Retire legacy Red Mastery cleanly (existing holders keep their exact steps & timer).
UPDATE app.milestone_definition
SET active = false
WHERE key = 'red-fury';

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'red-deck-wins-v1',
  'Red Deck Wins',
  '!"Lightning Bolt" game:paper',
  'fire-flame-curved',
  1000,
  4,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH def AS (
  SELECT id FROM app.milestone_definition WHERE key = 'red-deck-wins-v1'
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key
)
SELECT def.id, v.step_index, v.objective_text, v.fact_kind, v.fact_subject, v.target, v.reward_coins, v.icon_key
FROM def
CROSS JOIN (VALUES
  (0, 'Cast 40 Red spells',                                                'native:cast-color:r',                         NULL,           40,  350, 'fire'),
  (1, 'Cast Lightning Bolt 12 times',                                      'native:cast-card:lightning-bolt',             'Lightning Bolt', 12, 450, 'bolt-lightning'),
  (2, 'Deal 150 combat damage',                                            'native:combat-damage',                        NULL,          150,  550, 'swords'),
  (3, 'Deal 80 noncombat damage',                                          'native:noncombat-damage',                     NULL,           80,  700, 'fire-flame-curved'),
  (4, 'Win with Blood Moon in play, or deal lethal with Price of Progress','native:win-blood-moon-or-price-of-progress',  NULL,            1, 1000, 'moon'),
  (5, 'Drop an opponent to 0 life on turn 3 or earlier',                   'native:win-zero-life-turn-3',                 NULL,            1, 1250, 'bolt'),
  (6, 'Drop an opponent to 0 life with 0 cards in hand',                   'native:win-zero-life-hellbent',               NULL,            1, 1700, 'hand-sparkles'),
  (7, 'Deal 40+ damage on turn 2',                                         'native:damage-40-on-turn-2',                  NULL,            1, 2500, 'explosion')
) AS v(step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key)
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

COMMIT;
