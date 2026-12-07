BEGIN;

-- ============================================================================
-- League Milestones: Unified, Server-Authoritative Questline System
-- ============================================================================
-- Replaces localStorage prototyping and the standalone Welcome Milestone path
-- with one unified catalog, server-rolled daily 3-option offers, Postgres-
-- enforced 2-slot capacity, atomic coin buy-in & step reward ledger postings,
-- and strictly sequential (0-start) engine-fact progression.

CREATE TABLE IF NOT EXISTS app.milestone_definition (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  key text NOT NULL UNIQUE CHECK (char_length(trim(key)) BETWEEN 1 AND 64),
  title text NOT NULL CHECK (char_length(trim(title)) BETWEEN 1 AND 80),
  art_query text NOT NULL CHECK (char_length(trim(art_query)) BETWEEN 1 AND 160),
  icon_key text NOT NULL CHECK (char_length(trim(icon_key)) BETWEEN 1 AND 48),
  buy_in_coins numeric(78, 0) NOT NULL CHECK (buy_in_coins >= 0),
  duration_days integer NOT NULL CHECK (duration_days BETWEEN 1 AND 90),
  is_starter boolean NOT NULL DEFAULT false,
  active boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE TABLE IF NOT EXISTS app.milestone_step_definition (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  milestone_definition_id uuid NOT NULL REFERENCES app.milestone_definition(id) ON DELETE CASCADE,
  step_index integer NOT NULL CHECK (step_index >= 0),
  objective_text text NOT NULL CHECK (char_length(trim(objective_text)) BETWEEN 1 AND 120),
  fact_kind text NOT NULL CHECK (char_length(trim(fact_kind)) BETWEEN 1 AND 96),
  fact_subject text CHECK (fact_subject IS NULL OR char_length(trim(fact_subject)) BETWEEN 1 AND 96),
  target integer NOT NULL CHECK (target >= 1),
  reward_coins numeric(78, 0) NOT NULL CHECK (reward_coins >= 0),
  icon_key text NOT NULL CHECK (char_length(trim(icon_key)) BETWEEN 1 AND 48),
  UNIQUE (milestone_definition_id, step_index)
);

CREATE INDEX IF NOT EXISTS milestone_step_definition_def_idx
  ON app.milestone_step_definition (milestone_definition_id, step_index);

CREATE TABLE IF NOT EXISTS app.account_milestone (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  milestone_definition_id uuid NOT NULL REFERENCES app.milestone_definition(id) ON DELETE RESTRICT,
  source_day text NOT NULL CHECK (app.valid_utc_day(source_day)),
  status text NOT NULL CHECK (status IN ('active', 'completed', 'abandoned', 'expired')),
  buy_in_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  current_step_index integer NOT NULL DEFAULT 0 CHECK (current_step_index >= 0),
  current_step_progress integer NOT NULL DEFAULT 0 CHECK (current_step_progress >= 0),
  started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  expires_at timestamptz NOT NULL,
  ended_at timestamptz,
  CHECK (expires_at > started_at),
  CHECK ((status = 'active' AND ended_at IS NULL) OR (status <> 'active' AND ended_at IS NOT NULL))
);

CREATE INDEX IF NOT EXISTS account_milestone_account_status_idx
  ON app.account_milestone (account_id, status, started_at);

CREATE UNIQUE INDEX IF NOT EXISTS account_milestone_one_active_per_def
  ON app.account_milestone (account_id, milestone_definition_id)
  WHERE status = 'active';

CREATE TABLE IF NOT EXISTS app.account_milestone_daily_offer (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  utc_day text NOT NULL CHECK (app.valid_utc_day(utc_day)),
  slot_index integer NOT NULL CHECK (slot_index BETWEEN 0 AND 2),
  milestone_definition_id uuid NOT NULL REFERENCES app.milestone_definition(id) ON DELETE RESTRICT,
  started_at timestamptz,
  assignment_id uuid REFERENCES app.account_milestone(id) ON DELETE RESTRICT,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (account_id, utc_day, slot_index),
  UNIQUE (account_id, utc_day, milestone_definition_id)
);

CREATE INDEX IF NOT EXISTS account_milestone_daily_offer_day_idx
  ON app.account_milestone_daily_offer (account_id, utc_day, slot_index);

CREATE TABLE IF NOT EXISTS app.account_milestone_step_payout (
  account_milestone_id uuid NOT NULL REFERENCES app.account_milestone(id) ON DELETE RESTRICT,
  step_index integer NOT NULL CHECK (step_index >= 0),
  reward_coins numeric(78, 0) NOT NULL CHECK (reward_coins >= 0),
  operation_id uuid NOT NULL UNIQUE REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  source_fact_id uuid REFERENCES app.game_activity_fact(id) ON DELETE RESTRICT,
  awarded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (account_milestone_id, step_index)
);

-- ============================================================================
-- Row-Level Security & Immutability Triggers
-- ============================================================================

ALTER TABLE app.milestone_definition ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.milestone_definition FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.milestone_definition FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.milestone_definition TO service_role, authenticated;
DROP POLICY IF EXISTS milestone_definition_read ON app.milestone_definition;
CREATE POLICY milestone_definition_read ON app.milestone_definition
  FOR SELECT TO authenticated
  USING (active = true);

ALTER TABLE app.milestone_step_definition ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.milestone_step_definition FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.milestone_step_definition FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.milestone_step_definition TO service_role, authenticated;
DROP POLICY IF EXISTS milestone_step_definition_read ON app.milestone_step_definition;
CREATE POLICY milestone_step_definition_read ON app.milestone_step_definition
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.milestone_definition d
      WHERE d.id = milestone_definition_id AND d.active = true
    )
  );

ALTER TABLE app.account_milestone ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_milestone FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_milestone FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.account_milestone TO service_role, authenticated;
DROP POLICY IF EXISTS own_account_milestone_read ON app.account_milestone;
CREATE POLICY own_account_milestone_read ON app.account_milestone
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

ALTER TABLE app.account_milestone_daily_offer ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_milestone_daily_offer FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_milestone_daily_offer FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.account_milestone_daily_offer TO service_role, authenticated;
DROP POLICY IF EXISTS own_account_milestone_daily_offer_read ON app.account_milestone_daily_offer;
CREATE POLICY own_account_milestone_daily_offer_read ON app.account_milestone_daily_offer
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

ALTER TABLE app.account_milestone_step_payout ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_milestone_step_payout FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_milestone_step_payout FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.account_milestone_step_payout TO service_role, authenticated;
DROP POLICY IF EXISTS own_account_milestone_step_payout_read ON app.account_milestone_step_payout;
CREATE POLICY own_account_milestone_step_payout_read ON app.account_milestone_step_payout
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.account_milestone am
      WHERE am.id = account_milestone_id
        AND am.account_id = (SELECT app.current_account_id())
    )
  );

DROP TRIGGER IF EXISTS account_milestone_step_payout_immutable ON app.account_milestone_step_payout;
CREATE TRIGGER account_milestone_step_payout_immutable
  BEFORE UPDATE OR DELETE ON app.account_milestone_step_payout
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- Enforce max 2 active milestones per account at the database layer.
CREATE OR REPLACE FUNCTION app.check_account_milestone_capacity() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.status = 'active' THEN
    PERFORM pg_advisory_xact_lock(hashtextextended('milestone_cap:' || NEW.account_id::text, 0));
    IF (
      SELECT count(*)
      FROM app.account_milestone
      WHERE account_id = NEW.account_id
        AND status = 'active'
        AND id <> NEW.id
    ) >= 2 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'at most 2 active milestones allowed';
    END IF;
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS account_milestone_capacity_guard ON app.account_milestone;
CREATE TRIGGER account_milestone_capacity_guard
  BEFORE INSERT OR UPDATE ON app.account_milestone
  FOR EACH ROW EXECUTE FUNCTION app.check_account_milestone_capacity();

-- ============================================================================
-- Seed Canonical Milestone Definitions & Strictly Sequential Steps
-- ============================================================================
-- Every step starts at 0 when unlocked and is backed by an engine-emitted fact.

INSERT INTO app.milestone_definition
  (key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active)
VALUES
  ('welcome',           'Welcome',            'e:fdn t:angel',             'trophy-star',    0,   14, true,  true),
  ('green-mastery',     'Green Mastery',      'c:g t:creature mv>=6',      'trees',          600, 14, false, true),
  ('black-mastery',     'Black Mastery',      'c:b t:enchantment',         'skull',          600, 14, false, true),
  ('stack-and-tempo',   'Stack & Tempo',      't:instant c:u',             'hourglass-half', 550, 10, false, true),
  ('alt-win-cons',      'Alternate Win Cons', 'o:"you win the game"',      'crown',          750, 14, false, true),
  ('artifact-mastery',  'Artifact Mastery',   't:artifact -t:creature',    'gears',          600, 14, false, true),
  ('planeswalker-oath', 'Oath of the Walkers','t:planeswalker',            'hat-wizard',     550, 10, false, true),
  ('draft-specialist',  'Draft Specialist',   'e:fdn t:dragon',            'dice-d20',       750, 14, false, true),
  ('red-fury',          'Red Mastery',        't:dragon c:r',              'fire',           500, 10, false, true),
  ('white-legion',      'White Mastery',      'c:w t:angel',               'sun',            500, 10, false, true)
ON CONFLICT (key) DO UPDATE SET
  title = EXCLUDED.title,
  art_query = EXCLUDED.art_query,
  icon_key = EXCLUDED.icon_key,
  buy_in_coins = EXCLUDED.buy_in_coins,
  duration_days = EXCLUDED.duration_days,
  is_starter = EXCLUDED.is_starter,
  active = EXCLUDED.active;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- Welcome (starter, 0 buy-in, strictly sequential starting at 0 per step)
    ('welcome', 0, 'Play your first match',      'native:match-played',        NULL,                1,  1000, 'swords'),
    ('welcome', 1, 'Play 3 matches',             'native:match-played',        NULL,                3,  1500, 'cards'),
    ('welcome', 2, 'Play 6 matches',             'native:match-played',        NULL,                6,  2000, 'fire'),
    ('welcome', 3, 'Play 10 matches',            'native:match-played',        NULL,                10, 2500, 'sparkles'),
    ('welcome', 4, 'Play 15 matches',            'native:match-played',        NULL,                15, 3000, 'trophy-star'),

    -- Green Mastery
    ('green-mastery', 0, 'Play 15 lands',                    'native:land-play',           NULL,  15, 150, 'seedling'),
    ('green-mastery', 1, 'Cast 15 Green spells',             'native:cast-color:g',        NULL,  15, 200, 'paw'),
    ('green-mastery', 2, 'Cast 3 creatures with power 6+',   'native:cast-power-6-plus',   NULL,   3, 200, 'claw-marks'),
    ('green-mastery', 3, 'Deal 20 combat damage',            'native:combat-damage',       NULL,  20, 250, 'burst'),
    ('green-mastery', 4, 'Draw 10 cards',                    'native:card-drawn',          NULL,  10, 300, 'book-sparkles'),
    ('green-mastery', 5, 'Destroy 5 enemy artifacts',        'native:destroy-artifact',    NULL,   5, 300, 'hammer-war'),
    ('green-mastery', 6, 'Win with 10+ lands in play',       'native:win-many-lands',      NULL,   1, 400, 'tree'),
    ('green-mastery', 7, 'Win 3 matches',                    'native:match-won',           NULL,   3, 500, 'trophy-star'),

    -- Black Mastery
    ('black-mastery', 0, 'Destroy 8 creatures',              'native:creature-destroyed',  NULL,   8, 150, 'skull-crossbones'),
    ('black-mastery', 1, 'Pay 10 life to spells',            'native:life-paid',           NULL,  10, 200, 'droplet'),
    ('black-mastery', 2, 'Make opponents discard 10',        'native:discard-opponent',    NULL,  10, 200, 'cards-blank'),
    ('black-mastery', 3, 'Return 4 creatures from grave',    'native:reanimate-creature',  NULL,   4, 250, 'tombstone'),
    ('black-mastery', 4, 'Sacrifice 12 permanents',          'native:sacrifice',           NULL,  12, 250, 'fire-flame-curved'),
    ('black-mastery', 5, 'Cast 15 Black spells',             'native:cast-color:b',        NULL,  15, 300, 'book-skull'),
    ('black-mastery', 6, 'Win while at 5 life or less',      'native:win-low-life',        NULL,   1, 400, 'heart-pulse'),
    ('black-mastery', 7, 'Win 3 matches',                    'native:match-won',           NULL,   3, 500, 'crown'),

    -- Stack & Tempo
    ('stack-and-tempo', 0, 'Cast 10 spells on foe''s turn',  'native:cast-opponent-turn',  NULL,  10, 150, 'moon'),
    ('stack-and-tempo', 1, 'Counter 6 opponent spells',      'native:spell-countered',     NULL,   6, 200, 'ban'),
    ('stack-and-tempo', 2, 'Bounce 5 permanents',            'native:permanent-bounced',   NULL,   5, 200, 'wind'),
    ('stack-and-tempo', 3, 'Cast 15 Blue spells',            'native:cast-color:u',        NULL,  15, 300, 'bolt-lightning'),
    ('stack-and-tempo', 4, 'Draw 12 cards',                  'native:card-drawn',          NULL,  12, 300, 'cards'),
    ('stack-and-tempo', 5, 'Cast 10 instant spells',         'native:cast-type:instant',   NULL,  10, 350, 'scroll'),
    ('stack-and-tempo', 6, 'Win 3 matches',                  'native:match-won',           NULL,   3, 500, 'trophy'),

    -- Alternate Win Cons
    ('alt-win-cons', 0, 'Mill 30 opponent cards',            'native:mill-opponent',                    NULL,               30, 250, 'tornado'),
    ('alt-win-cons', 1, 'Deck out an opponent',              'native:win-deck-out',                     NULL,                1, 450, 'ghost'),
    ('alt-win-cons', 2, 'Cast 10 enchantments or artifacts', 'native:cast-noncreature-permanent',       NULL,               10, 350, 'cubes'),
    ('alt-win-cons', 3, 'Win with zero combat damage',       'native:win-zero-combat-damage',           NULL,                1, 500, 'hand-sparkles'),
    ('alt-win-cons', 4, 'Win with Coalition Victory',        'native:win-by-card:coalition-victory',    'Coalition Victory', 1, 750, 'crown'),
    ('alt-win-cons', 5, 'Win with any alt win condition',    'native:win-by-effect',                    NULL,                1, 900, 'trophy-star'),

    -- Artifact Mastery
    ('artifact-mastery', 0, 'Cast 15 artifact spells',       'native:cast-type:artifact',  NULL,  15, 150, 'gear'),
    ('artifact-mastery', 1, 'Add 15 mana from artifacts',    'native:mana-from-artifact',  NULL,  15, 200, 'bolt'),
    ('artifact-mastery', 2, 'Deal 15 combat damage',         'native:combat-damage',       NULL,  15, 250, 'sword'),
    ('artifact-mastery', 3, 'Cast two 6+ MV artifacts',      'native:cast-artifact-6-plus',NULL,   2, 300, 'hammer'),
    ('artifact-mastery', 4, 'Draw 10 cards',                 'native:card-drawn',          NULL,  10, 300, 'ring'),
    ('artifact-mastery', 5, 'Win 3 matches',                 'native:match-won',           NULL,   3, 500, 'trophy'),

    -- Oath of the Walkers
    ('planeswalker-oath', 0, 'Cast 5 Planeswalkers',         'native:cast-type:planeswalker', NULL,  5, 200, 'staff'),
    ('planeswalker-oath', 1, 'Use 15 loyalty abilities',     'native:loyalty-activated',      NULL, 15, 250, 'wand-magic-sparkles'),
    ('planeswalker-oath', 2, 'Draw 12 cards',                'native:card-drawn',             NULL, 12, 300, 'crystal-ball'),
    ('planeswalker-oath', 3, 'Deal 20 noncombat damage',     'native:noncombat-damage',       NULL, 20, 400, 'explosion'),
    ('planeswalker-oath', 4, 'Win 2 matches',                'native:match-won',              NULL,  2, 600, 'trophy-star'),

    -- Draft Specialist
    ('draft-specialist', 0, 'Play 3 matches',                'native:match-played',        NULL,   3, 250, 'box-open'),
    ('draft-specialist', 1, 'Cast 20 creature spells',       'native:cast-type:creature',  NULL,  20, 350, 'swords'),
    ('draft-specialist', 2, 'Deal 40 combat damage',         'native:combat-damage',       NULL,  40, 400, 'gem'),
    ('draft-specialist', 3, 'Win 3 matches',                 'native:match-won',           NULL,   3, 600, 'medal'),
    ('draft-specialist', 4, 'Win 5 matches',                 'native:match-won',           NULL,   5, 1000,'flag-checkered'),

    -- Red Mastery
    ('red-fury', 0, 'Deal 30 noncombat damage',              'native:noncombat-damage',    NULL,  30, 150, 'fire-flame-curved'),
    ('red-fury', 1, 'Cast 15 Red spells',                    'native:cast-color:r',        NULL,  15, 200, 'bolt'),
    ('red-fury', 2, 'Cast 10 instant or sorcery spells',     'native:cast-instant-sorcery',NULL,  10, 250, 'explosion'),
    ('red-fury', 3, 'Win by turn 5 or earlier',              'native:win-fast',            NULL,   1, 350, 'hourglass'),
    ('red-fury', 4, 'Attack with 2 Dragons',                 'native:attack-dragon',       NULL,   2, 350, 'dragon'),
    ('red-fury', 5, 'Deal 40 combat damage',                 'native:combat-damage',       NULL,  40, 400, 'bomb'),
    ('red-fury', 6, 'Win 3 matches',                         'native:match-won',           NULL,   3, 500, 'trophy'),

    -- White Mastery
    ('white-legion', 0, 'Create 20 creature tokens',         'native:token-created',       NULL,  20, 150, 'dove'),
    ('white-legion', 1, 'Gain 35 life',                      'native:life-gained',         NULL,  35, 200, 'heart'),
    ('white-legion', 2, 'Exile 6 opponent permanents',       'native:permanent-exiled',    NULL,   6, 250, 'ban'),
    ('white-legion', 3, 'Cast 15 White spells',              'native:cast-color:w',        NULL,  15, 250, 'swords'),
    ('white-legion', 4, 'Win with 30+ life',                 'native:win-high-life',       NULL,   1, 350, 'ankh'),
    ('white-legion', 5, 'Destroy 8 creatures',               'native:creature-destroyed',  NULL,   8, 350, 'shield-halved'),
    ('white-legion', 6, 'Win 3 matches',                     'native:match-won',           NULL,   3, 500, 'trophy')
)
INSERT INTO app.milestone_step_definition
  (milestone_definition_id, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key)
SELECT
  d.id, s.step_index, s.objective_text, s.fact_kind, s.fact_subject, s.target, s.reward_coins, s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO UPDATE SET
  objective_text = EXCLUDED.objective_text,
  fact_kind = EXCLUDED.fact_kind,
  fact_subject = EXCLUDED.fact_subject,
  target = EXCLUDED.target,
  reward_coins = EXCLUDED.reward_coins,
  icon_key = EXCLUDED.icon_key;

-- ============================================================================
-- Helper: Ensure starter Welcome milestone, expire overdue tracks, and roll
-- today's 3 server-authoritative daily offers.
-- ============================================================================

CREATE OR REPLACE FUNCTION app.ensure_account_milestones(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  today text := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  starter_def app.milestone_definition;
  has_welcome boolean;
  existing_offers integer;
  slot_idx integer := 0;
  cand record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN;
  END IF;

  -- 1. Expire any active milestones past their deadline.
  UPDATE app.account_milestone
  SET status = 'expired',
      ended_at = clock_timestamp()
  WHERE account_id = p_actor
    AND status = 'active'
    AND expires_at <= clock_timestamp();

  -- 2. Auto-assign the Welcome starter milestone once per account.
  SELECT * INTO starter_def
  FROM app.milestone_definition
  WHERE is_starter = true AND active = true
  ORDER BY created_at
  LIMIT 1;

  IF starter_def.id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1 FROM app.account_milestone
      WHERE account_id = p_actor AND milestone_definition_id = starter_def.id
    ) INTO has_welcome;

    IF NOT has_welcome THEN
      INSERT INTO app.account_milestone (
        account_id, milestone_definition_id, source_day, status,
        current_step_index, current_step_progress, started_at, expires_at
      )
      VALUES (
        p_actor,
        starter_def.id,
        today,
        'active',
        0,
        0,
        clock_timestamp(),
        clock_timestamp() + make_interval(days => starter_def.duration_days)
      );
    END IF;
  END IF;

  -- 3. Ensure today's 3 daily offers are rolled once per UTC day.
  SELECT count(*) INTO existing_offers
  FROM app.account_milestone_daily_offer
  WHERE account_id = p_actor AND utc_day = today;

  IF existing_offers < 3 THEN
    slot_idx := existing_offers;
    FOR cand IN
      SELECT d.id
      FROM app.milestone_definition d
      WHERE d.active = true
        AND d.is_starter = false
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone am
          WHERE am.account_id = p_actor
            AND am.milestone_definition_id = d.id
            AND am.status = 'active'
        )
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone_daily_offer o
          WHERE o.account_id = p_actor
            AND o.utc_day = today
            AND o.milestone_definition_id = d.id
        )
      ORDER BY md5(p_actor::text || ':' || today || ':' || d.key)
      LIMIT (3 - existing_offers)
    LOOP
      INSERT INTO app.account_milestone_daily_offer (
        account_id, utc_day, slot_index, milestone_definition_id
      )
      VALUES (p_actor, today, slot_idx, cand.id)
      ON CONFLICT DO NOTHING;
      slot_idx := slot_idx + 1;
    END LOOP;
  END IF;
END $$;

-- ============================================================================
-- Helper: Advance a single active milestone by (fact_kind, delta) strictly
-- sequentially (every new step starts at 0) and credit coins atomically.
-- ============================================================================

CREATE OR REPLACE FUNCTION app.apply_milestone_fact(
  p_actor uuid,
  p_fact_kind text,
  p_delta integer,
  p_accepted_at timestamptz,
  p_source_fact_id uuid
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  am app.account_milestone;
  step app.milestone_step_definition;
  total_steps integer;
  new_progress integer;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  awarded integer := 0;
BEGIN
  IF p_actor IS NULL OR p_delta IS NULL OR p_delta <= 0 THEN
    RETURN 0;
  END IF;

  FOR am IN
    SELECT m.*
    FROM app.account_milestone m
    WHERE m.account_id = p_actor
      AND m.status = 'active'
      AND m.started_at <= p_accepted_at
      AND m.expires_at > p_accepted_at
    ORDER BY m.started_at, m.id
    FOR NO KEY UPDATE OF m
  LOOP
    SELECT * INTO step
    FROM app.milestone_step_definition s
    WHERE s.milestone_definition_id = am.milestone_definition_id
      AND s.step_index = am.current_step_index;

    IF step.id IS NULL OR step.fact_kind <> p_fact_kind THEN
      CONTINUE;
    END IF;

    new_progress := least(step.target, am.current_step_progress + p_delta);
    IF new_progress = am.current_step_progress THEN
      CONTINUE;
    END IF;

    IF new_progress >= step.target THEN
      -- Credit step reward coins atomically if not already paid.
      IF NOT EXISTS (
        SELECT 1 FROM app.account_milestone_step_payout p
        WHERE p.account_milestone_id = am.id AND p.step_index = step.step_index
      ) THEN
        SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
        PERFORM app.lock_asset_account_for_write(owner);
        SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
        inventory := app.ensure_inventory(owner, coin);

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES (
          'milestone_reward',
          am.id::text || ':' || step.step_index::text,
          'milestone_reward_v1',
          p_actor,
          clock_timestamp(),
          'pending'
        )
        RETURNING id INTO operation;

        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (
          operation,
          inventory,
          'credit',
          step.reward_coins,
          'milestone_reward_v1',
          am.id::text || ':' || step.step_index::text
        );

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

        INSERT INTO app.account_milestone_step_payout (
          account_milestone_id, step_index, reward_coins, operation_id, source_fact_id
        )
        VALUES (am.id, step.step_index, step.reward_coins, operation, p_source_fact_id);

        awarded := awarded + 1;
      END IF;

      SELECT count(*) INTO total_steps
      FROM app.milestone_step_definition
      WHERE milestone_definition_id = am.milestone_definition_id;

      IF am.current_step_index + 1 >= total_steps THEN
        UPDATE app.account_milestone
        SET current_step_index = total_steps,
            current_step_progress = 0,
            status = 'completed',
            ended_at = p_accepted_at
        WHERE id = am.id;
      ELSE
        -- Strictly sequential: next step always starts at 0.
        UPDATE app.account_milestone
        SET current_step_index = am.current_step_index + 1,
            current_step_progress = 0
        WHERE id = am.id;
      END IF;
    ELSE
      UPDATE app.account_milestone
      SET current_step_progress = new_progress
      WHERE id = am.id;
    END IF;
  END LOOP;

  RETURN awarded;
END $$;

-- ============================================================================
-- Game Activity Consumer for Milestones (cursor: 'milestones-v1')
-- ============================================================================

CREATE OR REPLACE FUNCTION app.consume_milestone_game_activity(
  p_game uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  source_game app.game;
  source_match app.match;
  cursor_row app.activity_consumer_cursor;
  event_row app.game_event;
  fact app.game_activity_fact;
  outcome app.game_result;
  seat_row record;
  actors uuid[];
  processed integer := 0;
  rewarded integer := 0;
  next_sequence numeric;
BEGIN
  IF p_game IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 1000 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'bounded game activity batch required';
  END IF;

  SELECT * INTO source_game FROM app.game WHERE id = p_game;
  IF source_game.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'game activity source missing';
  END IF;

  SELECT array_agg(account_id ORDER BY account_id) INTO actors
  FROM app.match_seat
  WHERE match_id = source_game.match_id AND controller_kind = 'human';

  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;

  INSERT INTO app.activity_consumer_cursor (consumer_key, game_id, last_sequence, revision, initialized)
  VALUES ('milestones-v1', p_game, 0, 0, false)
  ON CONFLICT (consumer_key, game_id) DO NOTHING;

  SELECT * INTO STRICT cursor_row
  FROM app.activity_consumer_cursor
  WHERE consumer_key = 'milestones-v1' AND game_id = p_game
  FOR NO KEY UPDATE;

  SELECT * INTO STRICT source_game FROM app.game WHERE id = p_game FOR SHARE;
  SELECT * INTO STRICT source_match FROM app.match WHERE id = source_game.match_id FOR SHARE;

  -- Only all-human Collection Play games qualify for League Milestones.
  IF source_match.mode = 'collection'
     AND NOT EXISTS (
       SELECT 1 FROM app.match_seat ai
       WHERE ai.match_id = source_match.id AND ai.controller_kind <> 'human'
     ) THEN
    FOR event_row IN
      SELECT * FROM app.game_event
      WHERE game_id = p_game
        AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence)
      ORDER BY sequence
      LIMIT p_limit
    LOOP
      -- Drain explicit engine-emitted activity facts on this event.
      FOR fact IN
        SELECT * FROM app.game_activity_fact
        WHERE source_event_id = event_row.id
        ORDER BY account_id, kind, fact_revision, id
      LOOP
        IF NOT EXISTS (
          SELECT 1 FROM app.account
          WHERE id = fact.account_id AND state IN ('active', 'deletion_pending')
        ) THEN
          CONTINUE;
        END IF;

        PERFORM app.ensure_account_milestones(fact.account_id);
        rewarded := rewarded + app.apply_milestone_fact(
          fact.account_id,
          fact.kind,
          fact.value::integer,
          event_row.accepted_at,
          fact.id
        );
      END LOOP;

      -- Also credit match-played / match-won on the game's concluding result event.
      SELECT * INTO outcome
      FROM app.game_result
      WHERE source_event_id = event_row.id
      LIMIT 1;

      IF outcome.game_id IS NOT NULL THEN
        FOR seat_row IN
          SELECT ms.account_id, ms.id AS seat_id
          FROM app.match_seat ms
          WHERE ms.match_id = source_match.id
            AND ms.controller_kind = 'human'
            AND ms.account_id IS NOT NULL
        LOOP
          PERFORM app.ensure_account_milestones(seat_row.account_id);
          rewarded := rewarded + app.apply_milestone_fact(
            seat_row.account_id,
            'native:match-played',
            1,
            event_row.accepted_at,
            NULL
          );
          IF outcome.winner_seat_id IS NOT NULL AND outcome.winner_seat_id = seat_row.seat_id THEN
            rewarded := rewarded + app.apply_milestone_fact(
              seat_row.account_id,
              'native:match-won',
              1,
              event_row.accepted_at,
              NULL
            );
          END IF;
        END LOOP;
      END IF;

      processed := processed + 1;
      next_sequence := event_row.sequence;
    END LOOP;
  ELSE
    -- Advance cursor past non-qualifying games so sweeps don't re-scan them.
    SELECT max(sequence), count(*)::integer INTO next_sequence, processed
    FROM app.game_event
    WHERE game_id = p_game
      AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence);
  END IF;

  IF processed > 0 AND next_sequence IS NOT NULL THEN
    UPDATE app.activity_consumer_cursor
    SET initialized = true,
        last_sequence = next_sequence,
        revision = revision + 1
    WHERE id = cursor_row.id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'resourceId', cursor_row.id,
      'events', processed::text,
      'rewards', rewarded::text
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.drain_actor_milestone_activity(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rec record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  FOR rec IN
    SELECT DISTINCT g.id AS game_id
    FROM app.match_seat ms
    JOIN app.match m ON m.id = ms.match_id
    JOIN app.game g ON g.match_id = m.id
    WHERE ms.account_id = p_actor
      AND ms.controller_kind = 'human'
      AND m.mode = 'collection'
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ai
        WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
      )
      AND EXISTS (
        SELECT 1
        FROM app.game_event e
        LEFT JOIN app.activity_consumer_cursor c
          ON c.consumer_key = 'milestones-v1' AND c.game_id = g.id
        WHERE e.game_id = g.id
          AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
      )
    LIMIT 20
  LOOP
    PERFORM app.consume_milestone_game_activity(rec.game_id, 500);
  END LOOP;
END $$;

-- ============================================================================
-- Read Payload Builder (used by GET /v1/league/milestones & mutations)
-- ============================================================================

CREATE OR REPLACE FUNCTION app.build_account_milestones_payload(p_actor uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  today text := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  resets_at timestamptz := (date_trunc('day', clock_timestamp() AT TIME ZONE 'UTC') + interval '1 day') AT TIME ZONE 'UTC';
  active_json jsonb;
  offers_json jsonb;
BEGIN
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'id', am.id,
      'definitionKey', d.key,
      'title', d.title,
      'artQuery', d.art_query,
      'iconKey', d.icon_key,
      'buyInCoins', d.buy_in_coins::integer,
      'status', am.status,
      'currentStepIndex', am.current_step_index,
      'currentStepProgress', am.current_step_progress,
      'startedAt', am.started_at,
      'expiresAt', am.expires_at,
      'steps', (
        SELECT coalesce(jsonb_agg(
          jsonb_build_object(
            'index', s.step_index,
            'objective', s.objective_text,
            'factKind', s.fact_kind,
            'target', s.target,
            'rewardCoins', s.reward_coins::integer,
            'iconKey', s.icon_key,
            'state', CASE
              WHEN am.current_step_index > s.step_index OR p.account_milestone_id IS NOT NULL THEN 'completed'
              WHEN am.current_step_index = s.step_index AND am.status = 'active' THEN 'active'
              ELSE 'locked'
            END,
            'current', CASE
              WHEN am.current_step_index > s.step_index OR p.account_milestone_id IS NOT NULL THEN s.target
              WHEN am.current_step_index = s.step_index AND am.status = 'active' THEN least(s.target, am.current_step_progress)
              ELSE 0
            END,
            'awardedAt', p.awarded_at
          )
          ORDER BY s.step_index
        ), '[]'::jsonb)
        FROM app.milestone_step_definition s
        LEFT JOIN app.account_milestone_step_payout p
          ON p.account_milestone_id = am.id AND p.step_index = s.step_index
        WHERE s.milestone_definition_id = d.id
      )
    )
    ORDER BY d.is_starter DESC, am.started_at ASC, am.id ASC
  ), '[]'::jsonb)
  INTO active_json
  FROM app.account_milestone am
  JOIN app.milestone_definition d ON d.id = am.milestone_definition_id
  WHERE am.account_id = p_actor
    AND am.status = 'active';

  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'offerId', o.id,
      'slotIndex', o.slot_index,
      'definitionKey', d.key,
      'title', d.title,
      'artQuery', d.art_query,
      'iconKey', d.icon_key,
      'durationDays', d.duration_days,
      'buyInCoins', d.buy_in_coins::integer,
      'stepCount', (
        SELECT count(*)::integer
        FROM app.milestone_step_definition s
        WHERE s.milestone_definition_id = d.id
      ),
      'totalRewardCoins', (
        SELECT coalesce(sum(s.reward_coins), 0)::integer
        FROM app.milestone_step_definition s
        WHERE s.milestone_definition_id = d.id
      ),
      'startedToday', (o.started_at IS NOT NULL)
    )
    ORDER BY o.slot_index ASC
  ), '[]'::jsonb)
  INTO offers_json
  FROM app.account_milestone_daily_offer o
  JOIN app.milestone_definition d ON d.id = o.milestone_definition_id
  WHERE o.account_id = p_actor
    AND o.utc_day = today;

  RETURN jsonb_build_object(
    'activeMilestones', active_json,
    'dailyOffers', offers_json,
    'maxActiveSlots', 2,
    'utcDay', today,
    'resetsAt', resets_at
  );
END $$;

-- ============================================================================
-- Public Authenticated RPCs: Read, Start (with atomic buy-in), Abandon
-- ============================================================================

CREATE OR REPLACE FUNCTION app.sync_and_read_my_milestones() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_milestones(actor);
  PERFORM app.drain_actor_milestone_activity(actor);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', app.build_account_milestones_payload(actor)
  );
END $$;

-- Drop the previous partial stub signature and replace with offer-backed start.
DROP FUNCTION IF EXISTS app.start_milestone_questline(uuid, text, uuid);

CREATE OR REPLACE FUNCTION app.start_milestone_questline(
  p_actor uuid,
  p_offer_id uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  today text := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  receipt app.command_receipt;
  offer app.account_milestone_daily_offer;
  def app.milestone_definition;
  active_count integer;
  actor_owner uuid;
  coin_def uuid;
  coin_inv uuid;
  available_coins numeric := 0;
  op_id uuid;
  assignment_id uuid;
BEGIN
  IF p_actor IS NULL OR p_offer_id IS NULL OR p_request IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('milestone', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'milestone_start',
    p_offer_id::text,
    jsonb_build_object('offerId', p_offer_id)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_milestones(p_actor);

  SELECT * INTO offer
  FROM app.account_milestone_daily_offer
  WHERE id = p_offer_id AND account_id = p_actor AND utc_day = today
  FOR UPDATE;

  IF offer.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('offer', 'unavailable'));
  END IF;

  IF offer.started_at IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('offer', 'already_started'));
  END IF;

  SELECT * INTO def
  FROM app.milestone_definition
  WHERE id = offer.milestone_definition_id AND active = true;

  IF def.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'unavailable'));
  END IF;

  SELECT count(*) INTO active_count
  FROM app.account_milestone
  WHERE account_id = p_actor AND status = 'active';

  IF active_count >= 2 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('slots', 'full'));
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.account_milestone
    WHERE account_id = p_actor
      AND milestone_definition_id = def.id
      AND status = 'active'
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'already_active'));
  END IF;

  IF def.buy_in_coins > 0 THEN
    SELECT id INTO actor_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    IF actor_owner IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    PERFORM app.lock_asset_account_for_write(actor_owner);

    SELECT id INTO coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    IF coin_def IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'unavailable'));
    END IF;

    SELECT i.id INTO coin_inv
    FROM app.inventory_asset i
    WHERE i.owner_id = actor_owner AND i.asset_definition_id = coin_def
    FOR UPDATE;

    IF coin_inv IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    SELECT coalesce(v.available, 0) INTO available_coins
    FROM app.asset_availability v
    WHERE v.id = coin_inv;

    IF available_coins < def.buy_in_coins THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('milestone_buy_in', p_request::text, 'milestone_buy_in', p_actor, clock_timestamp(), 'pending')
    RETURNING id INTO op_id;

    INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (op_id, coin_inv, 'debit', def.buy_in_coins, 'milestone_buy_in', def.key);

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = op_id;
    UPDATE app.command_receipt SET operation_id = op_id WHERE id = receipt.id;
  END IF;

  INSERT INTO app.account_milestone (
    account_id, milestone_definition_id, source_day, status,
    buy_in_operation_id, current_step_index, current_step_progress,
    started_at, expires_at
  )
  VALUES (
    p_actor,
    def.id,
    today,
    'active',
    op_id,
    0,
    0,
    clock_timestamp(),
    clock_timestamp() + make_interval(days => def.duration_days)
  )
  RETURNING id INTO assignment_id;

  UPDATE app.account_milestone_daily_offer
  SET started_at = clock_timestamp(),
      assignment_id = assignment_id
  WHERE id = offer.id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'assignmentId', assignment_id,
      'definitionKey', def.key,
      'chargedCoins', def.buy_in_coins::integer,
      'remainingAvailableCoins', greatest(0, available_coins - def.buy_in_coins)::integer,
      'milestones', app.build_account_milestones_payload(p_actor)
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.abandon_milestone_questline(
  p_actor uuid,
  p_milestone_id uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  target app.account_milestone;
BEGIN
  IF p_actor IS NULL OR p_milestone_id IS NULL OR p_request IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('milestone', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'milestone_abandon',
    p_milestone_id::text,
    jsonb_build_object('milestoneId', p_milestone_id)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO target
  FROM app.account_milestone
  WHERE id = p_milestone_id AND account_id = p_actor
  FOR UPDATE;

  IF target.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'not_found'));
  END IF;

  IF target.status <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'not_active'));
  END IF;

  UPDATE app.account_milestone
  SET status = 'abandoned',
      ended_at = clock_timestamp()
  WHERE id = target.id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'abandonedId', target.id,
      'milestones', app.build_account_milestones_payload(p_actor)
    )
  );
END $$;

-- ============================================================================
-- Function Permissions & Background Sweep
-- ============================================================================

REVOKE ALL ON FUNCTION
  app.check_account_milestone_capacity(),
  app.ensure_account_milestones(uuid),
  app.apply_milestone_fact(uuid, text, integer, timestamptz, uuid),
  app.consume_milestone_game_activity(uuid, integer),
  app.drain_actor_milestone_activity(uuid),
  app.build_account_milestones_payload(uuid),
  app.start_milestone_questline(uuid, uuid, uuid),
  app.abandon_milestone_questline(uuid, uuid, uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.ensure_account_milestones(uuid),
  app.consume_milestone_game_activity(uuid, integer),
  app.drain_actor_milestone_activity(uuid),
  app.build_account_milestones_payload(uuid),
  app.start_milestone_questline(uuid, uuid, uuid),
  app.abandon_milestone_questline(uuid, uuid, uuid)
TO service_role;

REVOKE ALL ON FUNCTION app.sync_and_read_my_milestones()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION app.sync_and_read_my_milestones()
TO authenticated, service_role;

DO $$
BEGIN
  IF to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake_milestone_activity_sweep',
      '*/2 * * * *',
      $cron$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT DISTINCT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            WHERE m.mode = 'collection'
              AND NOT EXISTS (
                SELECT 1 FROM app.match_seat ai
                WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
              )
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                LEFT JOIN app.activity_consumer_cursor c
                  ON c.consumer_key = 'milestones-v1' AND c.game_id = g.id
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_milestone_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $cron$
    );
  END IF;
END $$;

COMMIT;
