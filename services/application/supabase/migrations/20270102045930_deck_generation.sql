BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE INDEX deck_visible_formats ON app.deck(account_id,format_id) WHERE source_kind='account';

CREATE FUNCTION app.advance_deck_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_OP <> 'DELETE' AND NEW.source_kind='account' THEN
    PERFORM app.bump_read_generation('deck:'||NEW.format_id::text, NEW.account_id);
  END IF;
  IF TG_OP <> 'INSERT' AND OLD.source_kind='account' AND
     (TG_OP='DELETE' OR (OLD.format_id,OLD.account_id) IS DISTINCT FROM (NEW.format_id,NEW.account_id)) THEN
    PERFORM app.bump_read_generation('deck:'||OLD.format_id::text, OLD.account_id);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.advance_deck_generation() FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER owner_generation AFTER INSERT OR UPDATE OR DELETE ON app.deck
  FOR EACH ROW EXECUTE FUNCTION app.advance_deck_generation();
CREATE TRIGGER reset_generation AFTER TRUNCATE ON app.deck
  FOR EACH STATEMENT EXECUTE FUNCTION app.advance_read_generation('deck');
COMMIT;
