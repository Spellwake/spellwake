BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE FUNCTION app.read_my_account()
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  result jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT jsonb_build_object(
    'accountId', a.id,
    'username', a.username,
    'state', a.state,
    'appearanceRevision', a.appearance_revision::text,
    'defaults', jsonb_build_object(
      'backId', p.default_back_id,
      'sleeveId', p.default_sleeve_id,
      'diceId', p.default_dice_id,
      'playmatId', p.default_playmat_id,
      'petId', p.default_pet_id
    ),
    'wallet', (
      SELECT jsonb_build_object(
        'owned', coalesce(sum(w.owned), 0)::text,
        'held', coalesce(sum(w.held), 0)::text,
        'available', coalesce(sum(w.owned - w.held), 0)::text
      )
      FROM (
        SELECT
          i.owned_quantity AS owned,
          coalesce((
            SELECT sum(l.quantity)
            FROM app.hold_line l
            JOIN app.asset_hold h ON h.id = l.hold_id
            WHERE l.inventory_asset_id = i.id
              AND h.owner_id = o.id AND h.state = 'held'
          ), 0) AS held
        FROM app.asset_owner o
        JOIN app.inventory_asset i ON i.owner_id = o.id
        JOIN app.asset_definition d ON d.id = i.asset_definition_id
        WHERE o.account_id = actor
          AND d.kind = 'coin'
          AND d.currency_key = 'coin'
        OFFSET 0
      ) w
    ),
    'tradeRestricted', app.account_trade_restricted(actor)
  )
  INTO result
  FROM app.account a
  JOIN app.profile p ON p.account_id = a.id
  WHERE a.id = actor;

  IF result IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'account profile is unavailable';
  END IF;
  RETURN jsonb_build_object('status', 'success', 'data', result);
END;
$$;

CREATE OR REPLACE FUNCTION app.read_my_deck_library(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  -- Match the owner, private format and sideboard policies before paging.
  -- Both entry sets are reachable only through that sealed, owned revision.
  -- Resolve catalogue visibility once per distinct source on this page.
  WITH page AS MATERIALIZED (
    SELECT d.id, d.name, d.mode, d.current_revision_id, d.card_pool_revision_id,
           d.back_id, d.sleeve_id, d.dice_id, d.playmat_id, d.pet_id, d.pet_disabled,
           d.face_definition_id, d.face_custom_card_revision_id, d.face_printing_id,
           f.id AS format_id, f.key AS format_key, f.name AS format_name, r.id AS revision_id
    FROM app.deck d
    JOIN app.format f ON f.id = d.format_id
      AND (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
      AND app.private_pilot_format_visible(f.id)
    LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id AND r.sealed_at IS NOT NULL
      AND r.sideboard_decision_id IS NULL
    WHERE d.account_id = actor AND d.source_kind = 'account' AND (p_after IS NULL OR d.id > p_after)
    ORDER BY d.id LIMIT p_limit
  ), cards AS MATERIALIZED (
    SELECT p.id, e.definition_id, e.printing_id, e.section, c.name, c.catalogue_receipt_id,
           CASE WHEN array_length(c.color_identity, 1) > 0 THEN c.color_identity ELSE c.colors END AS colors
    FROM page p
    JOIN app.deck_entry e ON e.revision_id = p.revision_id
    JOIN app.card_definition c ON c.id = e.definition_id
  ), sources AS MATERIALIZED (
    SELECT id FROM (SELECT DISTINCT catalogue_receipt_id AS id FROM cards OFFSET 0) receipts
    WHERE id IS NOT NULL AND app.catalogue_source_visible(id)
  ), official AS MATERIALIZED (
    SELECT * FROM cards WHERE catalogue_receipt_id IS NULL OR catalogue_receipt_id IN (SELECT id FROM sources)
  ), custom AS MATERIALIZED (
    SELECT p.id, e.custom_card_revision_id, e.section, e.quantity
    FROM page p JOIN app.deck_custom_entry e ON e.revision_id = p.revision_id
  ), candidates AS (
    -- deck_entry enforces positive quantities. A visible custom entry counts
    -- for hasCustomCards even when the referenced revision is not readable.
    SELECT id, definition_id, printing_id, NULL::uuid AS custom_id, section, name FROM official
    UNION ALL
    SELECT e.id, NULL, NULL, e.custom_card_revision_id, e.section, c.name
    FROM custom e JOIN app.custom_card_revision c ON c.id = e.custom_card_revision_id
    WHERE e.quantity > 0 AND app.can_read_custom_card(c.custom_card_id)
  ), faces AS (
    SELECT DISTINCT ON (p.id) p.id, c.definition_id, c.printing_id, c.custom_id
    FROM page p JOIN candidates c ON c.id = p.id
    ORDER BY p.id,
      (p.face_definition_id IS NOT NULL AND p.face_printing_id IS NOT NULL
       AND c.definition_id IS NOT NULL AND c.definition_id = p.face_definition_id AND c.printing_id = p.face_printing_id) DESC,
      (CASE WHEN c.definition_id IS NOT NULL THEN p.face_definition_id IS NOT NULL AND c.definition_id = p.face_definition_id
            ELSE p.face_custom_card_revision_id IS NOT NULL AND c.custom_id = p.face_custom_card_revision_id END) DESC,
      CASE c.section WHEN 'commander' THEN 0 WHEN 'companion' THEN 1 WHEN 'main' THEN 2 ELSE 3 END,
      c.name, coalesce(c.definition_id, c.custom_id), c.printing_id NULLS LAST
  ), identities AS (
    SELECT id, jsonb_agg(color ORDER BY array_position(ARRAY['W','U','B','R','G'], color)) AS colors
    FROM (
      SELECT DISTINCT o.id, upper(col) AS color
      FROM (SELECT DISTINCT id,colors FROM official WHERE section <> 'considering') o
      CROSS JOIN LATERAL unnest(o.colors) col
      WHERE upper(col) IN ('W','U','B','R','G')
    ) distinct_colors GROUP BY id
  )
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'id', p.id, 'name', p.name, 'mode', p.mode, 'currentRevisionId', p.current_revision_id,
      'format', jsonb_build_object('id', p.format_id, 'key', p.format_key, 'name', p.format_name),
      'appearance', jsonb_build_object('backId', p.back_id, 'sleeveId', p.sleeve_id, 'diceId', p.dice_id,
        'playmatId', p.playmat_id, 'petId', CASE WHEN NOT p.pet_disabled THEN coalesce(p.pet_id,
          (SELECT default_pet_id FROM app.profile WHERE account_id = actor)) END),
      'faceCard', CASE
        WHEN f.definition_id IS NOT NULL THEN jsonb_build_object('kind', 'official',
          'definitionId', f.definition_id, 'artUrl', app.card_art_url(f.definition_id, f.printing_id))
        WHEN f.custom_id IS NOT NULL THEN jsonb_build_object('kind', 'custom',
          'customCardRevisionId', f.custom_id, 'artPath', '/v1/custom-cards/revisions/' || f.custom_id::text || '/art/0')
      END,
      'hasCustomCards', p.id IN (SELECT id FROM custom),
      'colorIdentity', coalesce(i.colors, '[]'::jsonb)
    ) || CASE WHEN p.card_pool_revision_id IS NOT NULL THEN
      jsonb_build_object('cardPool', app.deck_pool_info(p.card_pool_revision_id, p.id)) ELSE '{}'::jsonb END
    ORDER BY p.id), '[]'::jsonb)
  INTO result
  FROM page p LEFT JOIN faces f ON f.id = p.id LEFT JOIN identities i ON i.id = p.id;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
  ));
END $$;

CREATE OR REPLACE FUNCTION app.read_my_deck(p_deck uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  -- Scope the revision before reading entries. Keep hidden catalogue names
  -- and custom artwork out of face selection without dropping entry IDs.
  WITH selected AS MATERIALIZED (
    SELECT d.*, f.key AS format_key, f.name AS format_name, r.id AS revision_id, r.revision_number
    FROM app.deck d
    JOIN app.format f ON f.id = d.format_id
      AND (f.key <> 'cube' OR app.private_limited_format_visible(f.id))
      AND app.private_pilot_format_visible(f.id)
    LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id
      AND r.sealed_at IS NOT NULL AND r.sideboard_decision_id IS NULL
    WHERE d.id = p_deck AND d.account_id = actor AND d.source_kind = 'account'
  ), entries AS MATERIALIZED (
    SELECT e.definition_id, e.printing_id, e.section, e.quantity
    FROM selected d JOIN app.deck_entry e ON e.revision_id = d.revision_id
  ), custom AS MATERIALIZED (
    SELECT e.custom_card_revision_id, e.section, e.quantity
    FROM selected d JOIN app.deck_custom_entry e ON e.revision_id = d.revision_id
  ), cards AS MATERIALIZED (
    SELECT e.definition_id, e.printing_id, e.section, c.name, c.catalogue_receipt_id
    FROM entries e JOIN app.card_definition c ON c.id = e.definition_id WHERE e.quantity > 0
  ), sources AS MATERIALIZED (
    SELECT id FROM (SELECT DISTINCT catalogue_receipt_id AS id FROM cards OFFSET 0) receipts
    WHERE id IS NOT NULL AND app.catalogue_source_visible(id)
  ), candidates AS (
    SELECT definition_id, printing_id, NULL::uuid AS custom_id, section, name
    FROM cards WHERE catalogue_receipt_id IS NULL OR catalogue_receipt_id IN (SELECT id FROM sources)
    UNION ALL
    SELECT NULL, NULL, e.custom_card_revision_id, e.section, c.name
    FROM custom e JOIN app.custom_card_revision c ON c.id = e.custom_card_revision_id
    WHERE e.quantity > 0 AND app.can_read_custom_card(c.custom_card_id)
  ), face AS (
    SELECT c.* FROM selected d CROSS JOIN candidates c
    ORDER BY
      (d.face_definition_id IS NOT NULL AND d.face_printing_id IS NOT NULL
       AND c.definition_id IS NOT NULL AND c.definition_id = d.face_definition_id AND c.printing_id = d.face_printing_id) DESC,
      (CASE WHEN c.definition_id IS NOT NULL THEN d.face_definition_id IS NOT NULL AND c.definition_id = d.face_definition_id
            ELSE d.face_custom_card_revision_id IS NOT NULL AND c.custom_id = d.face_custom_card_revision_id END) DESC,
      CASE c.section WHEN 'commander' THEN 0 WHEN 'companion' THEN 1 WHEN 'main' THEN 2 ELSE 3 END,
      c.name, coalesce(c.definition_id,c.custom_id), c.printing_id NULLS LAST
    LIMIT 1
  )
  SELECT jsonb_build_object(
    'deck', jsonb_build_object(
      'id', d.id,
      'name', d.name,
      'mode', d.mode,
      'currentRevisionId', d.current_revision_id) ||
      CASE WHEN d.card_pool_revision_id IS NOT NULL THEN jsonb_build_object('cardPool',app.deck_pool_info(d.card_pool_revision_id,d.id)) ELSE '{}'::jsonb END ||
      jsonb_build_object(
      'format', jsonb_build_object('id', d.format_id, 'key', d.format_key, 'name', d.format_name),
      'appearance', jsonb_build_object('backId', d.back_id, 'sleeveId', d.sleeve_id, 'diceId', d.dice_id, 'playmatId', d.playmat_id, 'petId', CASE WHEN NOT d.pet_disabled THEN
        coalesce(d.pet_id,(SELECT default_pet_id FROM app.profile WHERE account_id = actor)) END),
      'faceCard', CASE
        WHEN f.definition_id IS NOT NULL THEN jsonb_build_object('kind', 'official',
          'definitionId', f.definition_id, 'artUrl', app.card_art_url(f.definition_id, f.printing_id))
        WHEN f.custom_id IS NOT NULL THEN jsonb_build_object('kind', 'custom',
          'customCardRevisionId', f.custom_id, 'artPath', '/v1/custom-cards/revisions/' || f.custom_id::text || '/art/0')
      END,
      'hasCustomCards', EXISTS (SELECT FROM custom)
    ),
    'revision', CASE WHEN d.revision_id IS NULL THEN NULL ELSE jsonb_build_object(
      'id', d.revision_id,
      'number', d.revision_number::text,
      'entries', (
        SELECT COALESCE(jsonb_agg(jsonb_build_object(
          'definitionId', e.definition_id,
          'printingId', e.printing_id,
          'section', e.section,
          'quantity', e.quantity::text
        ) ORDER BY e.section, e.definition_id, e.printing_id NULLS FIRST), '[]'::jsonb)
        FROM entries e
      ),
      'customEntries', (
        SELECT COALESCE(jsonb_agg(jsonb_build_object(
          'customCardRevisionId', ce.custom_card_revision_id,
          'section', ce.section,
          'quantity', ce.quantity::text
        ) ORDER BY ce.section, ce.custom_card_revision_id), '[]'::jsonb)
        FROM custom ce
      )
    ) END
  )
  INTO result
  FROM selected d LEFT JOIN face f ON true;
  IF result IS NULL THEN RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('deck', 'unavailable')); END IF;
  RETURN jsonb_build_object('status', 'success', 'data', result);
END $$;

CREATE OR REPLACE FUNCTION app.read_my_page_projection(p_page text, p_after uuid, p_limit integer, p_format uuid, p_season uuid, p_fill boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path = ''
AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid;
  today text;
  dependencies jsonb;
  context jsonb;
  result jsonb;
  items jsonb;
BEGIN
  IF authority->>'status' IS DISTINCT FROM 'success' THEN RETURN authority; END IF;
  actor := (authority->'data'->>'accountId')::uuid;
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_page IS NULL
     OR p_page NOT IN ('inventory','cosmetics','quests','ranks') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));
  END IF;
  CASE p_page
  WHEN 'inventory' THEN
    -- Posting, hold-line and hold-state fences already advance the asset
    -- revision. Include definition and visible sealed-product edits as well.
    WITH page AS MATERIALIZED (
      SELECT i.id,i.xmin::text AS stamp,i.revision,i.asset_definition_id,i.owned_quantity
      FROM app.inventory_asset i
      WHERE i.owner_id=(SELECT app.current_asset_owner_id()) AND i.owned_quantity>0
        AND i.id >= coalesce(p_after,'00000000-0000-0000-0000-000000000000'::uuid)
        AND i.id IS DISTINCT FROM p_after
      ORDER BY i.id LIMIT p_limit
    )
    SELECT jsonb_agg(jsonb_build_array(i.id,i.stamp,i.revision,d.xmin::text,
      sp.title,sp.set_code,sp.product_line,sp.physical_model_kind) ORDER BY i.id),
      jsonb_agg(
        jsonb_build_object(
          'id', i.id,
          'assetId', d.id,
          'revision', i.revision::text,
          'owned', i.owned_quantity::text,
          'held', coalesce(h.held_qty, 0)::text,
          'available', (i.owned_quantity - coalesce(h.held_qty, 0))::text,
          'asset', CASE d.kind
            WHEN 'coin' THEN jsonb_build_object('kind', 'coin', 'currencyKey', d.currency_key)
            WHEN 'card' THEN jsonb_build_object('kind', 'card', 'printingId', d.printing_id)
            WHEN 'pack' THEN jsonb_build_object('kind', 'pack', 'recipeId', d.recipe_id)
            WHEN 'sealed_product' THEN jsonb_build_object(
              'kind', 'sealed_product',
              'sealedProductId', d.sealed_product_id,
              'title', sp.title,
              'setCode', sp.set_code,
              'productLine', sp.product_line,
              'physicalModelKind', sp.physical_model_kind
            )
          END
        ) ORDER BY i.id
      ) FILTER (WHERE p_fill)
    INTO dependencies,items FROM page i
    JOIN LATERAL (SELECT ad.id,ad.xmin,ad.kind,ad.currency_key,ad.printing_id,ad.recipe_id,ad.sealed_product_id FROM app.asset_definition ad
                  WHERE ad.id=i.asset_definition_id LIMIT 1) d ON true
    LEFT JOIN app.sealed_product sp ON sp.id=d.sealed_product_id
    LEFT JOIN LATERAL (
      SELECT sum(hl.quantity) AS held_qty
      FROM app.hold_line hl JOIN app.asset_hold ah ON ah.id=hl.hold_id AND ah.state='held'
      WHERE p_fill AND hl.inventory_asset_id=i.id
    ) h ON true;
  WHEN 'cosmetics' THEN
    WITH catalogue AS MATERIALIZED (
      SELECT id,xmin::text AS stamp,display_name,kind,is_free FROM app.cosmetic
      WHERE state='active' AND display_name IS NOT NULL AND (p_after IS NULL OR id>p_after)
      ORDER BY id LIMIT p_limit
    ), flags AS MATERIALIZED (
      SELECT c.*,
        c.id IN (SELECT g.cosmetic_id FROM app.cosmetic_grant g WHERE g.account_id=actor AND g.state='active') AS owned,
        c.id IN (SELECT t.cosmetic_id FROM app.tier_cosmetic t) AS included
      FROM catalogue c
    )
    SELECT jsonb_agg(jsonb_build_array(id,stamp,owned,included) ORDER BY id),
      jsonb_agg(jsonb_build_object('id',id,'name',display_name,'kind',kind,'isFree',is_free,
        'isOwned',is_free OR owned,'includedWithPatreon',included) ORDER BY id) FILTER (WHERE p_fill)
    INTO dependencies,items FROM flags;
  WHEN 'quests' THEN
    today := to_char(statement_timestamp() AT TIME ZONE 'UTC','YYYY-MM-DD');
    SELECT jsonb_build_array(today,
      (SELECT s.xmin::text FROM app.daily_quest_state s WHERE s.account_id=actor AND s.utc_day=today),
      jsonb_agg(jsonb_build_array(q.id,q.definition_id,q.source_day,q.assigned_at,q.progress,
        q.completed_at,q.replaced_by_id,d.id,d.definition_key,d.revision,d.objective_ref,d.target,d.reward_coins) ORDER BY q.id))
    INTO dependencies FROM (
      SELECT id,definition_id,source_day,assigned_at,progress,completed_at,replaced_by_id
      FROM app.quest_assignment
      WHERE account_id=actor AND (p_after IS NULL OR id>p_after) ORDER BY id LIMIT p_limit
    ) q LEFT JOIN app.quest_definition_revision d ON d.id=q.definition_id;
  WHEN 'ranks' THEN
    SELECT jsonb_agg(jsonb_build_array(r.id,r.format_id,r.season_id,r.tier,r.rating,r.revision,r.finalized) ORDER BY r.id) INTO dependencies
    FROM (
      SELECT id,format_id,season_id,tier,rating,revision,finalized FROM app.rank
      WHERE account_id=actor AND (p_after IS NULL OR id>p_after)
        AND (p_format IS NULL OR format_id=p_format) AND (p_season IS NULL OR season_id=p_season)
      ORDER BY id LIMIT p_limit
    ) r;
  END CASE;
  context := jsonb_build_object('session',authority->'data','version',
    encode(sha256(convert_to(coalesce(dependencies,'[]'::jsonb)::text,'UTF8')),'hex'));
  IF p_fill THEN
    IF p_page='cosmetics' AND p_after='00000000-0000-0000-0000-000000000000'::uuid THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));
    END IF;
    result := CASE
      WHEN p_page IN ('inventory','cosmetics') THEN jsonb_build_object('status','success','data',jsonb_build_object(
        'items',coalesce(items,'[]'),'nextCursor',CASE WHEN jsonb_array_length(items)=p_limit THEN items->-1->>'id' END))
      WHEN p_page='quests' THEN app.read_my_quests(p_after,p_limit)
      WHEN p_page='ranks' THEN app.read_my_ranks(p_after,p_limit,p_format,p_season)
    END;
    IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
    context := context || jsonb_build_object('projection',result->'data');
  END IF;
  RETURN jsonb_build_object('status','success','data',context);
END $$;

COMMIT;
