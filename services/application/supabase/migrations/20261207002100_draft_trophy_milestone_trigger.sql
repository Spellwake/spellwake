-- Automatically credit `native:limited:draft-trophy` to any active Draft Specialist
-- milestone whenever a player earns an undefeated Limited/Draft trophy in `app.event_trophy`.

BEGIN;

CREATE OR REPLACE FUNCTION app.credit_draft_trophy_milestone() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.event_kind IN ('limited_league', 'limited_pod') THEN
    PERFORM app.ensure_account_milestones(NEW.account_id);
    PERFORM app.apply_milestone_fact(
      NEW.account_id,
      'native:limited:draft-trophy',
      1,
      NEW.awarded_at,
      NULL
    );
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS event_trophy_milestone_credit ON app.event_trophy;
CREATE TRIGGER event_trophy_milestone_credit
  AFTER INSERT ON app.event_trophy
  FOR EACH ROW
  EXECUTE FUNCTION app.credit_draft_trophy_milestone();

COMMIT;
