BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- The pool FK requires a live deck. Membership changes cover insertion and
-- removal. Resolve membership without waiting on another writer's row lock.
CREATE FUNCTION app.advance_ai_pool_deck_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF EXISTS (SELECT FROM app.ai_system_pool_entry WHERE deck_id=NEW.id) THEN
    PERFORM app.bump_read_generation('ai_pool', NULL);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_ai_pool_deck_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER pool_revision AFTER UPDATE ON app.deck FOR EACH ROW
  WHEN ((OLD.current_revision_id,OLD.format_id) IS DISTINCT FROM
        (NEW.current_revision_id,NEW.format_id))
  EXECUTE FUNCTION app.advance_ai_pool_deck_generation();
COMMIT;
