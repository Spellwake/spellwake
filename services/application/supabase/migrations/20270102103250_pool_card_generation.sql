BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- guard_deck_entry rejects updates and only accepts inserts into unsealed
-- revisions. guard_deck_identity requires a sealed current revision, so
-- publishing a new card list is covered by the deck pointer trigger. The
-- exceptional unreferenced-deck cleanup path can delete sealed entries.
CREATE FUNCTION app.advance_ai_pool_card_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF EXISTS (
    SELECT FROM removed_entries e
    JOIN app.deck_revision r ON r.id=e.revision_id
    JOIN app.ai_system_pool_entry p ON p.deck_id=r.deck_id
  ) THEN
    PERFORM app.bump_read_generation('ai_pool', NULL);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_ai_pool_card_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER pool_cards AFTER DELETE ON app.deck_entry
  REFERENCING OLD TABLE AS removed_entries
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_ai_pool_card_generation();
CREATE TRIGGER pool_cards_reset AFTER TRUNCATE ON app.deck_entry
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_ai_pool_generation();
COMMIT;
