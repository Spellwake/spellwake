-- Fix Oath of the Walkers (remove specific Jace/Liliana of the Veil/Teferi step
-- in favor of a pure Planeswalker mechanical progression) and clarify Millstone's
-- ambiguous "Glimpse" shorthand to "Glimpse the Unthinkable" to match the Rust
-- tracker in `services/application/src/native_game/milestone_activity.rs`.
--
-- Follows milestone definition immutability (20261207001800): retires the 2 old
-- definitions (`active = false`) so active player runs finish untouched, inserts
-- versioned replacements preserving exact economy & `offer_weight`, and remaps
-- any unstarted daily offers onto the new versions.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Retire superseded definitions cleanly (active players stay untouched)
-- ---------------------------------------------------------------------------
UPDATE app.milestone_definition
SET active = false
WHERE key IN (
  'planeswalker-oath-v1',
  'millstone-v1',
  'counters-v1'
);

-- ---------------------------------------------------------------------------
-- 2. Insert versioned Milestone Definitions preserving exact economy & weights
-- ---------------------------------------------------------------------------
INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active, offer_weight
) VALUES
  ('planeswalker-oath-v2', 'Oath of the Walkers', '!"Jace, the Mind Sculptor" game:paper', 'hat-wizard', 1250, 10, false, true, 400),
  ('millstone-v2',         'Millstone',           '!"Glimpse the Unthinkable" game:paper', 'tornado',    1000,  7, false, true, 400),
  ('counters-v2',          'Counter Surge',       '!"The Ozolith" game:paper',             'gem',        1250,  7, false, true, 400)
ON CONFLICT (key) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 3. Insert locked sequential steps for both revised milestones
-- ---------------------------------------------------------------------------
WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- Oath of the Walkers (planeswalker-oath-v2): 10d · 1,250 buy-in · 8 steps · 12,000 total
    ('planeswalker-oath-v2', 0, 'Cast 12 Planeswalkers',                                                     'native:cast-type:planeswalker',         NULL, 12,  450, 'staff'),
    ('planeswalker-oath-v2', 1, 'Activate 40 loyalty abilities',                                             'native:loyalty-activated',              NULL, 40,  600, 'wand-magic-sparkles'),
    ('planeswalker-oath-v2', 2, 'Control 3+ Planeswalkers at once',                                          'native:control-3-planeswalkers',        NULL,  1,  800, 'hat-wizard'),
    ('planeswalker-oath-v2', 3, 'Activate 5+ loyalty abilities in one turn',                                 'native:loyalty-5-single-turn',          NULL,  1, 1000, 'sparkles'),
    ('planeswalker-oath-v2', 4, 'Activate a -6 or greater loyalty ability 3 times',                           'native:loyalty-ultimate-6-plus',        NULL,  3, 1400, 'explosion'),
    ('planeswalker-oath-v2', 5, 'Earn 2+ emblems in a single game',                                          'native:emblems-2-single-game',          NULL,  1, 1850, 'medal'),
    ('planeswalker-oath-v2', 6, 'Activate a -6 or greater ability on the same Planeswalker 3 times in one game', 'native:same-walker-ult-3-single-game', NULL,  1, 2400, 'crystal-ball'),
    ('planeswalker-oath-v2', 7, 'Win with 5+ Planeswalkers in play',                                         'native:win-nonconcede-5-planeswalkers', NULL,  1, 3500, 'trophy-star'),

    -- Millstone (millstone-v2): 7d · 1,000 buy-in · 7 steps · 11,000 total
    ('millstone-v2', 0, 'Mill 120 opponent cards',                                                           'native:mill-opponent',                  NULL, 120,  400, 'tornado'),
    ('millstone-v2', 1, 'Cast Glimpse the Unthinkable, Archive Trap, or Maddening Cacophony 8 times',        'native:cast-mill-staple',               NULL,   8,  550, 'cards-blank'),
    ('millstone-v2', 2, 'Mill 20+ opponent cards in one turn 3 times',                                       'native:mill-20-single-turn',            NULL,   3,  850, 'wind'),
    ('millstone-v2', 3, 'Deck out 3 opponents',                                                              'native:win-deck-out',                   NULL,   3, 1250, 'ghost'),
    ('millstone-v2', 4, 'Deck out an opponent with 0 combat damage',                                         'native:win-deck-out-zero-combat',       NULL,   1, 1750, 'hand-sparkles'),
    ('millstone-v2', 5, 'Mill 50+ opponent cards in one turn',                                               'native:mill-50-single-turn',            NULL,   1, 2400, 'explosion'),
    ('millstone-v2', 6, 'Deck out an opponent on turn 3 or earlier',                                         'native:win-deck-out-turn-3',            NULL,   1, 3800, 'crown'),

    -- Counter Surge (counters-v2): 7d · 1,250 buy-in · 8 steps · 13,500 total
    ('counters-v2', 0, 'Put 40 counters on permanents',                                                      'native:counters-placed',                NULL, 40,  400, 'gem'),
    ('counters-v2', 1, 'Put 15+ counters on permanents in one turn 2 times',                                 'native:counters-15-single-turn',        NULL,  2,  550, 'sparkles'),
    ('counters-v2', 2, 'Cast Hardened Scales, The Ozolith, or Walking Ballista 8 times',                      'native:cast-counters-staple',           NULL,  8,  800, 'cubes'),
    ('counters-v2', 3, 'Put 25+ counters on permanents in a single turn',                                    'native:counters-25-single-turn',        NULL,  1, 1250, 'bolt'),
    ('counters-v2', 4, 'Control a permanent with 50+ counters on it',                                        'native:permanent-50-counters',          NULL,  1, 1600, 'burst'),
    ('counters-v2', 5, 'Control 100+ total counters across your permanents at once',                         'native:board-100-counters',             NULL,  1, 1900, 'layer-group'),
    ('counters-v2', 6, 'Activate a -6 or greater ability on the same Planeswalker 3 times in one game',      'native:same-walker-ult-3-single-game',  NULL,  1, 2800, 'hat-wizard'),
    ('counters-v2', 7, 'Win a game controlling a permanent with 1,000+ counters',                            'native:win-permanent-1000-counters',    NULL,  1, 4200, 'trophy-star')
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key
)
SELECT d.id, s.step_index, s.objective_text, s.fact_kind, s.fact_subject, s.target, s.reward_coins, s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 4. Remap any unstarted daily offers from retired keys onto the new versions
-- ---------------------------------------------------------------------------
UPDATE app.account_milestone_daily_offer o
SET milestone_definition_id = new_d.id
FROM (
  VALUES
    ('planeswalker-oath-v1', 'planeswalker-oath-v2'),
    ('millstone-v1',         'millstone-v2'),
    ('counters-v1',          'counters-v2')
) AS map(old_key, new_key)
JOIN app.milestone_definition old_d ON old_d.key = map.old_key
JOIN app.milestone_definition new_d ON new_d.key = map.new_key
WHERE o.milestone_definition_id = old_d.id
  AND o.started_at IS NULL
  AND NOT EXISTS (
    SELECT 1 FROM app.account_milestone_daily_offer dup
    WHERE dup.account_id = o.account_id
      AND dup.utc_day = o.utc_day
      AND dup.milestone_definition_id = new_d.id
  );

COMMIT;
