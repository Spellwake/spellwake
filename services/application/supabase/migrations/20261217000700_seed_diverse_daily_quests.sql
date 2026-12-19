BEGIN;

-- Expand the daily quest seed pool beyond the 3 initial test families
-- (cast-black-or-green, cast-red-or-green, play-lands) using native-milestone-v1
-- fact kinds already emitted by the engine and formatted by the client.
-- Ensures initial daily assignments and daily swaps always draw distinct
-- objective families (12 distinct fact_kind families total).
INSERT INTO app.quest_definition_revision (
  definition_key,
  revision,
  objective_ref,
  target,
  reward_coins,
  fact_kind,
  fact_schema_revision,
  objective_qualification_ref,
  reroll_enabled
) VALUES
  ('cast-spell-20',              'v1', 'native:cast-any',                 20, 500, 'native:cast-any',                 'native-milestone-v1', 'collection-milestone-v1/cast-spell-20',              true),
  ('cast-spell-30',              'v1', 'native:cast-any',                 30, 750, 'native:cast-any',                 'native-milestone-v1', 'collection-milestone-v1/cast-spell-30',              true),
  ('cast-creature-20',           'v1', 'native:cast-type:creature',       20, 500, 'native:cast-type:creature',       'native-milestone-v1', 'collection-milestone-v1/cast-creature-20',           true),
  ('cast-creature-30',           'v1', 'native:cast-type:creature',       30, 750, 'native:cast-type:creature',       'native-milestone-v1', 'collection-milestone-v1/cast-creature-30',           true),
  ('cast-instant-or-sorcery-15', 'v1', 'native:cast-instant-sorcery',     15, 500, 'native:cast-instant-sorcery',     'native-milestone-v1', 'collection-milestone-v1/cast-instant-or-sorcery-15', true),
  ('cast-instant-or-sorcery-25', 'v1', 'native:cast-instant-sorcery',     25, 750, 'native:cast-instant-sorcery',     'native-milestone-v1', 'collection-milestone-v1/cast-instant-or-sorcery-25', true),
  ('cast-multicolor-10',         'v1', 'native:cast-multicolor',          10, 500, 'native:cast-multicolor',          'native-milestone-v1', 'collection-milestone-v1/cast-multicolor-10',         true),
  ('cast-multicolor-15',         'v1', 'native:cast-multicolor',          15, 750, 'native:cast-multicolor',          'native-milestone-v1', 'collection-milestone-v1/cast-multicolor-15',         true),
  ('cast-opponent-turn-10',      'v1', 'native:cast-opponent-turn',       10, 500, 'native:cast-opponent-turn',       'native-milestone-v1', 'collection-milestone-v1/cast-opponent-turn-10',      true),
  ('cast-opponent-turn-15',      'v1', 'native:cast-opponent-turn',       15, 750, 'native:cast-opponent-turn',       'native-milestone-v1', 'collection-milestone-v1/cast-opponent-turn-15',      true),
  ('draw-card-30',               'v1', 'native:card-drawn',               30, 500, 'native:card-drawn',               'native-milestone-v1', 'collection-milestone-v1/draw-card-30',               true),
  ('draw-card-45',               'v1', 'native:card-drawn',               45, 750, 'native:card-drawn',               'native-milestone-v1', 'collection-milestone-v1/draw-card-45',               true),
  ('combat-damage-40',           'v1', 'native:combat-damage',            40, 500, 'native:combat-damage',            'native-milestone-v1', 'collection-milestone-v1/combat-damage-40',           true),
  ('combat-damage-60',           'v1', 'native:combat-damage',            60, 750, 'native:combat-damage',            'native-milestone-v1', 'collection-milestone-v1/combat-damage-60',           true),
  ('destroy-creature-10',        'v1', 'native:remove-opponent-creature', 10, 500, 'native:remove-opponent-creature', 'native-milestone-v1', 'collection-milestone-v1/destroy-creature-10',        true),
  ('destroy-creature-15',        'v1', 'native:remove-opponent-creature', 15, 750, 'native:remove-opponent-creature', 'native-milestone-v1', 'collection-milestone-v1/destroy-creature-15',        true),
  ('create-token-15',            'v1', 'native:token-created',            15, 500, 'native:token-created',            'native-milestone-v1', 'collection-milestone-v1/create-token-15',            true),
  ('create-token-25',            'v1', 'native:token-created',            25, 750, 'native:token-created',            'native-milestone-v1', 'collection-milestone-v1/create-token-25',            true)
ON CONFLICT (definition_key, revision) DO NOTHING;

COMMIT;
