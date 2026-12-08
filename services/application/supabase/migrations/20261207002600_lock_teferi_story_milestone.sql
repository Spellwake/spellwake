-- Lock Teferi Character Story League Milestone (#44):
--   Master of Time (teferi-story-v1): 14d · 1,500 buy-in · 14 steps · 28,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'teferi-story-v1',
  'Master of Time',
  '!"Teferi, Hero of Dominaria" game:paper',
  'hourglass',
  1500,
  14,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 44. Master of Time (teferi-story-v1): 14d · 1,500 buy-in · 14 steps · 28,000 total
    ('teferi-story-v1',  0, 'Counter a spell with Disruptive Student while controlling a Barrin, Urza, Jhoira, or Karn',                              'native:story:teferi-disruptive-student',        NULL, 1,  600, 'ban'),
    ('teferi-story-v1',  1, 'Phase Teferi''s Isle out and back in, then untap it with a Teferi planeswalker to tap it for {U}{U} twice in one turn', 'native:story:teferi-isle-double-tap',          NULL, 1,  850, 'water'),
    ('teferi-story-v1',  2, 'Create Teferi, Temporal Archmage''s -10 emblem and activate 2+ planeswalker loyalty abilities on opponents'' turns',     'native:story:teferi-temporal-archmage-emblem',  NULL, 1, 1100, 'sparkles'),
    ('teferi-story-v1',  3, 'Phase out 3+ creatures with Teferi''s Protection in the same turn a spell or ability destroys or exiles 4+ creatures',    'native:story:teferi-protection-dodge-wipe',     NULL, 1, 1350, 'shield'),
    ('teferi-story-v1',  4, 'Drop your own Teferi planeswalker''s loyalty to 0 and cast Teferi, Mage of Zhalfir in the same turn',                   'native:story:teferi-sacrifice-spark-mortal',    NULL, 1, 1600, 'wand-sparkles'),
    ('teferi-story-v1',  5, 'While controlling Teferi, Mage of Zhalfir and a Jhoira or Karn, cast a Teferi planeswalker',                            'native:story:teferi-reclaim-spark',             NULL, 1, 1800, 'bolt'),
    ('teferi-story-v1',  6, 'Search for Teferi, Timebender with Niambi, Faithful Healer, cast him, and win that game',                               'native:story:teferi-niambi-timebender-win',     NULL, 1, 2000, 'heart'),
    ('teferi-story-v1',  7, 'Create Teferi, Hero of Dominaria''s -8 emblem and exile 5+ opponent permanents with it in one game',                    'native:story:teferi-hero-emblem-exile-5',       NULL, 1, 2200, 'crown'),
    ('teferi-story-v1',  8, 'With Oath of Teferi out, activate a Teferi planeswalker''s ability and then its ultimate (-7+) in the same turn',         'native:story:teferi-oath-double-into-ult',      NULL, 1, 2400, 'star'),
    ('teferi-story-v1',  9, 'Use Teferi, Time Raveler''s +1 and cast Time Wipe on an opponent''s turn to bounce your creature and destroy 4+ creatures','native:story:teferi-time-raveler-instant-wipe', NULL, 1, 2600, 'hourglass'),
    ('teferi-story-v1', 10, 'Activate Teferi, Master of Time on 3+ opponents'' turns in one game, then activate his -10 for two extra turns',        'native:story:teferi-master-of-time-ult',        NULL, 1, 2750, 'clock'),
    ('teferi-story-v1', 11, 'Untap The Celestus with Teferi, Who Slows the Sunset''s +1 and shift Day/Night with The Celestus 3+ times in one game', 'native:story:teferi-celestus-slow-sunset',      NULL, 1, 2850, 'sun'),
    ('teferi-story-v1', 12, 'Play 3+ cards exiled with The Temporal Anchor in one game while controlling Teferi, Temporal Pilgrim',                  'native:story:teferi-temporal-anchor-pilgrim',   NULL, 1, 2900, 'anchor'),
    ('teferi-story-v1', 13, 'Cast Invasion of New Phyrexia (X = 4+), defeat it for Teferi Akosa of Zhalfir, make his -2 Knight emblem, and win',     'native:story:teferi-akosa-zhalfir-returns-win', NULL, 1, 3000, 'trophy-star')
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
