-- Deal packs and enable live draft/deckbuild views & pick submission for
-- player-hosted Limited events (`booster_draft`, `sealed_deck`, `cube_draft`),
-- using the same `event_draft_pack` / `event_draft_item` / `event_card_pool`
-- pipeline as scheduled phantom Limited events.

BEGIN;

-- 1. Trigger function: deal packs/pools when a player-hosted Limited event
--    transitions from `lobby` into `drafting` or `deckbuilding`.
CREATE OR REPLACE FUNCTION app.deal_player_limited()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  is_draft boolean := NEW.card_source IN ('booster_draft', 'cube_draft');
  is_cube boolean := NEW.card_source = 'cube_draft';
  seat record;
  seat_no integer := 0;
  pack_count integer := 3;
  pack_size integer := 15;
  products uuid[] := ARRAY[]::uuid[];
  mix_elem jsonb;
  mix_qty integer;
  mix_sp_id uuid;
  sp_row app.sealed_product;
  kit_boosters uuid[];
  b_id uuid;
  product uuid;
  drawn jsonb;
  pack_id uuid;
  n integer;
  cube_def_ids uuid[];
  cube_print_ids uuid[];
  cursor_idx integer := 1;
  slot_i integer;
  card_idx integer;
BEGIN
  -- Idempotent guard: never deal twice for the same event.
  IF EXISTS (SELECT 1 FROM app.event_draft_pack WHERE event_id = NEW.id)
     OR EXISTS (SELECT 1 FROM app.event_card_pool WHERE event_id = NEW.id) THEN
    RETURN NEW;
  END IF;

  IF is_cube THEN
    SELECT
      coalesce(c.default_pack_count, 3)::integer,
      coalesce(c.default_pack_size, 15)::integer
    INTO pack_count, pack_size
    FROM app.cube_revision cr
    JOIN app.cube c ON c.id = cr.cube_id
    WHERE cr.id = NEW.cube_revision_id;

    IF NOT FOUND THEN
      RAISE EXCEPTION 'Missing cube revision for player-hosted cube draft %', NEW.id;
    END IF;

    -- Expand cube entries by quantity, resolve a printing for each card, and shuffle.
    WITH expanded AS (
      SELECT
        ce.definition_id,
        coalesce(
          ce.printing_id,
          (
            SELECT p.id
            FROM app.printing p
            WHERE p.definition_id = ce.definition_id
            ORDER BY p.id
            LIMIT 1
          )
        ) AS printing_id
      FROM app.cube_entry ce
      CROSS JOIN LATERAL generate_series(1, greatest(1, ce.quantity::integer)) g
      WHERE ce.revision_id = NEW.cube_revision_id
    ),
    shuffled AS (
      SELECT definition_id, printing_id
      FROM expanded
      WHERE printing_id IS NOT NULL
      ORDER BY random()
    )
    SELECT
      coalesce(array_agg(definition_id), ARRAY[]::uuid[]),
      coalesce(array_agg(printing_id), ARRAY[]::uuid[])
    INTO cube_def_ids, cube_print_ids
    FROM shuffled;

    IF cardinality(cube_def_ids) = 0 THEN
      RAISE EXCEPTION 'Cube revision % has no playable cards to deal', NEW.cube_revision_id;
    END IF;

    FOR seat IN
      SELECT id, pod_index, seat_index
      FROM app.event_participant
      WHERE event_id = NEW.id AND NOT dropped
      ORDER BY pod_index, seat_index
    LOOP
      FOR n IN 1..pack_count LOOP
        INSERT INTO app.event_draft_pack(
          event_id, pod_index, pack_number, origin_seat_index,
          holder_participant_id, awaiting_pick, phantom_product_id
        )
        VALUES (NEW.id, seat.pod_index, n, seat.seat_index, seat.id, n = 1, NULL)
        RETURNING id INTO pack_id;

        FOR slot_i IN 0..(pack_size - 1) LOOP
          IF cursor_idx > cardinality(cube_def_ids) THEN
            EXIT;
          END IF;
          card_idx := cursor_idx;
          cursor_idx := cursor_idx + 1;

          INSERT INTO app.event_draft_item(
            pack_id, slot_index, card_definition_id, printing_id
          )
          VALUES (
            pack_id,
            slot_i,
            cube_def_ids[card_idx],
            cube_print_ids[card_idx]
          );
        END LOOP;
      END LOOP;
    END LOOP;

    RETURN NEW;
  END IF;

  -- Booster Draft (3 packs/seat) or Sealed Deck (6 packs/seat).
  pack_count := CASE WHEN is_draft THEN 3 ELSE 6 END;

  -- Collect sealed product IDs from pack_mix (expanding Prerelease Kits into their boosters).
  IF NEW.pack_mix IS NOT NULL AND jsonb_typeof(NEW.pack_mix) = 'array' THEN
    FOR mix_elem IN SELECT value FROM jsonb_array_elements(NEW.pack_mix) LOOP
      mix_sp_id := NULLIF(mix_elem->>'sealedProductId', '')::uuid;
      mix_qty := greatest(1, coalesce((mix_elem->>'quantity')::integer, 1));
      IF mix_sp_id IS NULL THEN
        CONTINUE;
      END IF;
      SELECT * INTO sp_row FROM app.sealed_product WHERE id = mix_sp_id;
      IF NOT FOUND THEN
        CONTINUE;
      END IF;
      FOR n IN 1..mix_qty LOOP
        IF coalesce(sp_row.pack_equivalent_units, 1) > 1 THEN
          kit_boosters := app.phantom_kit_boosters(sp_row);
          FOREACH b_id IN ARRAY coalesce(kit_boosters, ARRAY[]::uuid[]) LOOP
            products := array_append(products, b_id);
          END LOOP;
        ELSE
          products := array_append(products, sp_row.id);
        END IF;
      END LOOP;
    END LOOP;
  END IF;

  -- Fallback to required_sealed_product_id if pack_mix was empty.
  IF cardinality(products) = 0 AND NEW.required_sealed_product_id IS NOT NULL THEN
    SELECT * INTO sp_row FROM app.sealed_product WHERE id = NEW.required_sealed_product_id;
    IF FOUND THEN
      IF coalesce(sp_row.pack_equivalent_units, 1) > 1 THEN
        products := coalesce(app.phantom_kit_boosters(sp_row), ARRAY[sp_row.id]);
      ELSE
        products := ARRAY[sp_row.id];
      END IF;
    END IF;
  END IF;

  IF cardinality(products) = 0 THEN
    RAISE EXCEPTION 'Missing sealed booster product configuration for Limited event %', NEW.id;
  END IF;

  IF NEW.phantom_product_id IS NULL THEN
    NEW.phantom_product_id := products[1];
  END IF;

  FOR seat IN
    SELECT id, pod_index, seat_index
    FROM app.event_participant
    WHERE event_id = NEW.id AND NOT dropped
    ORDER BY pod_index, seat_index
  LOOP
    FOR n IN 1..pack_count LOOP
      product := products[1 + mod(seat_no * pack_count + n - 1, cardinality(products))];
      drawn := app.draw_sealed_product_v1(product, app.new_pack_seed_v1())->'contents';
      IF drawn IS NULL OR jsonb_typeof(drawn) <> 'array' OR jsonb_array_length(drawn) = 0 THEN
        RAISE EXCEPTION 'Booster product % drew zero cards for Limited event %', product, NEW.id;
      END IF;

      IF is_draft THEN
        INSERT INTO app.event_draft_pack(
          event_id, pod_index, pack_number, origin_seat_index,
          holder_participant_id, awaiting_pick, phantom_product_id
        )
        VALUES (NEW.id, seat.pod_index, n, seat.seat_index, seat.id, n = 1, product)
        RETURNING id INTO pack_id;

        INSERT INTO app.event_draft_item(pack_id, slot_index, card_definition_id, printing_id)
        SELECT pack_id, row_number() OVER (ORDER BY c.ord, copy) - 1, p.definition_id, p.id
        FROM jsonb_array_elements(drawn) WITH ORDINALITY c(item, ord)
        CROSS JOIN LATERAL generate_series(1, greatest(1, (c.item->>'quantity')::integer)) copy
        JOIN app.printing p ON p.id = (c.item->>'printingId')::uuid;
      ELSE
        INSERT INTO app.event_card_pool(
          event_id, participant_id, card_definition_id, printing_id, quantity, source_kind
        )
        SELECT
          NEW.id,
          seat.id,
          p.definition_id,
          p.id,
          greatest(1, (c.item->>'quantity')::integer)::smallint,
          'sealed'
        FROM jsonb_array_elements(drawn) c(item)
        JOIN app.printing p ON p.id = (c.item->>'printingId')::uuid;
      END IF;
    END LOOP;
    seat_no := seat_no + 1;
  END LOOP;

  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.deal_player_limited()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

DROP TRIGGER IF EXISTS event_deal_player_limited ON app.event;
CREATE TRIGGER event_deal_player_limited
  BEFORE UPDATE OF state ON app.event
  FOR EACH ROW
  WHEN (
    OLD.state = 'lobby'
    AND NEW.state IN ('drafting', 'deckbuilding')
    AND NEW.origin = 'player'
    AND NEW.card_source IN ('booster_draft', 'sealed_deck', 'cube_draft')
  )
  EXECUTE FUNCTION app.deal_player_limited();

-- 2. Extend app.phantom_seat_view(uuid) so both system-scheduled phantom
--    events AND player-hosted Limited events return the active pack & pool.
CREATE OR REPLACE FUNCTION app.phantom_seat_view(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SET search_path = ''
AS $function$
DECLARE
  seat uuid;
  active_pack app.event_draft_pack;
  cards jsonb;
  pool jsonb;
  label text;
BEGIN
  SELECT
    ep.id,
    coalesce(NULLIF(btrim(e.pack_mix_label), ''), e.title)
  INTO seat, label
  FROM app.event_participant ep
  JOIN app.event e ON e.id = ep.event_id
  LEFT JOIN app.collection_scheduled_occurrence o ON o.unified_event_id = e.id
  WHERE ep.event_id = p_event_id
    AND ep.account_id = app.current_account_id()
    AND NOT ep.dropped
    AND e.state IN ('drafting', 'deckbuilding')
    AND (
      (
        e.origin = 'system_scheduled'
        AND o.id IS NOT NULL
        AND o.required_product_qty = 0
        AND e.limited_ownership IN ('system_phantom', 'open_free')
      )
      OR (
        e.origin = 'player'
        AND e.card_source IN ('booster_draft', 'sealed_deck', 'cube_draft')
      )
    );
  IF NOT FOUND THEN RETURN NULL; END IF;

  SELECT * INTO active_pack
  FROM app.event_draft_pack
  WHERE event_id = p_event_id
    AND holder_participant_id = seat
    AND awaiting_pick
  ORDER BY pack_number
  LIMIT 1;

  WITH visible AS (
    SELECT di.id, di.printing_id, di.slot_index AS position, 1 AS qty, true AS in_pack
    FROM app.event_draft_item di
    WHERE di.pack_id = active_pack.id
      AND di.picked_by_participant_id IS NULL
      AND NOT di.was_burned
    UNION ALL
    SELECT cp.id, cp.printing_id, 0, cp.quantity, false
    FROM app.event_card_pool cp
    WHERE cp.event_id = p_event_id
      AND cp.participant_id = seat
  ), details AS (
    SELECT v.*, jsonb_build_object(
      'id', v.id,
      'quantity', qty,
      'name', cd.name,
      'manaCost', coalesce(cd.mana_cost, ''),
      'manaValue', coalesce(cd.mana_value, 0),
      'colors', coalesce(to_jsonb(cd.colors), '[]'::jsonb),
      'typeLine', coalesce(cd.type_line, ''),
      'rarity', p.rarity,
      'faceUrl', p.image_ref
    ) AS info
    FROM visible v
    JOIN app.printing p ON p.id = v.printing_id
    JOIN app.card_definition cd ON cd.id = p.definition_id
  )
  SELECT
    jsonb_agg(info ORDER BY position) FILTER (WHERE in_pack),
    jsonb_agg(info ORDER BY id) FILTER (WHERE NOT in_pack)
  INTO cards, pool
  FROM details;

  RETURN jsonb_build_object(
    'packId', active_pack.id,
    'packNumber', active_pack.pack_number,
    'pickNumber', active_pack.pick_step,
    'pack', coalesce(cards, '[]'),
    'pool', coalesce(pool, '[]'),
    'label', label
  );
END $function$;

-- 3. Extend app.submit_phantom_action(uuid, uuid[], jsonb) for player-hosted
--    Limited events (`booster_draft`, `sealed_deck`, `cube_draft`) as well.
CREATE OR REPLACE FUNCTION app.submit_phantom_action(
  p_event_id uuid,
  p_item_ids uuid[],
  p_basics jsonb DEFAULT NULL::jsonb
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $function$
DECLARE
  seat uuid;
  phase text;
  main jsonb;
  side jsonb;
  available integer;
BEGIN
  SELECT ep.id, e.state INTO seat, phase
  FROM app.event e
  JOIN app.event_participant ep ON ep.event_id = e.id
  LEFT JOIN app.collection_scheduled_occurrence o ON o.unified_event_id = e.id
  WHERE e.id = p_event_id
    AND (
      (
        e.origin = 'system_scheduled'
        AND o.id IS NOT NULL
        AND o.required_product_qty = 0
        AND e.limited_ownership IN ('system_phantom', 'open_free')
      )
      OR (
        e.origin = 'player'
        AND e.card_source IN ('booster_draft', 'sealed_deck', 'cube_draft')
      )
    )
    AND ep.controller_kind = 'human'
    AND ep.account_id = app.current_account_id()
    AND NOT ep.dropped
  FOR UPDATE OF e;

  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  IF phase = 'drafting' AND p_basics IS NULL AND cardinality(p_item_ids) >= 1 THEN
    RETURN app.submit_native_ai_draft_pick(p_event_id, seat, p_item_ids, NULL);
  END IF;

  IF phase <> 'deckbuilding' OR jsonb_typeof(p_basics) IS DISTINCT FROM 'object'
     OR p_item_ids IS NULL OR cardinality(p_item_ids) > 256 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'invalid phase or selection'));
  END IF;

  IF EXISTS (
    SELECT FROM jsonb_each_text(p_basics) b
    WHERE key NOT IN ('Plains', 'Island', 'Swamp', 'Mountain', 'Forest')
       OR value IS NULL
       OR value !~ '^[0-9]{1,2}$'
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'invalid basic lands'));
  END IF;

  WITH chosen AS (SELECT id, count(*) AS qty FROM unnest(p_item_ids) id GROUP BY id),
  entries AS (
    SELECT
      jsonb_build_object('cardDefinitionId', cp.card_definition_id, 'printingId', cp.printing_id) AS card,
      least(cp.quantity, coalesce(ch.qty, 0)) AS used,
      cp.quantity AS total
    FROM app.event_card_pool cp
    LEFT JOIN chosen ch ON ch.id = cp.id
    WHERE cp.event_id = p_event_id AND cp.participant_id = seat
  )
  SELECT
    jsonb_agg(card || jsonb_build_object('quantity', used)) FILTER (WHERE used > 0),
    jsonb_agg(card || jsonb_build_object('quantity', total - used)) FILTER (WHERE total > used),
    coalesce(sum(used), 0)
  INTO main, side, available
  FROM entries;

  IF available <> cardinality(p_item_ids) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'card unavailable'));
  END IF;

  RETURN app.submit_native_ai_limited_deck(p_event_id, seat, coalesce(main, '[]'), coalesce(side, '[]'), p_basics);
END $function$;

-- 4. Patch app.read_event_participant_handles(uuid) so `phantom` seat view is
--    also returned for player-hosted Limited events during drafting/deckbuilding.
DO $handles$
DECLARE
  src text;
  patched text;
BEGIN
  src := replace(pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure), chr(13), '');
  IF strpos(src, $p$ev.card_source IN ('booster_draft','sealed_deck','cube_draft')$p$) = 0 THEN
    IF strpos(src, $p$'phantom', CASE WHEN ev.state IN ('drafting','deckbuilding') AND ev.origin='system_scheduled'$p$) = 0 THEN
      RAISE EXCEPTION 'expected phantom seat view branch in app.read_event_participant_handles';
    END IF;
    patched := replace(
      src,
      $p$'phantom', CASE WHEN ev.state IN ('drafting','deckbuilding') AND ev.origin='system_scheduled'$p$,
      $p$'phantom', CASE WHEN ev.state IN ('drafting','deckbuilding') AND (ev.origin='system_scheduled' OR (ev.origin='player' AND ev.card_source IN ('booster_draft','sealed_deck','cube_draft')))$p$
    );
    EXECUTE patched;
  END IF;
END $handles$;

-- 5. Patch app.submit_native_ai_draft_pick and app.submit_native_ai_limited_deck
--    so human seats in player-hosted Limited events can submit picks and decks.
DO $submit$
DECLARE
  fn text;
  src text;
  patched text;
BEGIN
  FOREACH fn IN ARRAY ARRAY[
    'app.submit_native_ai_draft_pick(uuid,uuid,uuid[],uuid)',
    'app.submit_native_ai_limited_deck(uuid,uuid,jsonb,jsonb,jsonb)'
  ] LOOP
    src := replace(pg_get_functiondef(fn::regprocedure), chr(13), '');
    IF strpos(src, $s$v_event.origin = 'player' AND v_event.card_source IN ('booster_draft','sealed_deck','cube_draft')$s$) = 0 THEN
      IF strpos(src, $s$AND v_event.origin = 'system_scheduled' AND v_event.limited_ownership IN ('open_free','system_phantom')))$s$) = 0 THEN
        RAISE EXCEPTION 'expected human seat guard in %', fn;
      END IF;
      patched := replace(
        src,
        $s$AND v_event.origin = 'system_scheduled' AND v_event.limited_ownership IN ('open_free','system_phantom')))$s$,
        $s$AND ((v_event.origin = 'system_scheduled' AND v_event.limited_ownership IN ('open_free','system_phantom')) OR (v_event.origin = 'player' AND v_event.card_source IN ('booster_draft','sealed_deck','cube_draft')))))$s$
      );
      EXECUTE patched;
    END IF;
  END LOOP;
END $submit$;

COMMIT;
