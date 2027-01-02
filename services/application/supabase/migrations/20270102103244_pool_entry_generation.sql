BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Use the existing SKIP LOCKED shards. Never lock the checkpoint from a
-- writer holding a pool or deck row. Only committed increments are visible.
CREATE FUNCTION app.advance_ai_pool_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM app.bump_read_generation('ai_pool', NULL);
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_ai_pool_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER pool_membership AFTER INSERT OR DELETE ON app.ai_system_pool_entry
  FOR EACH ROW EXECUTE FUNCTION app.advance_ai_pool_generation();
-- Ignore sync receipts and other metadata which the legality pass never reads.
CREATE TRIGGER pool_inputs AFTER UPDATE ON app.ai_system_pool_entry FOR EACH ROW
  WHEN ((OLD.deck_id,OLD.format_key,OLD.active,OLD.stage2_verified,OLD.deactivation_reason,
         OLD.legality_revision_id,OLD.points_total,OLD.game_changer_count,OLD.commander_bracket,OLD.tier)
    IS DISTINCT FROM
        (NEW.deck_id,NEW.format_key,NEW.active,NEW.stage2_verified,NEW.deactivation_reason,
         NEW.legality_revision_id,NEW.points_total,NEW.game_changer_count,NEW.commander_bracket,NEW.tier))
  EXECUTE FUNCTION app.advance_ai_pool_generation();
CREATE TRIGGER pool_reset AFTER TRUNCATE ON app.ai_system_pool_entry
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_ai_pool_generation();
COMMIT;
