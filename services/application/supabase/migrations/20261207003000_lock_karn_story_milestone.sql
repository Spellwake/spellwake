-- Lock Karn Character Story League Milestone (#47):
--   The Silver Golem (karn-story-v1): 12d · 1,500 buy-in · 12 steps · 24,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'karn-story-v1',
  'The Silver Golem',
  '!"Karn Liberated" game:paper',
  'cog',
  1500,
  12,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 47. The Silver Golem (karn-story-v1): 12d · 1,500 buy-in · 12 steps · 24,000 total
    ('karn-story-v1',  0, 'Block a creature with Karn, Silver Golem (triggering his -4/+4 wall) and animate an artifact with his {1}',         'native:story:karn-silver-golem-pacifist',    NULL, 1,  600, 'shield'),
    ('karn-story-v1',  1, 'Copy 2+ instant or sorcery spells with Mirari in one game while controlling a Karn',                                  'native:story:karn-mirari-copy-spells',       NULL, 1,  850, 'sparkles'),
    ('karn-story-v1',  2, 'Turn an opponent''s nonartifact permanent into an artifact and steal it with Memnarch''s {3}{U} ability',             'native:story:karn-memnarch-steal',           NULL, 1, 1100, 'cog'),
    ('karn-story-v1',  3, 'Deal 6+ poison counters with a creature enchanted by Glistening Oil or stolen by Corrupted Conscience',               'native:story:karn-glistening-oil-poison',    NULL, 1, 1400, 'biohazard'),
    ('karn-story-v1',  4, 'Have Venser, the Sojourner die while controlling Melira and a Karn, or cast Karn Liberated the turn Venser dies',     'native:story:karn-venser-sacrifice',         NULL, 1, 1700, 'heart-crack'),
    ('karn-story-v1',  5, 'Restart the game with Karn Liberated''s -14, putting 2+ exiled permanents onto the battlefield',                      'native:story:karn-liberated-restart',        NULL, 1, 1900, 'hourglass'),
    ('karn-story-v1',  6, 'Take an extra turn with Karn''s Temporal Sundering while controlling a Karn alongside Teferi or Jhoira',              'native:story:karn-temporal-sundering',       NULL, 1, 2100, 'clock'),
    ('karn-story-v1',  7, 'Proliferate 5+ counters in one activation of Karn''s Bastion while controlling a Karn planeswalker',                  'native:story:karn-bastion-proliferate',      NULL, 1, 2400, 'castle'),
    ('karn-story-v1',  8, 'Create 4+ Powerstones with Karn, Living Legacy and deal 5+ damage with his -7 emblem in one game',                    'native:story:karn-living-legacy-powerstones',NULL, 1, 2650, 'gem'),
    ('karn-story-v1',  9, 'Destroy 7+ nonland permanents at once with Karn''s Sylex',                                                            'native:story:karn-sylex-wipe',               NULL, 1, 2900, 'flame'),
    ('karn-story-v1', 10, 'Destroy or exile any Elesh Norn using a Karn permanent, Karn emblem, Karn''s Sylex, or Mirrodin Avenged',            'native:story:karn-mirrodin-avenged-norn',    NULL, 1, 3100, 'swords'),
    ('karn-story-v1', 11, 'Add 8+ {C} from Karn, Legacy Reforged''s upkeep trigger, hit an opponent for 8+ with him, and win',                   'native:story:karn-legacy-reforged-win',      NULL, 1, 3300, 'trophy-star')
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
