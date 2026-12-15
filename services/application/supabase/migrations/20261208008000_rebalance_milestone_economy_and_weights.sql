-- Rebalance milestone economy across all 51 active tracks:
--   1. Fix offer_weight coverage gap on #45-#51 (Story = 200, Grand Saga = 175, 20-step Chase Epics = 150).
--   2. Tier buy-in coins under 2k for normal stories (1,500 / 1,650 / 1,800), 2,000 for 20-step Chase Epics,
--      and 2,500 max for alt-win-cons-v1.
--   3. Re-anchor 20-step Chase Epics (yawgmoth, eldrazi, phyrexia) to 38,000 total (5,000 finale),
--      fix inverted Story finale hierarchy (3,700 -> 4,000 -> 4,200 -> 4,500 -> 5,000),
--      trim nahiri-story-v1 to 18,000, buff draft-specialist-v1 to 20,000 (7,500 trophy),
--      and tune alt-win-cons-v1 to 55,000 total (7,500 finale) on a 16d clock.
--   4. Preserve tight thematic durations (storm 4d, compleation 3d, 20-step epics 16d).

BEGIN;

-- 1. Rarity offer_weight alignment for #45-#51 + Teferi Grand Saga tier (guarded for migration ordering).
DO $$
BEGIN
  IF EXISTS (
    SELECT 1
    FROM information_schema.columns
    WHERE table_schema = 'app'
      AND table_name = 'milestone_definition'
      AND column_name = 'offer_weight'
  ) THEN
    UPDATE app.milestone_definition
    SET offer_weight = CASE key
      WHEN 'sorin-story-v1'    THEN 200
      WHEN 'karn-story-v1'     THEN 200
      WHEN 'dack-story-v1'     THEN 200
      WHEN 'teferi-story-v1'   THEN 175
      WHEN 'urza-story-v1'     THEN 175
      WHEN 'yawgmoth-story-v1' THEN 150
      WHEN 'eldrazi-story-v1'  THEN 150
      WHEN 'phyrexia-story-v1' THEN 150
      ELSE offer_weight
    END
    WHERE key IN (
      'sorin-story-v1',
      'karn-story-v1',
      'dack-story-v1',
      'teferi-story-v1',
      'urza-story-v1',
      'yawgmoth-story-v1',
      'eldrazi-story-v1',
      'phyrexia-story-v1'
    );
  END IF;
END $$;

-- 2. Tiered buy-ins (under 2k for normal stories, 2,000 for 20-step Chase Epics, 2,500 max for alt-win-cons).
UPDATE app.milestone_definition
SET buy_in_coins = CASE key
  WHEN 'liliana-story-v1'  THEN 1500
  WHEN 'elspeth-story-v1'  THEN 1500
  WHEN 'chandra-story-v1'  THEN 1500
  WHEN 'nissa-story-v1'    THEN 1500
  WHEN 'nahiri-story-v1'   THEN 1500
  WHEN 'dack-story-v1'     THEN 1500
  WHEN 'jace-story-v1'     THEN 1650
  WHEN 'bolas-story-v1'    THEN 1650
  WHEN 'sorin-story-v1'    THEN 1650
  WHEN 'karn-story-v1'     THEN 1650
  WHEN 'teferi-story-v1'   THEN 1800
  WHEN 'urza-story-v1'     THEN 1800
  WHEN 'yawgmoth-story-v1' THEN 2000
  WHEN 'eldrazi-story-v1'  THEN 2000
  WHEN 'phyrexia-story-v1' THEN 2000
  WHEN 'alt-win-cons-v1'   THEN 2500
  ELSE buy_in_coins
END
WHERE key IN (
  'liliana-story-v1', 'elspeth-story-v1', 'chandra-story-v1',
  'nissa-story-v1', 'nahiri-story-v1', 'dack-story-v1',
  'jace-story-v1', 'bolas-story-v1', 'sorin-story-v1', 'karn-story-v1',
  'teferi-story-v1', 'urza-story-v1',
  'yawgmoth-story-v1', 'eldrazi-story-v1', 'phyrexia-story-v1',
  'alt-win-cons-v1'
);

-- Tune alt-win-cons-v1 clock to 16d (still tight for 33 unique alt-win-con wins).
UPDATE app.milestone_definition
SET duration_days = 16
WHERE key = 'alt-win-cons-v1';

-- 3. Rebalanced step reward curves (monotonic finale hierarchy: 3,700 -> 4,000 -> 4,200 -> 4,500 -> 5,000 -> 7,500).
WITH curve(def_key, step_index, reward_coins) AS (
  VALUES
    -- Nahiri (9 steps, 18,000 total, 3,700 finale)
    ('nahiri-story-v1', 0,  600), ('nahiri-story-v1', 1,  900), ('nahiri-story-v1', 2, 1200),
    ('nahiri-story-v1', 3, 1500), ('nahiri-story-v1', 4, 1800), ('nahiri-story-v1', 5, 2200),
    ('nahiri-story-v1', 6, 2700), ('nahiri-story-v1', 7, 3400), ('nahiri-story-v1', 8, 3700),

    -- Draft Specialist (7 steps, 20,000 total, 7,500 Draft Trophy finale)
    ('draft-specialist-v1', 0,  750), ('draft-specialist-v1', 1, 1100), ('draft-specialist-v1', 2, 1550),
    ('draft-specialist-v1', 3, 2100), ('draft-specialist-v1', 4, 2900), ('draft-specialist-v1', 5, 4100),
    ('draft-specialist-v1', 6, 7500),

    -- Teferi (14 steps, 28,000 total, 4,200 finale)
    ('teferi-story-v1',  0,  600), ('teferi-story-v1',  1,  800), ('teferi-story-v1',  2, 1000),
    ('teferi-story-v1',  3, 1200), ('teferi-story-v1',  4, 1400), ('teferi-story-v1',  5, 1600),
    ('teferi-story-v1',  6, 1800), ('teferi-story-v1',  7, 2000), ('teferi-story-v1',  8, 2200),
    ('teferi-story-v1',  9, 2400), ('teferi-story-v1', 10, 2600), ('teferi-story-v1', 11, 2900),
    ('teferi-story-v1', 12, 3300), ('teferi-story-v1', 13, 4200),

    -- Urza (16 steps, 32,000 total, 4,500 finale)
    ('urza-story-v1',  0,  600), ('urza-story-v1',  1,  800), ('urza-story-v1',  2, 1000),
    ('urza-story-v1',  3, 1200), ('urza-story-v1',  4, 1400), ('urza-story-v1',  5, 1550),
    ('urza-story-v1',  6, 1700), ('urza-story-v1',  7, 1850), ('urza-story-v1',  8, 2000),
    ('urza-story-v1',  9, 2150), ('urza-story-v1', 10, 2300), ('urza-story-v1', 11, 2450),
    ('urza-story-v1', 12, 2600), ('urza-story-v1', 13, 2800), ('urza-story-v1', 14, 3100),
    ('urza-story-v1', 15, 4500)
)
UPDATE app.milestone_step_definition s
SET reward_coins = c.reward_coins
FROM curve c
JOIN app.milestone_definition d ON d.key = c.def_key
WHERE s.milestone_definition_id = d.id
  AND s.step_index = c.step_index;

-- 12-step Stories (Jace, Bolas, Sorin, Karn): 24,000 total, 4,000 finale.
WITH curve12(step_index, reward_coins) AS (
  VALUES
    ( 0,  600), ( 1,  850), ( 2, 1100), ( 3, 1350), ( 4, 1600), ( 5, 1850),
    ( 6, 2050), ( 7, 2250), ( 8, 2500), ( 9, 2750), (10, 3100), (11, 4000)
)
UPDATE app.milestone_step_definition s
SET reward_coins = c.reward_coins
FROM curve12 c
JOIN app.milestone_definition d
  ON d.key IN ('jace-story-v1', 'bolas-story-v1', 'sorin-story-v1', 'karn-story-v1')
WHERE s.milestone_definition_id = d.id
  AND s.step_index = c.step_index;

-- 20-step Chase Epics (Yawgmoth, Eldrazi, New Phyrexia): 38,000 total, 5,000 finale.
WITH curve20(step_index, reward_coins) AS (
  VALUES
    ( 0,  500), ( 1,  600), ( 2,  700), ( 3,  800), ( 4,  950),
    ( 5, 1100), ( 6, 1250), ( 7, 1400), ( 8, 1550), ( 9, 1700),
    (10, 1850), (11, 2000), (12, 2150), (13, 2300), (14, 2450),
    (15, 2600), (16, 2750), (17, 2950), (18, 3400), (19, 5000)
)
UPDATE app.milestone_step_definition s
SET reward_coins = c.reward_coins
FROM curve20 c
JOIN app.milestone_definition d
  ON d.key IN ('yawgmoth-story-v1', 'eldrazi-story-v1', 'phyrexia-story-v1')
WHERE s.milestone_definition_id = d.id
  AND s.step_index = c.step_index;

-- Alt Win Cons (33 steps, 55,000 total, 7,500 finale, still #1 most profitable).
WITH curve_alt(step_index, reward_coins) AS (
  VALUES
    ( 0,  350), ( 1,  400), ( 2,  450), ( 3,  500), ( 4,  550), ( 5,  600),
    ( 6,  650), ( 7,  700), ( 8,  750), ( 9,  800), (10,  850), (11,  900),
    (12,  950), (13, 1000), (14, 1050), (15, 1100), (16, 1150), (17, 1250),
    (18, 1350), (19, 1450), (20, 1550), (21, 1650), (22, 1750), (23, 1900),
    (24, 2050), (25, 2200), (26, 2350), (27, 2600), (28, 2900), (29, 3200),
    (30, 3900), (31, 4650), (32, 7500)
)
UPDATE app.milestone_step_definition s
SET reward_coins = c.reward_coins
FROM curve_alt c
JOIN app.milestone_definition d ON d.key = 'alt-win-cons-v1'
WHERE s.milestone_definition_id = d.id
  AND s.step_index = c.step_index;

COMMIT;
