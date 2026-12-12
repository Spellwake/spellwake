-- AI Draft, Sealed/Limited Deckbuilding, and Bo3 Sideboarding Parity
--
-- Gives AI seats full player parity across:
--   1. Booster / Cube Draft (pack tracking, picking, passing, pool recording)
--   2. Sealed / Limited Deckbuilding (pool validation + unlimited basic lands -> sealed deck_revision)
--   3. Best-of-3 Sideboarding between games (both Constructed multiset-preserving and Limited basic-land swaps)
--
-- All RPCs are strictly service_role SECURITY DEFINER with search_path = '' so
-- the Rust AI runtime and Cloudflare Dynamic Worker Code Mode can drive AI seats
-- through the exact same rules invariants as human players.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Live Draft Pack & Pack Item Tables for Unified Events
-- ---------------------------------------------------------------------------
ALTER TABLE app.event
  ADD COLUMN IF NOT EXISTS draft_pack_number smallint NOT NULL DEFAULT 1
    CHECK (draft_pack_number BETWEEN 1 AND 12),
  ADD COLUMN IF NOT EXISTS draft_pick_number smallint NOT NULL DEFAULT 1
    CHECK (draft_pick_number BETWEEN 1 AND 30),
  ADD COLUMN IF NOT EXISTS draft_picks_per_pack smallint NOT NULL DEFAULT 1
    CHECK (draft_picks_per_pack BETWEEN 1 AND 2),
  ADD COLUMN IF NOT EXISTS draft_pick_mode text NOT NULL DEFAULT 'one_pick'
    CHECK (draft_pick_mode IN ('one_pick', 'two_pick', 'pick_and_burn'));

CREATE TABLE IF NOT EXISTS app.event_draft_pack (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE CASCADE,
  pod_index smallint NOT NULL DEFAULT 0 CHECK (pod_index >= 0),
  pack_number smallint NOT NULL CHECK (pack_number BETWEEN 1 AND 12),
  origin_seat_index smallint NOT NULL CHECK (origin_seat_index >= 0),
  holder_participant_id uuid NOT NULL REFERENCES app.event_participant(id) ON DELETE CASCADE,
  pick_step smallint NOT NULL DEFAULT 1 CHECK (pick_step >= 1),
  awaiting_pick boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, pod_index, pack_number, origin_seat_index)
);

CREATE INDEX IF NOT EXISTS event_draft_pack_holder_idx
  ON app.event_draft_pack (event_id, holder_participant_id)
  WHERE awaiting_pick;

CREATE TABLE IF NOT EXISTS app.event_draft_item (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  pack_id uuid NOT NULL REFERENCES app.event_draft_pack(id) ON DELETE CASCADE,
  slot_index smallint NOT NULL CHECK (slot_index >= 0),
  card_definition_id uuid REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  custom_card_revision_id uuid REFERENCES app.custom_card_revision(id) ON DELETE RESTRICT,
  picked_by_participant_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  was_burned boolean NOT NULL DEFAULT false,
  picked_at timestamptz,
  UNIQUE (pack_id, slot_index),
  CHECK ((card_definition_id IS NOT NULL) <> (custom_card_revision_id IS NOT NULL))
);

CREATE INDEX IF NOT EXISTS event_draft_item_pack_avail_idx
  ON app.event_draft_item (pack_id)
  WHERE picked_by_participant_id IS NULL AND NOT was_burned;

ALTER TABLE app.event_draft_pack ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_draft_pack FORCE ROW LEVEL SECURITY;
ALTER TABLE app.event_draft_item ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_draft_item FORCE ROW LEVEL SECURITY;
REVOKE ALL ON TABLE app.event_draft_pack, app.event_draft_item
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 2. Service-Role AI Draft Discovery & Pick Submission RPCs
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_native_ai_draft_work(
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_limit integer := greatest(1, least(coalesce(p_limit, 32), 100));
  v_items jsonb;
BEGIN
  SELECT coalesce(jsonb_agg(item ORDER BY item->>'createdAt'), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'eventId', e.id,
      'participantId', ep.id,
      'seatIndex', ep.seat_index,
      'podIndex', ep.pod_index,
      'aiTier', coalesce(ep.ai_tier, 'normal'),
      'cardSource', e.card_source,
      'packId', pk.id,
      'packNumber', pk.pack_number,
      'pickNumber', pk.pick_step,
      'pickMode', e.draft_pick_mode,
      'picksRequired', least(
        CASE WHEN e.draft_pick_mode = 'two_pick' THEN 2 ELSE e.draft_picks_per_pack END,
        (SELECT count(*)::smallint FROM app.event_draft_item di
         WHERE di.pack_id = pk.id AND di.picked_by_participant_id IS NULL AND NOT di.was_burned)
      ),
      'burnRequired', (
        e.draft_pick_mode = 'pick_and_burn'
        AND (SELECT count(*) FROM app.event_draft_item di
             WHERE di.pack_id = pk.id AND di.picked_by_participant_id IS NULL AND NOT di.was_burned)
            > CASE WHEN e.draft_pick_mode = 'two_pick' THEN 2 ELSE e.draft_picks_per_pack END
      ),
      'passDirection', CASE WHEN (pk.pack_number % 2) = 1 THEN 'left' ELSE 'right' END,
      'createdAt', pk.created_at,
      'pack', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
          'itemId', di.id,
          'slotIndex', di.slot_index,
          'cardDefinitionId', di.card_definition_id,
          'printingId', di.printing_id,
          'name', coalesce(cd.name, 'Unknown Card'),
          'manaCost', coalesce(cd.mana_cost, ''),
          'typeLine', coalesce(cd.type_line, ''),
          'oracleText', coalesce(cdr.oracle_text, ''),
          'rarity', coalesce(pr.rarity, 'common')
        ) ORDER BY di.slot_index)
        FROM app.event_draft_item di
        LEFT JOIN app.card_definition cd ON cd.id = di.card_definition_id
        LEFT JOIN LATERAL (
          SELECT coalesce(r.source_metadata->>'oracle_text', '') AS oracle_text
          FROM app.card_definition_revision r
          WHERE r.definition_id = di.card_definition_id
          ORDER BY r.id DESC
          LIMIT 1
        ) cdr ON true
        LEFT JOIN app.printing pr ON pr.id = di.printing_id
        WHERE di.pack_id = pk.id
          AND di.picked_by_participant_id IS NULL
          AND NOT di.was_burned
      ), '[]'::jsonb),
      'pool', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
          'cardDefinitionId', cp.card_definition_id,
          'printingId', cp.printing_id,
          'quantity', cp.quantity,
          'name', coalesce(cd.name, 'Unknown Card'),
          'manaCost', coalesce(cd.mana_cost, ''),
          'typeLine', coalesce(cd.type_line, '')
        ) ORDER BY cp.created_at)
        FROM app.event_card_pool cp
        LEFT JOIN app.card_definition cd ON cd.id = cp.card_definition_id
        WHERE cp.event_id = e.id AND cp.participant_id = ep.id
      ), '[]'::jsonb)
    ) AS item
    FROM app.event_draft_pack pk
    JOIN app.event e ON e.id = pk.event_id
    JOIN app.event_participant ep ON ep.id = pk.holder_participant_id
    WHERE e.state = 'drafting'
      AND ep.controller_kind = 'ai'
      AND NOT ep.dropped
      AND pk.awaiting_pick
      AND EXISTS (
        SELECT 1 FROM app.event_draft_item di
        WHERE di.pack_id = pk.id
          AND di.picked_by_participant_id IS NULL
          AND NOT di.was_burned
      )
    ORDER BY pk.created_at ASC
    LIMIT v_limit
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;

CREATE OR REPLACE FUNCTION app.submit_native_ai_draft_pick(
  p_event_id uuid,
  p_participant_id uuid,
  p_item_ids uuid[],
  p_burn_item_id uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_event app.event;
  v_part app.event_participant;
  v_pack app.event_draft_pack;
  v_item app.event_draft_item;
  v_pick_id uuid;
  v_idx integer := 0;
  v_burned_count integer := 0;
  v_avail_count integer := 0;
  v_expected_picks integer := 1;
  v_next_pick_num smallint;
  v_pod_seats uuid[];
  v_seat_count integer;
  v_pass_delta integer;
  v_pod_pack record;
  v_pos integer;
  v_next_holder uuid;
  v_remaining_in_pod integer;
BEGIN
  IF p_event_id IS NULL OR p_participant_id IS NULL
     OR p_item_ids IS NULL OR coalesce(array_length(p_item_ids, 1), 0) < 1 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pick', 'invalid draft pick payload'));
  END IF;

  SELECT * INTO v_event FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR v_event.state <> 'drafting' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event is not actively drafting'));
  END IF;

  SELECT * INTO v_part
  FROM app.event_participant
  WHERE id = p_participant_id AND event_id = p_event_id AND controller_kind = 'ai' AND NOT dropped
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'AI draft seat unavailable'));
  END IF;

  SELECT * INTO v_pack
  FROM app.event_draft_pack
  WHERE event_id = p_event_id
    AND holder_participant_id = p_participant_id
    AND awaiting_pick
  ORDER BY pack_number ASC, pick_step ASC
  LIMIT 1
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pack', 'no active draft pack for AI seat'));
  END IF;

  -- Pre-validate all pick & burn selections atomically BEFORE mutating any row.
  SELECT count(*)::integer INTO v_avail_count
  FROM app.event_draft_item di
  WHERE di.pack_id = v_pack.id
    AND di.picked_by_participant_id IS NULL
    AND NOT di.was_burned;

  v_expected_picks := least(
    CASE WHEN v_event.draft_pick_mode = 'two_pick' THEN 2 ELSE v_event.draft_picks_per_pack END,
    v_avail_count
  );
  IF v_avail_count < 1 OR array_length(p_item_ids, 1) IS DISTINCT FROM v_expected_picks THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('pick', format('expected exactly %s card(s) for this draft pick', v_expected_picks))
    );
  END IF;

  IF p_burn_item_id IS NOT NULL AND v_event.draft_pick_mode <> 'pick_and_burn' THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('burn', 'burn selection is only valid in pick_and_burn draft mode')
    );
  END IF;

  IF (SELECT count(DISTINCT x) FROM unnest(p_item_ids) AS x) <> array_length(p_item_ids, 1) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pick', 'duplicate card selected in pick'));
  END IF;

  IF (
    SELECT count(*)
    FROM app.event_draft_item di
    WHERE di.pack_id = v_pack.id
      AND di.id = ANY(p_item_ids)
      AND di.picked_by_participant_id IS NULL
      AND NOT di.was_burned
  ) <> array_length(p_item_ids, 1) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('item', 'selected card is not available in pack'));
  END IF;

  IF v_event.draft_pick_mode = 'pick_and_burn' AND v_avail_count > array_length(p_item_ids, 1) THEN
    IF p_burn_item_id IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('burn', 'pick_and_burn mode requires burning a distinct card from the pack'));
    END IF;
  END IF;

  IF p_burn_item_id IS NOT NULL THEN
    IF p_burn_item_id = ANY(p_item_ids) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('burn', 'burn card must be distinct from picked card'));
    END IF;
    IF NOT EXISTS (
      SELECT 1 FROM app.event_draft_item di
      WHERE di.id = p_burn_item_id
        AND di.pack_id = v_pack.id
        AND di.picked_by_participant_id IS NULL
        AND NOT di.was_burned
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('burn', 'selected burn card is not available in pack'));
    END IF;
  END IF;

  SELECT coalesce(max(pick_number), 0)::smallint + 1 INTO v_next_pick_num
  FROM app.event_draft_pick
  WHERE event_id = p_event_id
    AND participant_id = p_participant_id
    AND pack_number = v_pack.pack_number;

  FOREACH v_pick_id IN ARRAY p_item_ids LOOP
    SELECT * INTO v_item
    FROM app.event_draft_item
    WHERE id = v_pick_id
      AND pack_id = v_pack.id
      AND picked_by_participant_id IS NULL
      AND NOT was_burned
    FOR UPDATE;

    UPDATE app.event_draft_item
    SET picked_by_participant_id = p_participant_id,
        picked_at = clock_timestamp()
    WHERE id = v_item.id;

    INSERT INTO app.event_draft_pick (
      event_id, participant_id, pack_number, pick_number,
      card_definition_id, printing_id, custom_card_revision_id,
      was_auto_picked, was_burned
    ) VALUES (
      p_event_id, p_participant_id, v_pack.pack_number,
      (v_next_pick_num + v_idx)::smallint,
      v_item.card_definition_id, v_item.printing_id, v_item.custom_card_revision_id,
      false, false
    );

    INSERT INTO app.event_card_pool (
      event_id, participant_id, card_definition_id, printing_id,
      custom_card_revision_id, quantity, source_kind
    ) VALUES (
      p_event_id, p_participant_id, v_item.card_definition_id, v_item.printing_id,
      v_item.custom_card_revision_id, 1,
      CASE WHEN v_event.card_source = 'cube_draft' THEN 'cube' ELSE 'draft' END
    );

    v_idx := v_idx + 1;
  END LOOP;

  IF p_burn_item_id IS NOT NULL THEN
    SELECT * INTO v_item
    FROM app.event_draft_item
    WHERE id = p_burn_item_id
      AND pack_id = v_pack.id
      AND picked_by_participant_id IS NULL
      AND NOT was_burned
    FOR UPDATE;

    UPDATE app.event_draft_item
    SET was_burned = true, picked_at = clock_timestamp()
    WHERE id = v_item.id;

    INSERT INTO app.event_draft_pick (
      event_id, participant_id, pack_number, pick_number,
      card_definition_id, printing_id, custom_card_revision_id,
      was_auto_picked, was_burned
    ) VALUES (
      p_event_id, p_participant_id, v_pack.pack_number,
      (v_next_pick_num + v_idx)::smallint,
      v_item.card_definition_id, v_item.printing_id, v_item.custom_card_revision_id,
      false, true
    );
    v_burned_count := 1;
  END IF;

  UPDATE app.event_draft_pack
  SET awaiting_pick = false
  WHERE id = v_pack.id;

  -- If every active pack in this pod + pack_number has completed its pick, rotate packs.
  IF NOT EXISTS (
    SELECT 1 FROM app.event_draft_pack p
    WHERE p.event_id = p_event_id
      AND p.pod_index = v_pack.pod_index
      AND p.pack_number = v_pack.pack_number
      AND p.awaiting_pick
  ) THEN
    SELECT array_agg(ep.id ORDER BY ep.seat_index ASC) INTO v_pod_seats
    FROM app.event_participant ep
    WHERE ep.event_id = p_event_id
      AND ep.pod_index = v_pack.pod_index
      AND NOT ep.dropped;

    v_seat_count := coalesce(array_length(v_pod_seats, 1), 0);
    v_pass_delta := CASE WHEN (v_pack.pack_number % 2) = 1 THEN 1 ELSE -1 END;

    SELECT count(*)::integer INTO v_remaining_in_pod
    FROM app.event_draft_item di
    JOIN app.event_draft_pack p ON p.id = di.pack_id
    WHERE p.event_id = p_event_id
      AND p.pod_index = v_pack.pod_index
      AND p.pack_number = v_pack.pack_number
      AND di.picked_by_participant_id IS NULL
      AND NOT di.was_burned;

    IF v_remaining_in_pod > 0 AND v_seat_count >= 2 THEN
      FOR v_pod_pack IN
        SELECT * FROM app.event_draft_pack p
        WHERE p.event_id = p_event_id
          AND p.pod_index = v_pack.pod_index
          AND p.pack_number = v_pack.pack_number
      LOOP
        v_pos := array_position(v_pod_seats, v_pod_pack.holder_participant_id);
        IF v_pos IS NOT NULL THEN
          v_next_holder := v_pod_seats[(((v_pos - 1) + v_pass_delta + v_seat_count) % v_seat_count) + 1];
          UPDATE app.event_draft_pack
          SET holder_participant_id = v_next_holder,
              pick_step = pick_step + 1,
              awaiting_pick = EXISTS (
                SELECT 1 FROM app.event_draft_item di
                WHERE di.pack_id = v_pod_pack.id
                  AND di.picked_by_participant_id IS NULL
                  AND NOT di.was_burned
              )
          WHERE id = v_pod_pack.id;
        END IF;
      END LOOP;
    ELSIF NOT EXISTS (
      SELECT 1 FROM app.event_draft_item di
      JOIN app.event_draft_pack p ON p.id = di.pack_id
      WHERE p.event_id = p_event_id
        AND di.picked_by_participant_id IS NULL
        AND NOT di.was_burned
    ) THEN
      -- All packs in the entire draft are empty -> transition event to deckbuilding!
      UPDATE app.event
      SET state = 'deckbuilding'
      WHERE id = p_event_id AND state = 'drafting';
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'participantId', p_participant_id,
      'pickedCount', v_idx,
      'burnedCount', v_burned_count
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 3. Service-Role AI Limited / Sealed Deckbuilding Discovery & Submission RPCs
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_native_ai_deckbuild_work(
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_limit integer := greatest(1, least(coalesce(p_limit, 32), 100));
  v_items jsonb;
BEGIN
  SELECT coalesce(jsonb_agg(item ORDER BY item->>'joinedAt'), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'eventId', e.id,
      'participantId', ep.id,
      'seatIndex', ep.seat_index,
      'aiTier', coalesce(ep.ai_tier, 'normal'),
      'cardSource', e.card_source,
      'formatKey', coalesce(f.key, 'draft'),
      'minDeckSize', CASE WHEN coalesce(f.key, '') IN ('commander', 'brawl') THEN 60 ELSE 40 END,
      'joinedAt', ep.joined_at,
      'pool', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
          'cardDefinitionId', agg.card_definition_id,
          'printingId', agg.printing_id,
          'quantity', agg.qty,
          'name', coalesce(cd.name, 'Unknown Card'),
          'manaCost', coalesce(cd.mana_cost, ''),
          'typeLine', coalesce(cd.type_line, ''),
          'oracleText', coalesce(cdr.oracle_text, '')
        ) ORDER BY coalesce(cd.name, ''))
        FROM (
          SELECT cp.card_definition_id,
                 (array_agg(cp.printing_id ORDER BY cp.created_at))[1] AS printing_id,
                 sum(cp.quantity)::integer AS qty
          FROM app.event_card_pool cp
          WHERE cp.event_id = e.id
            AND cp.participant_id = ep.id
            AND cp.card_definition_id IS NOT NULL
          GROUP BY cp.card_definition_id
        ) agg
        LEFT JOIN app.card_definition cd ON cd.id = agg.card_definition_id
        LEFT JOIN LATERAL (
          SELECT coalesce(r.source_metadata->>'oracle_text', '') AS oracle_text
          FROM app.card_definition_revision r
          WHERE r.definition_id = agg.card_definition_id
          ORDER BY r.id DESC
          LIMIT 1
        ) cdr ON true
      ), '[]'::jsonb)
    ) AS item
    FROM app.event_participant ep
    JOIN app.event e ON e.id = ep.event_id
    LEFT JOIN app.format f ON f.id = e.format_id
    WHERE e.state = 'deckbuilding'
      AND ep.controller_kind = 'ai'
      AND NOT ep.dropped
      AND ep.deck_revision_id IS NULL
      AND EXISTS (
        SELECT 1 FROM app.event_card_pool cp
        WHERE cp.event_id = e.id AND cp.participant_id = ep.id
      )
    ORDER BY ep.joined_at ASC
    LIMIT v_limit
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;

CREATE OR REPLACE FUNCTION app.submit_native_ai_limited_deck(
  p_event_id uuid,
  p_participant_id uuid,
  p_mainboard jsonb,
  p_sideboard jsonb DEFAULT '[]'::jsonb,
  p_basics jsonb DEFAULT '{}'::jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_event app.event;
  v_part app.event_participant;
  v_min_size integer := 40;
  v_main_total integer := 0;
  v_side_total integer := 0;
  v_deck_id uuid;
  v_rev_id uuid;
  v_format_id uuid;
  v_entry jsonb;
  v_def_id uuid;
  v_print_id uuid;
  v_qty integer;
  v_pool_qty integer;
  v_basic_name text;
  v_basic_qty integer;
  v_back_id uuid;
  v_sleeve_id uuid;
  v_dice_id uuid;
  v_deck_mode text;
BEGIN
  IF p_event_id IS NULL OR p_participant_id IS NULL
     OR jsonb_typeof(coalesce(p_mainboard, '[]'::jsonb)) <> 'array'
     OR jsonb_typeof(coalesce(p_sideboard, '[]'::jsonb)) <> 'array'
     OR jsonb_typeof(coalesce(p_basics, '{}'::jsonb)) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'invalid limited deck payload'));
  END IF;

  SELECT * INTO v_event FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR v_event.state <> 'deckbuilding' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event is not in deckbuilding phase'));
  END IF;

  SELECT * INTO v_part
  FROM app.event_participant
  WHERE id = p_participant_id AND event_id = p_event_id AND controller_kind = 'ai' AND NOT dropped
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'AI deckbuilding participant unavailable'));
  END IF;
  IF v_part.deck_revision_id IS NOT NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'AI limited deck already submitted'));
  END IF;

  IF v_event.format_id IS NOT NULL THEN
    v_format_id := v_event.format_id;
    IF EXISTS (SELECT 1 FROM app.format f WHERE f.id = v_format_id AND f.key IN ('commander', 'brawl')) THEN
      v_min_size := 60;
    END IF;
  ELSE
    SELECT id INTO v_format_id FROM app.format WHERE key = 'draft' LIMIT 1;
  END IF;

  -- Verify every non-basic card requested across mainboard + sideboard is within pool counts.
  FOR v_entry IN
    SELECT jsonb_build_object('defId', def_id, 'qty', sum(qty))
    FROM (
      SELECT (e->>'cardDefinitionId')::uuid AS def_id, greatest(0, (e->>'quantity')::integer) AS qty
      FROM jsonb_array_elements(p_mainboard) e
      UNION ALL
      SELECT (e->>'cardDefinitionId')::uuid AS def_id, greatest(0, (e->>'quantity')::integer) AS qty
      FROM jsonb_array_elements(coalesce(p_sideboard, '[]'::jsonb)) e
    ) combined
    WHERE def_id IS NOT NULL AND qty > 0
    GROUP BY def_id
  LOOP
    v_def_id := (v_entry->>'defId')::uuid;
    v_qty := (v_entry->>'qty')::integer;
    SELECT coalesce(sum(cp.quantity), 0)::integer INTO v_pool_qty
    FROM app.event_card_pool cp
    WHERE cp.event_id = p_event_id
      AND cp.participant_id = p_participant_id
      AND cp.card_definition_id = v_def_id;
    IF v_qty > v_pool_qty THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'requested card quantity exceeds drafted/sealed pool'));
    END IF;
  END LOOP;

  -- Pre-validate minimum mainboard size (pool cards + valid added basics) BEFORE creating app.deck.
  SELECT
    coalesce((
      SELECT sum(greatest(0, coalesce((e->>'quantity')::integer, 0)))
      FROM jsonb_array_elements(p_mainboard) e
      WHERE NULLIF(e->>'cardDefinitionId', '') IS NOT NULL
    ), 0)
    + coalesce((
      SELECT sum(greatest(0, (kv.value#>>'{}')::integer))
      FROM jsonb_each(coalesce(p_basics, '{}'::jsonb)) kv
      WHERE kv.key IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
        AND EXISTS (
          SELECT 1 FROM app.card_definition cd
          JOIN app.printing p ON p.definition_id = cd.id
          WHERE cd.name = kv.key
        )
    ), 0)
  INTO v_main_total;
  IF v_main_total < v_min_size THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('mainboard', format('limited deck must contain at least %s mainboard cards', v_min_size))
    );
  END IF;

  -- Create a system-pool deck + unsealed revision (guard_deck_entry requires inserting entries before sealing).
  SELECT id INTO v_back_id FROM app.cosmetic WHERE kind = 'back' ORDER BY id ASC LIMIT 1;
  SELECT id INTO v_sleeve_id FROM app.cosmetic WHERE kind = 'sleeve' ORDER BY id ASC LIMIT 1;
  SELECT id INTO v_dice_id FROM app.cosmetic WHERE kind = 'dice' ORDER BY id ASC LIMIT 1;
  v_deck_mode := CASE WHEN v_event.play_mode = 'collection' THEN 'collection' ELSE 'open' END;

  INSERT INTO app.deck (
    source_kind, account_id, system_pool_ref, source_manifest_ref,
    mode, format_id, name, back_id, sleeve_id, dice_id
  ) VALUES (
    'system_pool', NULL,
    'ai-limited:' || p_event_id::text || ':' || p_participant_id::text,
    'ai-limited-deckbuild-v1',
    v_deck_mode, v_format_id, 'AI Limited Deck',
    v_back_id, v_sleeve_id, v_dice_id
  ) RETURNING id INTO v_deck_id;

  INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at)
  VALUES (v_deck_id, 1, clock_timestamp(), NULL)
  RETURNING id INTO v_rev_id;

  -- Insert aggregated mainboard pool cards + unlimited basic lands in one insert-only pass
  -- (guard_deck_entry prohibits UPDATE on deck_entry, and drafted basics + added basics must sum cleanly).
  WITH main_pool_rows AS (
    SELECT
      NULLIF(e->>'cardDefinitionId', '')::uuid AS def_id,
      coalesce(
        NULLIF(e->>'printingId', '')::uuid,
        (SELECT p.id FROM app.printing p WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid LIMIT 1)
      ) AS print_id,
      greatest(0, coalesce((e->>'quantity')::integer, 0)) AS qty
    FROM jsonb_array_elements(p_mainboard) e
  ),
  basic_rows AS (
    SELECT
      b.def_id,
      b.print_id,
      greatest(0, (kv.value#>>'{}')::integer) AS qty
    FROM jsonb_each(coalesce(p_basics, '{}'::jsonb)) kv
    JOIN LATERAL (
      SELECT cd.id AS def_id, p.id AS print_id
      FROM app.card_definition cd
      JOIN app.printing p ON p.definition_id = cd.id
      WHERE cd.name = kv.key
      LIMIT 1
    ) b ON true
    WHERE kv.key IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
  ),
  combined_main AS (
    SELECT def_id, print_id, sum(qty)::integer AS qty
    FROM (
      SELECT def_id, print_id, qty FROM main_pool_rows
      UNION ALL
      SELECT def_id, print_id, qty FROM basic_rows
    ) all_main
    WHERE def_id IS NOT NULL AND qty > 0
    GROUP BY def_id, print_id
  ),
  inserted_main AS (
    INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
    SELECT v_rev_id, 'main', def_id, print_id, qty
    FROM combined_main
    RETURNING quantity
  )
  SELECT coalesce(sum(quantity), 0)::integer INTO v_main_total FROM inserted_main;

  IF v_main_total < v_min_size THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'AI limited mainboard is below minimum deck size';
  END IF;

  -- Insert aggregated sideboard cards.
  WITH side_rows AS (
    SELECT
      NULLIF(e->>'cardDefinitionId', '')::uuid AS def_id,
      coalesce(
        NULLIF(e->>'printingId', '')::uuid,
        (SELECT p.id FROM app.printing p WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid LIMIT 1)
      ) AS print_id,
      greatest(0, coalesce((e->>'quantity')::integer, 0)) AS qty
    FROM jsonb_array_elements(coalesce(p_sideboard, '[]'::jsonb)) e
  ),
  grouped_side AS (
    SELECT def_id, print_id, sum(qty)::integer AS qty
    FROM side_rows
    WHERE def_id IS NOT NULL AND qty > 0
    GROUP BY def_id, print_id
  ),
  inserted_side AS (
    INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
    SELECT v_rev_id, 'sideboard', def_id, print_id, qty
    FROM grouped_side
    RETURNING quantity
  )
  SELECT coalesce(sum(quantity), 0)::integer INTO v_side_total FROM inserted_side;

  -- Seal revision now that all entries are inserted, and point deck.current_revision_id to it.
  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = v_rev_id;
  UPDATE app.deck SET current_revision_id = v_rev_id WHERE id = v_deck_id;

  UPDATE app.event_participant
  SET deck_revision_id = v_rev_id
  WHERE id = p_participant_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'deckRevisionId', v_rev_id,
      'mainboardCount', v_main_total,
      'sideboardCount', v_side_total
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 4. Service-Role AI Bo3 Sideboarding (Between-Game) Discovery & Reply RPCs
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_native_ai_between_game_work(
  p_limit integer DEFAULT 32
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_limit integer := greatest(1, least(coalesce(p_limit, 32), 100));
  v_items jsonb;
BEGIN
  SELECT coalesce(jsonb_agg(item ORDER BY item->>'createdAt'), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'decisionId', d.id,
      'matchId', m.id,
      'seatId', s.id,
      'afterGameId', d.after_game_id,
      'expectedRevision', m.revision::text,
      'sourceRevisionId', s.source_revision_id,
      'aiTier', coalesce(s.ai_tier, 'normal'),
      'formatKey', coalesce(f.key, 'standard'),
      'isLimited', coalesce(f.key, '') IN ('draft', 'sealed', 'cube', 'limited'),
      'minDeckSize', CASE WHEN coalesce(f.key, '') IN ('draft', 'sealed', 'cube', 'limited') THEN 40 ELSE 60 END,
      'createdAt', d.opened_at,
      'mainboard', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
          'cardDefinitionId', e.definition_id,
          'printingId', e.printing_id,
          'quantity', e.quantity,
          'name', coalesce(cd.name, 'Unknown Card'),
          'manaCost', coalesce(cd.mana_cost, ''),
          'typeLine', coalesce(cd.type_line, '')
        ) ORDER BY coalesce(cd.name, ''))
        FROM app.deck_entry e
        LEFT JOIN app.card_definition cd ON cd.id = e.definition_id
        WHERE e.revision_id = s.source_revision_id AND e.section = 'main'
      ), '[]'::jsonb),
      'sideboard', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
          'cardDefinitionId', e.definition_id,
          'printingId', e.printing_id,
          'quantity', e.quantity,
          'name', coalesce(cd.name, 'Unknown Card'),
          'manaCost', coalesce(cd.mana_cost, ''),
          'typeLine', coalesce(cd.type_line, '')
        ) ORDER BY coalesce(cd.name, ''))
        FROM app.deck_entry e
        LEFT JOIN app.card_definition cd ON cd.id = e.definition_id
        WHERE e.revision_id = s.source_revision_id AND e.section = 'sideboard'
      ), '[]'::jsonb)
    ) AS item
    FROM app.between_game_decision d
    JOIN app.match m ON m.id = d.match_id
    JOIN app.match_seat s ON s.id = d.seat_id
    LEFT JOIN app.format f ON f.id = m.format_id
    WHERE d.state = 'pending'
      AND d.after_game_id IS NOT NULL
      AND m.state = 'between_games'
      AND s.controller_kind = 'ai'
      AND (d.deadline_at IS NULL OR d.deadline_at > clock_timestamp())
    ORDER BY d.opened_at ASC
    LIMIT v_limit
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;

CREATE OR REPLACE FUNCTION app.submit_native_ai_between_game_reply(
  p_decision_id uuid,
  p_expected numeric,
  p_keep_deck boolean DEFAULT true,
  p_mainboard jsonb DEFAULT '[]'::jsonb,
  p_sideboard jsonb DEFAULT '[]'::jsonb,
  p_basics jsonb DEFAULT '{}'::jsonb,
  p_request uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_dec app.between_game_decision;
  v_match app.match;
  v_seat app.match_seat;
  v_orig app.deck_revision;
  v_format_key text := '';
  v_is_limited boolean := false;
  v_chosen_rev_id uuid;
  v_next_rev_num integer;
  v_entry jsonb;
  v_def_id uuid;
  v_print_id uuid;
  v_qty integer;
  v_basic_name text;
  v_basic_qty integer;
  v_prior_index numeric;
  v_game_id uuid;
  v_req uuid := coalesce(p_request, gen_random_uuid());
  v_reply_res jsonb;
BEGIN
  IF p_decision_id IS NULL OR p_expected IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('decision', 'invalid between-game parameters'));
  END IF;

  SELECT * INTO v_dec FROM app.between_game_decision WHERE id = p_decision_id FOR NO KEY UPDATE;
  IF NOT FOUND OR v_dec.state <> 'pending' OR v_dec.after_game_id IS NULL
     OR (v_dec.deadline_at IS NOT NULL AND v_dec.deadline_at <= clock_timestamp()) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('decision', 'between-game decision unavailable'));
  END IF;

  SELECT * INTO v_match FROM app.match WHERE id = v_dec.match_id FOR NO KEY UPDATE;
  SELECT * INTO v_seat FROM app.match_seat WHERE id = v_dec.seat_id FOR SHARE;
  IF NOT FOUND OR v_seat.controller_kind <> 'ai' OR v_match.state <> 'between_games' OR v_match.revision <> p_expected THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('basis', 'stale or unavailable between-game state'));
  END IF;

  SELECT coalesce(f.key, '') INTO v_format_key FROM app.format f WHERE f.id = v_match.format_id;
  v_is_limited := v_format_key IN ('draft', 'sealed', 'cube', 'limited');

  IF coalesce(p_keep_deck, true) THEN
    v_chosen_rev_id := v_seat.source_revision_id;
  ELSE
    SELECT * INTO v_orig FROM app.deck_revision WHERE id = v_seat.source_revision_id FOR SHARE;

    -- For Constructed Bo3, pre-validate no basic-land injection, >= 60 mainboard, and exact multiset BEFORE creating deck_revision!
    IF NOT v_is_limited THEN
      IF EXISTS (
        SELECT 1 FROM jsonb_each(coalesce(p_basics, '{}'::jsonb)) kv
        WHERE greatest(0, (kv.value#>>'{}')::integer) > 0
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('basics', 'constructed sideboarding cannot inject basic lands')
        );
      END IF;
      IF coalesce((
        SELECT sum(greatest(0, coalesce((e->>'quantity')::integer, 0)))
        FROM jsonb_array_elements(coalesce(p_mainboard, '[]'::jsonb)) e
        WHERE NULLIF(e->>'cardDefinitionId', '') IS NOT NULL
      ), 0) < 60 THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('mainboard', 'constructed deck must contain at least 60 mainboard cards')
        );
      END IF;
      IF EXISTS (
        WITH orig_printings AS (
          SELECT DISTINCT ON (definition_id) definition_id, printing_id
          FROM app.deck_entry
          WHERE revision_id = v_seat.source_revision_id
          ORDER BY definition_id, printing_id NULLS LAST
        ),
        submitted_all AS (
          SELECT
            NULLIF(e->>'cardDefinitionId', '')::uuid AS definition_id,
            CASE
              WHEN NULLIF(e->>'printingId', '') IS NOT NULL THEN NULLIF(e->>'printingId', '')::uuid
              WHEN EXISTS (SELECT 1 FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid) THEN
                (SELECT op.printing_id FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid)
              ELSE
                (SELECT p.id FROM app.printing p WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid LIMIT 1)
            END AS printing_id,
            greatest(0, coalesce((e->>'quantity')::integer, 0)) AS qty
          FROM (
            SELECT value AS e FROM jsonb_array_elements(coalesce(p_mainboard, '[]'::jsonb))
            UNION ALL
            SELECT value AS e FROM jsonb_array_elements(coalesce(p_sideboard, '[]'::jsonb))
          ) raw_e
        ),
        submitted_grouped AS (
          SELECT definition_id, printing_id, sum(qty)::numeric AS total_qty
          FROM submitted_all
          WHERE definition_id IS NOT NULL AND qty > 0
          GROUP BY definition_id, printing_id
        ),
        orig_grouped AS (
          SELECT definition_id, printing_id, sum(quantity)::numeric AS total_qty
          FROM app.deck_entry
          WHERE revision_id = v_seat.source_revision_id
          GROUP BY definition_id, printing_id
        )
        (SELECT definition_id, printing_id, total_qty FROM submitted_grouped
         EXCEPT
         SELECT definition_id, printing_id, total_qty FROM orig_grouped)
        UNION ALL
        (SELECT definition_id, printing_id, total_qty FROM orig_grouped
         EXCEPT
         SELECT definition_id, printing_id, total_qty FROM submitted_grouped)
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('sideboard', 'constructed sideboard must preserve exact card pool multiset')
        );
      END IF;
    ELSE
      -- For Limited Bo3, pre-validate >= 40 mainboard (including unlimited basics) AND
      -- enforce that every non-basic card requested across mainboard + sideboard is within
      -- the seat's original registered pool (source_revision_id).
      IF (
        coalesce((
          SELECT sum(greatest(0, coalesce((e->>'quantity')::integer, 0)))
          FROM jsonb_array_elements(coalesce(p_mainboard, '[]'::jsonb)) e
          WHERE NULLIF(e->>'cardDefinitionId', '') IS NOT NULL
        ), 0)
        + coalesce((
          SELECT sum(greatest(0, (kv.value#>>'{}')::integer))
          FROM jsonb_each(coalesce(p_basics, '{}'::jsonb)) kv
          WHERE kv.key IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
            AND EXISTS (
              SELECT 1 FROM app.card_definition cd
              JOIN app.printing p ON p.definition_id = cd.id
              WHERE cd.name = kv.key
            )
        ), 0)
      ) < 40 THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('mainboard', 'limited deck must contain at least 40 mainboard cards')
        );
      END IF;

      IF EXISTS (
        WITH requested_non_basics AS (
          SELECT
            NULLIF(e->>'cardDefinitionId', '')::uuid AS definition_id,
            sum(greatest(0, coalesce((e->>'quantity')::integer, 0)))::numeric AS req_qty
          FROM (
            SELECT value AS e FROM jsonb_array_elements(coalesce(p_mainboard, '[]'::jsonb))
            UNION ALL
            SELECT value AS e FROM jsonb_array_elements(coalesce(p_sideboard, '[]'::jsonb))
          ) raw_e
          LEFT JOIN app.card_definition cd ON cd.id = NULLIF(e->>'cardDefinitionId', '')::uuid
          WHERE NULLIF(e->>'cardDefinitionId', '') IS NOT NULL
            AND coalesce(cd.name, '') NOT IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
          GROUP BY NULLIF(e->>'cardDefinitionId', '')::uuid
          HAVING sum(greatest(0, coalesce((e->>'quantity')::integer, 0))) > 0
        ),
        orig_non_basics AS (
          SELECT de.definition_id, sum(de.quantity)::numeric AS avail_qty
          FROM app.deck_entry de
          WHERE de.revision_id = v_seat.source_revision_id
          GROUP BY de.definition_id
        )
        SELECT 1
        FROM requested_non_basics req
        LEFT JOIN orig_non_basics orig ON orig.definition_id = req.definition_id
        WHERE req.req_qty > coalesce(orig.avail_qty, 0)
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('pool', 'limited sideboard requested non-basic cards outside registered pool')
        );
      END IF;
    END IF;

    -- Serialize revision_number allocation on shared system_pool decks.
    PERFORM id FROM app.deck WHERE id = v_orig.deck_id FOR UPDATE;
    SELECT coalesce(max(revision_number), 0) + 1 INTO v_next_rev_num
    FROM app.deck_revision WHERE deck_id = v_orig.deck_id;

    INSERT INTO app.deck_revision (deck_id, revision_number, created_at, sealed_at)
    VALUES (v_orig.deck_id, v_next_rev_num, clock_timestamp(), NULL)
    RETURNING id INTO v_chosen_rev_id;

    -- Insert aggregated mainboard (+ unlimited basics for Limited), preserving exact original printing_id (even NULL) for Constructed pool-preservation parity.
    WITH orig_printings AS (
      SELECT DISTINCT ON (definition_id) definition_id, printing_id
      FROM app.deck_entry
      WHERE revision_id = v_seat.source_revision_id
      ORDER BY definition_id, printing_id NULLS LAST
    ),
    main_rows AS (
      SELECT
        NULLIF(e->>'cardDefinitionId', '')::uuid AS def_id,
        CASE
          WHEN NULLIF(e->>'printingId', '') IS NOT NULL THEN NULLIF(e->>'printingId', '')::uuid
          WHEN EXISTS (SELECT 1 FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid) THEN
            (SELECT op.printing_id FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid)
          ELSE
            (SELECT p.id FROM app.printing p WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid LIMIT 1)
        END AS print_id,
        greatest(0, coalesce((e->>'quantity')::integer, 0)) AS qty
      FROM jsonb_array_elements(coalesce(p_mainboard, '[]'::jsonb)) e
    ),
    basic_rows AS (
      SELECT
        b.def_id,
        b.print_id,
        greatest(0, (kv.value#>>'{}')::integer) AS qty
      FROM jsonb_each(coalesce(p_basics, '{}'::jsonb)) kv
      JOIN LATERAL (
        SELECT cd.id AS def_id, p.id AS print_id
        FROM app.card_definition cd
        JOIN app.printing p ON p.definition_id = cd.id
        WHERE cd.name = kv.key
        LIMIT 1
      ) b ON true
      WHERE v_is_limited AND kv.key IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
    ),
    grouped_main AS (
      SELECT def_id, print_id, sum(qty)::integer AS qty
      FROM (
        SELECT def_id, print_id, qty FROM main_rows
        UNION ALL
        SELECT def_id, print_id, qty FROM basic_rows
      ) all_main
      WHERE def_id IS NOT NULL AND qty > 0
      GROUP BY def_id, print_id
    )
    INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
    SELECT v_chosen_rev_id, 'main', def_id, print_id, qty
    FROM grouped_main;

    WITH orig_printings AS (
      SELECT DISTINCT ON (definition_id) definition_id, printing_id
      FROM app.deck_entry
      WHERE revision_id = v_seat.source_revision_id
      ORDER BY definition_id, printing_id NULLS LAST
    ),
    side_rows AS (
      SELECT
        NULLIF(e->>'cardDefinitionId', '')::uuid AS def_id,
        CASE
          WHEN NULLIF(e->>'printingId', '') IS NOT NULL THEN NULLIF(e->>'printingId', '')::uuid
          WHEN EXISTS (SELECT 1 FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid) THEN
            (SELECT op.printing_id FROM orig_printings op WHERE op.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid)
          ELSE
            (SELECT p.id FROM app.printing p WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid LIMIT 1)
        END AS print_id,
        greatest(0, coalesce((e->>'quantity')::integer, 0)) AS qty
      FROM jsonb_array_elements(coalesce(p_sideboard, '[]'::jsonb)) e
    ),
    grouped_side AS (
      SELECT def_id, print_id, sum(qty)::integer AS qty
      FROM side_rows
      WHERE def_id IS NOT NULL AND qty > 0
      GROUP BY def_id, print_id
    )
    INSERT INTO app.deck_entry (revision_id, section, definition_id, printing_id, quantity)
    SELECT v_chosen_rev_id, 'sideboard', def_id, print_id, qty
    FROM grouped_side;

    UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = v_chosen_rev_id;

    -- For Constructed Bo3, strictly verify exact card-pool preservation (fallback to original if mismatched).
    IF NOT v_is_limited AND EXISTS (
      (SELECT definition_id, printing_id, sum(quantity) FROM app.deck_entry WHERE revision_id = v_chosen_rev_id GROUP BY definition_id, printing_id
       EXCEPT
       SELECT definition_id, printing_id, sum(quantity) FROM app.deck_entry WHERE revision_id = v_seat.source_revision_id GROUP BY definition_id, printing_id)
      UNION ALL
      (SELECT definition_id, printing_id, sum(quantity) FROM app.deck_entry WHERE revision_id = v_seat.source_revision_id GROUP BY definition_id, printing_id
       EXCEPT
       SELECT definition_id, printing_id, sum(quantity) FROM app.deck_entry WHERE revision_id = v_chosen_rev_id GROUP BY definition_id, printing_id)
    ) THEN
      v_chosen_rev_id := v_seat.source_revision_id;
    END IF;
  END IF;

  -- For Constructed or unchanged deck, delegate cleanly through canonical reply_between_games when limited swap isn't needed.
  IF NOT v_is_limited OR v_chosen_rev_id = v_seat.source_revision_id THEN
    v_reply_res := app.reply_between_games(
      p_decision_id,
      p_expected,
      v_chosen_rev_id,
      'ai-sideboard-' || v_req::text,
      'ai-sideboard-v1',
      v_req
    );
    IF v_reply_res->>'status' = 'success' THEN
      RETURN jsonb_set(v_reply_res, '{data,selectedDeckRevisionId}', to_jsonb(v_chosen_rev_id::text), true);
    END IF;
    RETURN v_reply_res;
  END IF;

  -- Limited Bo3 sideboarding allows unlimited basic land adjustments between games.
  UPDATE app.between_game_decision
  SET state = 'answered',
      selected_deck_revision_id = v_chosen_rev_id,
      reply_ref = 'ai-limited-sideboard-' || v_req::text
  WHERE id = v_dec.id;

  IF NOT EXISTS (
    SELECT 1 FROM app.between_game_decision
    WHERE match_id = v_match.id AND after_game_id = v_dec.after_game_id AND state = 'pending'
  ) THEN
    SELECT game_index INTO STRICT v_prior_index FROM app.game WHERE id = v_dec.after_game_id;
    INSERT INTO app.game (match_id, game_index, state, accepted_revision)
    VALUES (v_match.id, v_prior_index + 1, 'reserved', 0)
    RETURNING id INTO v_game_id;
    UPDATE app.match
    SET state = 'ready', reserved_game_id = v_game_id, revision = revision + 1
    WHERE id = v_match.id;
    INSERT INTO app.durable_handoff (match_id, game_id, source_ref, destination, kind, state)
    VALUES (v_match.id, v_game_id, v_game_id::text, 'game_host', 'reserved_game', 'pending');
  ELSE
    UPDATE app.match SET revision = revision + 1 WHERE id = v_match.id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'resourceId', v_dec.id,
      'revision', (v_match.revision + 1)::text,
      'selectedDeckRevisionId', v_chosen_rev_id,
      'reservedGameId', coalesce(v_game_id::text, '')
    )
  );
END $$;

REVOKE ALL ON FUNCTION
  app.read_native_ai_draft_work(integer),
  app.submit_native_ai_draft_pick(uuid, uuid, uuid[], uuid),
  app.read_native_ai_deckbuild_work(integer),
  app.submit_native_ai_limited_deck(uuid, uuid, jsonb, jsonb, jsonb),
  app.read_native_ai_between_game_work(integer),
  app.submit_native_ai_between_game_reply(uuid, numeric, boolean, jsonb, jsonb, jsonb, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.read_native_ai_draft_work(integer),
  app.submit_native_ai_draft_pick(uuid, uuid, uuid[], uuid),
  app.read_native_ai_deckbuild_work(integer),
  app.submit_native_ai_limited_deck(uuid, uuid, jsonb, jsonb, jsonb),
  app.read_native_ai_between_game_work(integer),
  app.submit_native_ai_between_game_reply(uuid, numeric, boolean, jsonb, jsonb, jsonb, uuid)
  TO service_role;

COMMIT;
