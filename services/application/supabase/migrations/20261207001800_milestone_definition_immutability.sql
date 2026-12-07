-- Milestone Revision Immutability & Retired-Definition Read Continuity
--
-- Policy:
--   Milestone definitions and their steps are immutable once any player has
--   started an `app.account_milestone` against them. To revise a milestone,
--   set `active = false` on the old `app.milestone_definition` (so active
--   players finish their exact original steps, payouts, and timer untouched)
--   and INSERT a new versioned `app.milestone_definition` with `active = true`
--   for future daily offers.
--
-- Also updates RLS policies on `app.milestone_definition` and
-- `app.milestone_step_definition` so players can always read retired
-- (`active = false`) definitions that belong to their own active or historical
-- `app.account_milestone` rows.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Allow players to read retired definitions they already own/started
-- ---------------------------------------------------------------------------
DROP POLICY IF EXISTS milestone_definition_read ON app.milestone_definition;
CREATE POLICY milestone_definition_read ON app.milestone_definition
  FOR SELECT TO authenticated
  USING (
    active = true
    OR EXISTS (
      SELECT 1 FROM app.account_milestone am
      WHERE am.milestone_definition_id = milestone_definition.id
        AND am.account_id = app.current_account_id()
    )
  );

DROP POLICY IF EXISTS milestone_step_definition_read ON app.milestone_step_definition;
CREATE POLICY milestone_step_definition_read ON app.milestone_step_definition
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.milestone_definition d
      WHERE d.id = milestone_step_definition.milestone_definition_id
        AND (
          d.active = true
          OR EXISTS (
            SELECT 1 FROM app.account_milestone am
            WHERE am.milestone_definition_id = d.id
              AND am.account_id = app.current_account_id()
          )
        )
    )
  );

-- ---------------------------------------------------------------------------
-- 2. Immutability guards preventing in-place mutation of live player milestones
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.guard_milestone_definition_immutability() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF EXISTS (
    SELECT 1 FROM app.account_milestone am
    WHERE am.milestone_definition_id = OLD.id
  ) THEN
    IF TG_OP = 'DELETE' THEN
      RAISE EXCEPTION USING
        ERRCODE = '23514',
        MESSAGE = 'cannot delete milestone_definition referenced by player milestones; set active = false and insert a new version instead';
    END IF;
    IF NEW.key IS DISTINCT FROM OLD.key
       OR NEW.buy_in_coins IS DISTINCT FROM OLD.buy_in_coins
       OR NEW.duration_days IS DISTINCT FROM OLD.duration_days
       OR NEW.is_starter IS DISTINCT FROM OLD.is_starter THEN
      RAISE EXCEPTION USING
        ERRCODE = '23514',
        MESSAGE = 'cannot mutate terms of milestone_definition referenced by player milestones; set active = false and insert a new version instead';
    END IF;
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS milestone_definition_immutability_guard ON app.milestone_definition;
CREATE TRIGGER milestone_definition_immutability_guard
  BEFORE UPDATE OR DELETE ON app.milestone_definition
  FOR EACH ROW
  EXECUTE FUNCTION app.guard_milestone_definition_immutability();

CREATE OR REPLACE FUNCTION app.guard_milestone_step_immutability() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_def_id uuid := CASE WHEN TG_OP = 'INSERT' THEN NEW.milestone_definition_id ELSE OLD.milestone_definition_id END;
BEGIN
  IF EXISTS (
    SELECT 1 FROM app.account_milestone am
    WHERE am.milestone_definition_id = v_def_id
  ) THEN
    RAISE EXCEPTION USING
      ERRCODE = '23514',
      MESSAGE = 'cannot add, edit, or delete steps on a milestone_definition referenced by player milestones; retire with active = false and insert a new version instead';
  END IF;
  RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
END $$;

DROP TRIGGER IF EXISTS milestone_step_immutability_guard ON app.milestone_step_definition;
CREATE TRIGGER milestone_step_immutability_guard
  BEFORE INSERT OR UPDATE OR DELETE ON app.milestone_step_definition
  FOR EACH ROW
  EXECUTE FUNCTION app.guard_milestone_step_immutability();

COMMIT;
