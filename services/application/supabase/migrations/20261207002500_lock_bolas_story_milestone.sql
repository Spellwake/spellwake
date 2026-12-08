-- Lock Nicol Bolas Character Story League Milestone (#43):
--   The Dragon-God (bolas-story-v1): 10d · 1,500 buy-in · 12 steps · 24,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'bolas-story-v1',
  'The Dragon-God',
  '!"Nicol Bolas, Dragon-God" game:paper',
  'dragon',
  1500,
  10,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 43. The Dragon-God (bolas-story-v1): 10d · 1,500 buy-in · 12 steps · 24,000 total
    ('bolas-story-v1',  0, 'Transform Nicol Bolas, the Ravager into Nicol Bolas, the Arisen',                                       'native:story:bolas-transform-ravager',           NULL, 1,  600, 'dragon'),
    ('bolas-story-v1',  1, 'Deal damage to an opponent with Nicol Bolas (1994) and force them to discard 3+ cards with its trigger','native:story:bolas-legends-discard-3',          NULL, 1,  850, 'cards'),
    ('bolas-story-v1',  2, 'Cast Conflux to find Nicol Bolas, Planeswalker (or Cruel Ultimatum) and cast it in the same game',      'native:story:bolas-conflux-cast',                NULL, 1, 1100, 'sparkles'),
    ('bolas-story-v1',  3, 'Kill an Ugin planeswalker with a Nicol Bolas ability or combat damage from a Nicol Bolas',              'native:story:bolas-kill-ugin',                   NULL, 1, 1400, 'swords'),
    ('bolas-story-v1',  4, 'Put a Nicol Bolas onto the battlefield with Planar Bridge while controlling a Tezzeret',                'native:story:bolas-planar-bridge-tezzeret',      NULL, 1, 1700, 'wand-sparkles'),
    ('bolas-story-v1',  5, 'Kill a God or a Gatewatch planeswalker (Gideon, Jace, Liliana, Chandra, or Nissa) with Hour of Devastation', 'native:story:bolas-hour-of-devastation',  NULL, 1, 1900, 'fire-flame-curved'),
    ('bolas-story-v1',  6, 'Reduce an opponent to 0 or less life with Torment of Hailfire (X = 10+) while controlling Nicol Bolas, God-Pharaoh', 'native:story:bolas-god-pharaoh-torment-10', NULL, 1, 2100, 'meteor'),
    ('bolas-story-v1',  7, 'Cast a Nicol Bolas card from the top of your library with Bolas''s Citadel',                            'native:story:bolas-citadel-topdeck',             NULL, 1, 2400, 'tombstone'),
    ('bolas-story-v1',  8, 'Resolve The Elderspell destroying 3+ planeswalkers to put 6+ loyalty counters onto Nicol Bolas, Dragon-God', 'native:story:bolas-elderspell-3',           NULL, 1, 2650, 'skull-crossbones'),
    ('bolas-story-v1',  9, 'Win a game with Nicol Bolas, Dragon-God''s -8 ability',                                                 'native:story:bolas-dragon-god-ult-win',          NULL, 1, 2900, 'crown'),
    ('bolas-story-v1', 10, 'Exile a Nicol Bolas with Ugin, the Spirit Dragon''s -X ability or Prison Realm',                        'native:story:bolas-sealed-meditation-realm',     NULL, 1, 3100, 'ban'),
    ('bolas-story-v1', 11, 'Return a Nicol Bolas from exile to the battlefield while controlling a Jace',                           'native:story:bolas-escape-with-jace',            NULL, 1, 3300, 'trophy-star')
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
