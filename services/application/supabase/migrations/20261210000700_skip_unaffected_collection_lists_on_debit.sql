BEGIN;

-- Recount owned copies only for printings used in a current collection list.
CREATE OR REPLACE FUNCTION app.prune_collection_lists_on_debit() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_account_id uuid;
  v_kind text;
  v_printing_id uuid;
BEGIN
  IF NEW.owned_quantity >= OLD.owned_quantity THEN
    RETURN NEW;
  END IF;

  SELECT o.account_id
  INTO v_account_id
  FROM app.asset_owner o
  WHERE o.id = NEW.owner_id
    AND o.state = 'active';

  IF v_account_id IS NULL THEN
    RETURN NEW;
  END IF;

  SELECT d.kind, d.printing_id
  INTO v_kind, v_printing_id
  FROM app.asset_definition d
  WHERE d.id = NEW.asset_definition_id;

  IF v_kind = 'card' AND v_printing_id IS NOT NULL THEN
    IF EXISTS (
      SELECT 1 FROM app.deck l
      JOIN app.deck_entry e ON e.revision_id = l.current_revision_id
      WHERE l.account_id = v_account_id AND l.mode = 'collection'
        AND l.source_kind = 'account' AND e.section <> 'considering' AND e.printing_id = v_printing_id
    ) THEN
      PERFORM app.prune_collection_decks_for_printing(v_account_id, v_printing_id);
    END IF;
    IF EXISTS (
      SELECT 1 FROM app.cube l
      JOIN app.cube_entry e ON e.revision_id = l.current_revision_id
      WHERE l.account_id = v_account_id AND l.mode = 'collection'
        AND l.archived_at IS NULL AND e.printing_id = v_printing_id
    ) THEN
      PERFORM app.prune_collection_cubes_for_printing(v_account_id, v_printing_id);
    END IF;
  END IF;

  RETURN NEW;
END;
$$;

COMMIT;
