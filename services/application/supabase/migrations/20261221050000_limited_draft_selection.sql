-- Expose the current holder's effective requirements, including short packs.
-- The native pick function rechecks count, membership and distinctness under lock.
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
  pick_mode text;
  pick_limit integer;
  available integer;
BEGIN
  SELECT
    ep.id,
    coalesce(NULLIF(btrim(e.pack_mix_label), ''), e.title),
    e.draft_pick_mode,
    CASE WHEN e.draft_pick_mode = 'two_pick' THEN 2 ELSE e.draft_picks_per_pack END
  INTO seat, label, pick_mode, pick_limit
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

  available := coalesce(jsonb_array_length(cards), 0);
  RETURN jsonb_build_object(
    'picksRequired', least(pick_limit, available),
    'burnRequired', pick_mode = 'pick_and_burn' AND available > pick_limit,
    'packCount', (
      SELECT max(dp.pack_number) FROM app.event_draft_pack dp
      WHERE dp.event_id = p_event_id AND dp.pod_index = active_pack.pod_index
    ),
    'packId', active_pack.id,
    'packNumber', active_pack.pack_number,
    'pickNumber', active_pack.pick_step,
    'pack', coalesce(cards, '[]'),
    'pool', coalesce(pool, '[]'),
    'label', label
  );
END $function$;

-- Replace the old RPC instead of leaving ambiguous overloads in PostgREST.
-- Existing callers can omit the new trailing argument.
DROP FUNCTION IF EXISTS app.submit_phantom_action(uuid, uuid[], jsonb);
CREATE OR REPLACE FUNCTION app.submit_phantom_action(
  p_event_id uuid,
  p_item_ids uuid[],
  p_basics jsonb DEFAULT NULL::jsonb,
  p_burn_item_id uuid DEFAULT NULL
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

  IF phase = 'drafting' AND p_basics IS NULL AND cardinality(p_item_ids) BETWEEN 1 AND 2 AND array_ndims(p_item_ids) = 1 THEN
    RETURN app.submit_native_ai_draft_pick(p_event_id, seat, p_item_ids, p_burn_item_id);
  END IF;

  IF phase <> 'deckbuilding' OR p_burn_item_id IS NOT NULL
     OR jsonb_typeof(p_basics) IS DISTINCT FROM 'object'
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

REVOKE ALL ON FUNCTION app.submit_phantom_action(uuid, uuid[], jsonb, uuid) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION app.submit_phantom_action(uuid, uuid[], jsonb, uuid) TO authenticated;
NOTIFY pgrst, 'reload schema';
