BEGIN;

-- Validate the inserted set once. A failed AFTER trigger rolls back the entire
-- statement, including programs written by a data-modifying CTE.
CREATE FUNCTION app.guard_release_program_insert() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
DECLARE
  target uuid;
BEGIN
  IF NOT EXISTS (SELECT FROM new_rows) THEN RETURN NULL; END IF;

  -- Same visibility rule as app.catalogue_source_visible, including legacy
  -- revisions without a receipt. Missing revisions are never legacy revisions.
  IF EXISTS (
    WITH visible_receipts AS MATERIALIZED (
      SELECT id FROM app.command_receipt
      WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
        AND scope = 'catalogue_source' AND state = 'accepted'
    )
    SELECT FROM new_rows n
    LEFT JOIN app.card_definition_revision r ON r.id = n.definition_revision_id
    LEFT JOIN visible_receipts v ON v.id = r.catalogue_receipt_id
    WHERE r.id IS NULL OR (r.catalogue_receipt_id IS NOT NULL AND v.id IS NULL)
  ) THEN
    RAISE EXCEPTION USING ERRCODE='23514', MESSAGE='published definition revision required';
  END IF;

  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE='40001', MESSAGE='reference publication requires read committed retry';
  END IF;
  -- Use a stable lock order for multi-release statements. Check first use in a
  -- separate query so we see any context or admission committed while waiting.
  FOR target IN SELECT DISTINCT release_id FROM new_rows ORDER BY release_id LOOP
    PERFORM id FROM app.qualified_release WHERE id = target FOR UPDATE;
    IF EXISTS (SELECT FROM app.game_context WHERE release_id = target)
      OR EXISTS (SELECT FROM app.command_receipt
        WHERE scope = 'match_decks_v1' AND state = 'accepted'
          AND response_payload->'data'->>'releaseId' = target::text)
    THEN
      RAISE EXCEPTION USING ERRCODE='23514', MESSAGE='accepted release program set is immutable';
    END IF;
  END LOOP;
  RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION app.guard_release_program_insert()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Let the statement guard report missing revisions with the existing 23514
-- diagnostic before the FK fires. The guard still rejects them at statement end.
ALTER TABLE app.release_card_program
  ALTER CONSTRAINT release_card_program_definition_revision_id_fkey DEFERRABLE INITIALLY DEFERRED;

DROP TRIGGER catalogue_program_source ON app.release_card_program;
CREATE TRIGGER catalogue_program_source BEFORE UPDATE ON app.release_card_program
  FOR EACH ROW EXECUTE FUNCTION app.guard_catalogue_program_source();
-- Leave release_program_history and the legality and points guards unchanged.
DROP TRIGGER release_dictionary_freeze ON app.release_card_program;
CREATE TRIGGER release_dictionary_freeze AFTER INSERT ON app.release_card_program
  REFERENCING NEW TABLE AS new_rows
  FOR EACH STATEMENT EXECUTE FUNCTION app.guard_release_program_insert();

-- The unique (release_id, definition_revision_id) index also supports release lookups.
DROP INDEX app.release_card_program_release_id_idx;

COMMIT;
