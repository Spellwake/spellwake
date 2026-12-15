-- Lock Dack Fayden Character Story League Milestone (#51):
--   The Greatest Thief in the Multiverse (dack-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'dack-story-v1',
  'The Greatest Thief in the Multiverse',
  '!"Dack Fayden" game:paper',
  'sparkles',
  1500,
  10,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 51. The Greatest Thief in the Multiverse (dack-story-v1): 10d · 1,500 buy-in · 10 steps · 20,000 total
    ('dack-story-v1', 0, 'Activate Dack Fayden''s +1 ability twice in one game and discard 2+ artifacts to it',                                'native:story:dack-psychometry-loot',          NULL, 1,  600, 'sparkles'),
    ('dack-story-v1', 1, 'Gain control of an opponent''s artifact with Dack Fayden''s -2',                                                      'native:story:dack-paliano-heist',             NULL, 1,  900, 'gem'),
    ('dack-story-v1', 2, 'Cast Faithless Looting from your hand and for its Flashback cost in the same game while controlling Dack Fayden',     'native:story:dack-faithless-looting-flashback',NULL, 1, 1200, 'scroll'),
    ('dack-story-v1', 3, 'Target an opponent with Dack Fayden''s +1 while controlling Notion Thief to steal 2+ draws and force 2 discards',     'native:story:dack-notion-thief-heist',        NULL, 1, 1500, 'eye'),
    ('dack-story-v1', 4, 'Steal 2+ opponent artifacts in one game with Dack Fayden''s -2',                                                      'native:story:dack-double-artifact-heist',     NULL, 1, 1800, 'swords'),
    ('dack-story-v1', 5, 'Become the Monarch while controlling Dack Fayden and draw 2+ Monarch end-step cards in one game',                     'native:story:dack-take-the-crown',            NULL, 1, 2100, 'crown'),
    ('dack-story-v1', 6, 'Control Dack Fayden and Ashiok, Nightmare Weaver, and either steal a creature with Ashiok''s -X or exile 9+ cards',   'native:story:dack-ashiok-nightmare-heist',    NULL, 1, 2400, 'ghost'),
    ('dack-story-v1', 7, 'Cast 3+ spells from your graveyard with Underworld Breach in one turn while controlling Dack Fayden',                  'native:story:dack-underworld-breach-escape',  NULL, 1, 2700, 'flame'),
    ('dack-story-v1', 8, 'Resolve Spark Harvest destroying a planeswalker (yours or an opponent''s) while controlling Dack Fayden, then win',   'native:story:dack-war-spark-harvest',         NULL, 1, 3100, 'skull-crossbones'),
    ('dack-story-v1', 9, 'Create Dack Fayden''s -6 emblem, steal 2+ opponent permanents with its trigger, and win that game',                   'native:story:dack-emblem-grand-heist-win',    NULL, 1, 3700, 'trophy-star')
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
