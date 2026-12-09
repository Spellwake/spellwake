-- Automatically remove or trim unowned cards from Collection Play decks and
-- Collection Play cubes whenever an account's owned quantity of a card printing
-- decreases (e.g., trade, market sale, or debit), plus one-time reconciliation
-- of any existing stale Collection decks/cubes.
BEGIN;

CREATE OR REPLACE FUNCTION app.is_unlimited_basic_land_printing(
  p_printing_id uuid
) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_printing_id
      AND lower(btrim(coalesce(p.finish, 'nonfoil'))) IN ('nonfoil', 'non-foil')
      AND (
        (upper(coalesce(s.code, '')) = 'FDN'
          AND lower(coalesce(p.collector_number, '')) IN ('273', '274', '276', '278', '281'))
        OR (upper(coalesce(s.code, '')) = 'OGW'
          AND lower(coalesce(p.collector_number, '')) = '183a')
      )
  );
$$;

CREATE OR REPLACE FUNCTION app.prune_collection_decks_for_printing(
  p_account_id uuid,
  p_printing_id uuid
) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_owned numeric;
  v_deck record;
  v_next_rev_num numeric;
  v_new_rev_id uuid;
  v_remaining numeric;
  v_entry record;
  v_keep numeric;
  v_keep_face boolean;
  v_next_face uuid;
BEGIN
  IF p_account_id IS NULL OR p_printing_id IS NULL THEN
    RETURN;
  END IF;
  IF app.is_unlimited_basic_land_printing(p_printing_id) THEN
    RETURN;
  END IF;

  SELECT coalesce(sum(i.owned_quantity), 0)
  INTO v_owned
  FROM app.inventory_asset i
  JOIN app.asset_owner o ON o.id = i.owner_id
  JOIN app.asset_definition d ON d.id = i.asset_definition_id
  WHERE o.account_id = p_account_id
    AND o.state = 'active'
    AND d.kind = 'card'
    AND d.printing_id = p_printing_id;

  FOR v_deck IN
    SELECT d.id, d.current_revision_id, d.face_definition_id
    FROM app.deck d
    WHERE d.account_id = p_account_id
      AND d.source_kind = 'account'
      AND d.mode = 'collection'
      AND d.current_revision_id IS NOT NULL
      AND (
        SELECT coalesce(sum(e.quantity), 0)
        FROM app.deck_entry e
        WHERE e.revision_id = d.current_revision_id
          AND e.printing_id = p_printing_id
          AND e.section <> 'considering'
      ) > v_owned
    ORDER BY d.id
    FOR UPDATE OF d
  LOOP
    SELECT coalesce(max(revision_number), 0) + 1
    INTO v_next_rev_num
    FROM app.deck_revision
    WHERE deck_id = v_deck.id;

    INSERT INTO app.deck_revision (deck_id, revision_number, created_at)
    VALUES (v_deck.id, v_next_rev_num, clock_timestamp())
    RETURNING id INTO v_new_rev_id;

    -- Keep all unaffected entries and considering entries untouched.
    INSERT INTO app.deck_entry (revision_id, definition_id, printing_id, section, quantity)
    SELECT v_new_rev_id, e.definition_id, e.printing_id, e.section, e.quantity
    FROM app.deck_entry e
    WHERE e.revision_id = v_deck.current_revision_id
      AND (e.printing_id IS DISTINCT FROM p_printing_id OR e.section = 'considering');

    -- Trim active sections for the reduced printing: keep commander, then main, then sideboard.
    v_remaining := v_owned;
    FOR v_entry IN
      SELECT e.definition_id, e.printing_id, e.section, e.quantity
      FROM app.deck_entry e
      WHERE e.revision_id = v_deck.current_revision_id
        AND e.printing_id = p_printing_id
        AND e.section <> 'considering'
      ORDER BY
        CASE e.section
          WHEN 'commander' THEN 0
          WHEN 'main' THEN 1
          WHEN 'sideboard' THEN 2
          ELSE 3
        END,
        e.id
    LOOP
      EXIT WHEN v_remaining <= 0;
      v_keep := least(v_entry.quantity, v_remaining);
      IF v_keep > 0 THEN
        INSERT INTO app.deck_entry (revision_id, definition_id, printing_id, section, quantity)
        VALUES (v_new_rev_id, v_entry.definition_id, v_entry.printing_id, v_entry.section, v_keep);
        v_remaining := v_remaining - v_keep;
      END IF;
    END LOOP;

    UPDATE app.deck_revision
    SET sealed_at = clock_timestamp()
    WHERE id = v_new_rev_id;

    v_keep_face := v_deck.face_definition_id IS NOT NULL AND EXISTS (
      SELECT 1
      FROM app.deck_entry e
      WHERE e.revision_id = v_new_rev_id
        AND e.definition_id = v_deck.face_definition_id
        AND e.quantity > 0
    );
    IF v_keep_face THEN
      v_next_face := v_deck.face_definition_id;
    ELSE
      SELECT e.definition_id
      INTO v_next_face
      FROM app.deck_entry e
      WHERE e.revision_id = v_new_rev_id
      ORDER BY e.id
      LIMIT 1;
    END IF;

    UPDATE app.deck
    SET current_revision_id = v_new_rev_id,
        face_definition_id = v_next_face
    WHERE id = v_deck.id;
  END LOOP;
END;
$$;

CREATE OR REPLACE FUNCTION app.prune_collection_cubes_for_printing(
  p_account_id uuid,
  p_printing_id uuid
) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_owned numeric;
  v_cube record;
  v_prev_rules jsonb;
  v_next_rev_num integer;
  v_new_rev_id uuid;
  v_remaining numeric;
  v_entry record;
  v_keep integer;
  v_card_count integer;
  v_hash text;
  v_keep_face boolean;
  v_next_face uuid;
BEGIN
  IF p_account_id IS NULL OR p_printing_id IS NULL THEN
    RETURN;
  END IF;
  IF app.is_unlimited_basic_land_printing(p_printing_id) THEN
    RETURN;
  END IF;

  SELECT coalesce(sum(i.owned_quantity), 0)
  INTO v_owned
  FROM app.inventory_asset i
  JOIN app.asset_owner o ON o.id = i.owner_id
  JOIN app.asset_definition d ON d.id = i.asset_definition_id
  WHERE o.account_id = p_account_id
    AND o.state = 'active'
    AND d.kind = 'card'
    AND d.printing_id = p_printing_id;

  FOR v_cube IN
    SELECT c.id, c.current_revision_id, c.face_definition_id
    FROM app.cube c
    WHERE c.account_id = p_account_id
      AND c.mode = 'collection'
      AND c.archived_at IS NULL
      AND c.current_revision_id IS NOT NULL
      AND (
        SELECT coalesce(sum(e.quantity), 0)
        FROM app.cube_entry e
        WHERE e.revision_id = c.current_revision_id
          AND e.printing_id = p_printing_id
      ) > v_owned
    ORDER BY c.id
    FOR UPDATE OF c
  LOOP
    SELECT r.rules_snapshot
    INTO v_prev_rules
    FROM app.cube_revision r
    WHERE r.id = v_cube.current_revision_id;

    SELECT coalesce(max(revision_number), 0) + 1
    INTO v_next_rev_num
    FROM app.cube_revision
    WHERE cube_id = v_cube.id;

    v_hash := 'sha256:' || encode(
      sha256(convert_to(v_cube.id::text || ':' || v_next_rev_num::text || ':prune:' || p_printing_id::text || ':' || v_owned::text, 'UTF8')),
      'hex'
    );

    INSERT INTO app.cube_revision (
      cube_id, revision_number, card_count, has_custom_cards, list_sha256, rules_snapshot
    ) VALUES (
      v_cube.id, v_next_rev_num, 0, false, v_hash, coalesce(v_prev_rules, '{}'::jsonb)
    ) RETURNING id INTO v_new_rev_id;

    INSERT INTO app.cube_entry (revision_id, definition_id, printing_id, quantity, tags)
    SELECT v_new_rev_id, e.definition_id, e.printing_id, e.quantity, e.tags
    FROM app.cube_entry e
    WHERE e.revision_id = v_cube.current_revision_id
      AND e.printing_id IS DISTINCT FROM p_printing_id;

    v_remaining := v_owned;
    FOR v_entry IN
      SELECT e.definition_id, e.printing_id, e.quantity, e.tags
      FROM app.cube_entry e
      WHERE e.revision_id = v_cube.current_revision_id
        AND e.printing_id = p_printing_id
      ORDER BY e.id
    LOOP
      EXIT WHEN v_remaining <= 0;
      v_keep := least(v_entry.quantity::numeric, v_remaining)::integer;
      IF v_keep > 0 THEN
        INSERT INTO app.cube_entry (revision_id, definition_id, printing_id, quantity, tags)
        VALUES (v_new_rev_id, v_entry.definition_id, v_entry.printing_id, v_keep::smallint, v_entry.tags);
        v_remaining := v_remaining - v_keep;
      END IF;
    END LOOP;

    SELECT coalesce(sum(e.quantity), 0)::integer
    INTO v_card_count
    FROM app.cube_entry e
    WHERE e.revision_id = v_new_rev_id;

    UPDATE app.cube_revision
    SET card_count = v_card_count,
        sealed_at = clock_timestamp()
    WHERE id = v_new_rev_id;

    v_keep_face := v_cube.face_definition_id IS NOT NULL AND EXISTS (
      SELECT 1
      FROM app.cube_entry e
      WHERE e.revision_id = v_new_rev_id
        AND e.definition_id = v_cube.face_definition_id
        AND e.quantity > 0
    );
    IF v_keep_face THEN
      v_next_face := v_cube.face_definition_id;
    ELSE
      SELECT e.definition_id
      INTO v_next_face
      FROM app.cube_entry e
      WHERE e.revision_id = v_new_rev_id
      ORDER BY e.id
      LIMIT 1;
    END IF;

    UPDATE app.cube
    SET current_revision_id = v_new_rev_id,
        face_definition_id = v_next_face,
        updated_at = clock_timestamp()
    WHERE id = v_cube.id;
  END LOOP;
END;
$$;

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
    PERFORM app.prune_collection_decks_for_printing(v_account_id, v_printing_id);
    PERFORM app.prune_collection_cubes_for_printing(v_account_id, v_printing_id);
  END IF;

  RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS prune_collection_lists_on_debit ON app.inventory_asset;
CREATE TRIGGER prune_collection_lists_on_debit
  AFTER UPDATE OF owned_quantity ON app.inventory_asset
  FOR EACH ROW
  WHEN (NEW.owned_quantity < OLD.owned_quantity)
  EXECUTE FUNCTION app.prune_collection_lists_on_debit();

-- One-time reconciliation for any existing Collection decks and cubes holding
-- card printings the account no longer owns.
DO $$
DECLARE
  rec record;
BEGIN
  FOR rec IN
    SELECT DISTINCT d.account_id, e.printing_id
    FROM app.deck d
    JOIN app.deck_entry e ON e.revision_id = d.current_revision_id
    WHERE d.source_kind = 'account'
      AND d.mode = 'collection'
      AND e.printing_id IS NOT NULL
      AND e.section <> 'considering'
      AND NOT app.is_unlimited_basic_land_printing(e.printing_id)
  LOOP
    PERFORM app.prune_collection_decks_for_printing(rec.account_id, rec.printing_id);
  END LOOP;

  FOR rec IN
    SELECT DISTINCT c.account_id, e.printing_id
    FROM app.cube c
    JOIN app.cube_entry e ON e.revision_id = c.current_revision_id
    WHERE c.mode = 'collection'
      AND c.archived_at IS NULL
      AND e.printing_id IS NOT NULL
      AND NOT app.is_unlimited_basic_land_printing(e.printing_id)
  LOOP
    PERFORM app.prune_collection_cubes_for_printing(rec.account_id, rec.printing_id);
  END LOOP;
END;
$$;

REVOKE ALL ON FUNCTION app.is_unlimited_basic_land_printing(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.prune_collection_decks_for_printing(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.prune_collection_cubes_for_printing(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.prune_collection_lists_on_debit()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
