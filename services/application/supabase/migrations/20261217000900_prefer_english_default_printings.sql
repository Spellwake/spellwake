-- Prefer English default printings (and canonical unlimited basic land printings)
-- across card metadata, rich search dedup, cube draft dealing, limited deckbuilding,
-- between-game sideboarding, and set basic land packs.

CREATE OR REPLACE FUNCTION app.read_card_metadata(p_printing_ids uuid[], p_definition_ids uuid[])
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  p_ids uuid[] := COALESCE(p_printing_ids, ARRAY[]::uuid[]);
  d_ids uuid[] := COALESCE(p_definition_ids, ARRAY[]::uuid[]);
  printings_out jsonb;
  definitions_out jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF cardinality(p_ids) > 100 OR cardinality(d_ids) > 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  SELECT COALESCE(jsonb_agg(entry ORDER BY p.id) FILTER (WHERE entry IS NOT NULL), '[]'::jsonb)
  INTO printings_out
  FROM app.printing p
  CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
  WHERE p.id = ANY(p_ids);

  SELECT COALESCE(jsonb_agg(
    first_printing.entry ORDER BY first_printing.definition_id
  ), '[]'::jsonb)
  INTO definitions_out
  FROM (
    SELECT DISTINCT ON (p.definition_id) p.definition_id, entry
    FROM app.printing p
    JOIN app.card_set s ON s.id = p.set_id
    CROSS JOIN LATERAL app.card_printing_rich_json(p.id) AS card(entry)
    WHERE p.definition_id = ANY(d_ids) AND entry IS NOT NULL
    ORDER BY
      p.definition_id,
      CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
      CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
      CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END,
      CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
      CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
      CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
      s.released_at DESC NULLS LAST,
      p.id ASC
  ) first_printing;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'printings', printings_out,
      'definitions', definitions_out
    )
  );
END $function$
;

CREATE OR REPLACE FUNCTION app.search_cards_rich(p_query text, p_format uuid, p_rarity text, p_set_id uuid, p_after uuid, p_limit integer, p_unique_cards boolean DEFAULT false)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  q_lower text := lower(NULLIF(btrim(COALESCE(p_query, '')), ''));
  unique_cards boolean := COALESCE(p_unique_cards, false);
  after_tier integer;
  after_released date;
  after_set_code text;
  after_price numeric(12,2);
  after_edhrec integer;
  after_name text;
  after_match_rank integer;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  IF p_after IS NOT NULL THEN
    SELECT
      CASE
        WHEN s.released_at IS NOT NULL
          AND s.released_at <= CURRENT_DATE
          AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
          AND COALESCE(s.card_count, 0) >= 80
          AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
        THEN 0
        ELSE 1
      END,
      COALESCE(s.released_at, '1900-01-01'::date),
      lower(COALESCE(s.code, '')),
      COALESCE(p.reference_price_usd, -1::numeric(12,2)),
      COALESCE(d.edhrec_rank, 2147483647),
      lower(d.name),
      CASE
        WHEN q_lower IS NULL THEN 0
        ELSE LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        )
      END
    INTO after_tier, after_released, after_set_code, after_price, after_edhrec, after_name, after_match_rank
    FROM app.printing p
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE p.id = p_after;
  END IF;

  IF q_lower IS NULL THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        CASE
          WHEN s.released_at IS NOT NULL
            AND s.released_at <= CURRENT_DATE
            AND s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')
            AND COALESCE(s.card_count, 0) >= 80
            AND COALESCE(d.type_line, '') NOT ILIKE '%Basic%Land%'
          THEN 0
          ELSE 1
        END AS sort_tier,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(COALESCE(s.code, '')) AS sort_set_code,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_tier IS NULL
        OR sort_tier > after_tier
        OR (sort_tier = after_tier AND (
          sort_released < after_released
          OR (sort_released = after_released AND (
            sort_set_code > after_set_code
            OR (sort_set_code = after_set_code AND (
              sort_price < after_price
              OR (sort_price = after_price AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ))
        ))
      ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_tier,
        c.sort_released,
        c.sort_set_code,
        c.sort_price,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_tier ASC, sort_released DESC, sort_set_code ASC, sort_price DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  ELSIF unique_cards THEN
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    deduped AS (
      SELECT DISTINCT ON (p.definition_id)
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
      ORDER BY
        p.definition_id,
        CASE
          WHEN strpos(lower(d.name), q_lower) = 0
            AND p.flavor_name IS NOT NULL
            AND strpos(lower(p.flavor_name), q_lower) > 0
          THEN 0
          WHEN p.flavor_name IS NULL THEN 0
          ELSE 1
        END,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN lower(d.name) LIKE q_lower || '%' THEN 1
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 2
            ELSE 3
          END,
          CASE
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) = q_lower THEN 0
            WHEN p.flavor_name IS NOT NULL AND lower(p.flavor_name) LIKE q_lower || '%' THEN 1
            WHEN p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0 THEN 2
            ELSE 3
          END
        ) ASC,
        CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
        CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
        CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
        CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
        s.released_at DESC NULLS LAST,
        p.id ASC
    ),
    candidates AS (
      SELECT *
      FROM deduped
      WHERE p_after IS NULL
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
          OR (sort_edhrec = after_edhrec AND (
            sort_name > after_name
            OR (sort_name = after_name AND id > p_after)
          ))
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  ELSE
    WITH latest_legality AS (
      SELECT id FROM app.legality_revision ORDER BY effective_at DESC, imported_at DESC LIMIT 1
    ),
    scored AS (
      SELECT
        p.id,
        LEAST(
          CASE
            WHEN lower(d.name) = q_lower THEN 0
            WHEN starts_with(lower(d.name), q_lower) THEN 1
            WHEN strpos(lower(d.name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(d.name), q_lower) > 0 THEN 3
            ELSE 4
          END,
          CASE
            WHEN p.flavor_name IS NULL THEN 4
            WHEN lower(p.flavor_name) = q_lower THEN 0
            WHEN starts_with(lower(p.flavor_name), q_lower) THEN 1
            WHEN strpos(lower(p.flavor_name), ' ' || q_lower) > 0 THEN 2
            WHEN strpos(lower(p.flavor_name), q_lower) > 0 THEN 3
            ELSE 4
          END
        ) AS sort_match_rank,
        COALESCE(d.edhrec_rank, 2147483647) AS sort_edhrec,
        COALESCE(p.reference_price_usd, -1::numeric(12,2)) AS sort_price,
        COALESCE(s.released_at, '1900-01-01'::date) AS sort_released,
        lower(d.name) AS sort_name
      FROM app.printing p
      JOIN app.card_definition d ON d.id = p.definition_id
      JOIN app.card_set s ON s.id = p.set_id
      WHERE d.stage2_playable IS DISTINCT FROM false
        AND NOT app.is_excluded_non_product_set(s.code, s.name)
        AND lower(COALESCE(p.layout, '')) NOT IN (
          'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
        )
        AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
        AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
        AND lower(COALESCE(d.type_line, '')) NOT IN ('plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem')
        AND (
          strpos(lower(d.name), q_lower) > 0
          OR (p.flavor_name IS NOT NULL AND strpos(lower(p.flavor_name), q_lower) > 0)
        )
        AND (p_rarity IS NULL OR p.rarity = p_rarity)
        AND (p_set_id IS NULL OR p.set_id = p_set_id)
        AND (p_format IS NULL OR EXISTS (
          SELECT 1 FROM app.card_legality cl
          JOIN latest_legality ll ON ll.id = cl.legality_revision_id
          WHERE cl.definition_id = d.id AND cl.format_id = p_format AND cl.status = 'legal'
        ))
    ),
    candidates AS (
      SELECT *
      FROM scored
      WHERE p_after IS NULL
        OR after_match_rank IS NULL
        OR sort_match_rank > after_match_rank
        OR (sort_match_rank = after_match_rank AND (
          sort_edhrec > after_edhrec
          OR (sort_edhrec = after_edhrec AND (
            sort_price < after_price
            OR (sort_price = after_price AND (
              sort_released < after_released
              OR (sort_released = after_released AND (
                sort_name > after_name
                OR (sort_name = after_name AND id > p_after)
              ))
            ))
          ))
        ))
      ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      LIMIT p_limit
    ),
    enriched AS (
      SELECT
        c.id,
        c.sort_match_rank,
        c.sort_edhrec,
        c.sort_price,
        c.sort_released,
        c.sort_name,
        app.card_printing_rich_json(c.id) AS entry
      FROM candidates c
    )
    SELECT COALESCE(
      jsonb_agg(
        entry ORDER BY sort_match_rank ASC, sort_edhrec ASC, sort_price DESC, sort_released DESC, sort_name ASC, id ASC
      ),
      '[]'::jsonb
    )
    INTO items
    FROM enriched
    WHERE entry IS NOT NULL;
  END IF;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'printingId')::uuid;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', items, 'nextCursor', cursor_id)
  );
END $function$
;

CREATE OR REPLACE FUNCTION app.submit_native_ai_limited_deck(p_event_id uuid, p_participant_id uuid, p_mainboard jsonb, p_sideboard jsonb DEFAULT '[]'::jsonb, p_basics jsonb DEFAULT '{}'::jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
  WHERE id = p_participant_id AND event_id = p_event_id AND (controller_kind = 'ai' OR (controller_kind = 'human' AND account_id = app.current_account_id()
        AND ((v_event.origin = 'system_scheduled' AND v_event.limited_ownership IN ('open_free','system_phantom')) OR (v_event.origin = 'player' AND v_event.card_source IN ('booster_draft','sealed_deck','cube_draft')))))
        AND NOT dropped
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
    v_deck_mode, v_format_id, CASE WHEN v_part.controller_kind='ai' THEN 'AI Limited Deck' ELSE 'Phantom Limited Deck' END,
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
        (SELECT p.id FROM app.printing p JOIN app.card_set s ON s.id = p.set_id WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid ORDER BY CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END, CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END, CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END, CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END, s.released_at DESC NULLS LAST, p.id ASC LIMIT 1)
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
      JOIN app.card_set s ON s.id = p.set_id
      WHERE cd.name = kv.key
      ORDER BY
        CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
        CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
        CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
        s.released_at DESC NULLS LAST,
        p.id ASC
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
        (SELECT p.id FROM app.printing p JOIN app.card_set s ON s.id = p.set_id WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid ORDER BY CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END, CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END, CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END, CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END, s.released_at DESC NULLS LAST, p.id ASC LIMIT 1)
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
END $function$
;

CREATE OR REPLACE FUNCTION app.deal_player_limited()
 RETURNS trigger
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
            JOIN app.card_set s ON s.id = p.set_id
            WHERE p.definition_id = ce.definition_id
            ORDER BY
              CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
              CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
              CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END,
              CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
              CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
              CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END,
              CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END,
              s.released_at DESC NULLS LAST,
              p.id ASC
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
END $function$
;

CREATE OR REPLACE FUNCTION app.submit_native_ai_between_game_reply(p_decision_id uuid, p_expected numeric, p_keep_deck boolean DEFAULT true, p_mainboard jsonb DEFAULT '[]'::jsonb, p_sideboard jsonb DEFAULT '[]'::jsonb, p_basics jsonb DEFAULT '{}'::jsonb, p_request uuid DEFAULT NULL::uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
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
                (SELECT p.id FROM app.printing p JOIN app.card_set s ON s.id = p.set_id WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid ORDER BY CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END, CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END, CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END, CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END, s.released_at DESC NULLS LAST, p.id ASC LIMIT 1)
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
            (SELECT p.id FROM app.printing p JOIN app.card_set s ON s.id = p.set_id WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid ORDER BY CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END, CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END, CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END, CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END, s.released_at DESC NULLS LAST, p.id ASC LIMIT 1)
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
        JOIN app.card_set s ON s.id = p.set_id
        WHERE cd.name = kv.key
        ORDER BY
          CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
          CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END,
          CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END,
          CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END,
          s.released_at DESC NULLS LAST,
          p.id ASC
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
            (SELECT p.id FROM app.printing p JOIN app.card_set s ON s.id = p.set_id WHERE p.definition_id = NULLIF(e->>'cardDefinitionId', '')::uuid ORDER BY CASE WHEN NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, CASE WHEN p.flavor_name IS NULL THEN 0 ELSE 1 END, CASE WHEN app.is_unlimited_basic_land_printing(p.id) THEN 0 ELSE 1 END, CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END, CASE WHEN COALESCE(cardinality(p.promo_types), 0) = 0 THEN 0 ELSE 1 END, CASE WHEN s.set_type IN ('expansion', 'core', 'masters', 'draft_innovation', 'commander') THEN 0 ELSE 1 END, s.released_at DESC NULLS LAST, p.id ASC LIMIT 1)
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
END $function$
;

CREATE OR REPLACE FUNCTION app.resolve_set_basic_land_pack(p_set_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  land_name text;
  nonfoil_id uuid;
  foil_id uuid;
  out_lines jsonb := '[]'::jsonb;
BEGIN
  IF p_set_id IS NULL THEN
    RETURN out_lines;
  END IF;

  FOREACH land_name IN ARRAY ARRAY['Plains', 'Island', 'Swamp', 'Mountain', 'Forest'] LOOP
    nonfoil_id := NULL;
    foil_id := NULL;

    SELECT p.id INTO nonfoil_id
    FROM app.printing p
    JOIN app.card_definition cd ON cd.id = p.definition_id
    WHERE p.set_id = p_set_id
      AND lower(cd.name) = lower(land_name)
      AND p.finish = 'nonfoil'
    ORDER BY CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, p.collector_number NULLS LAST, p.id
    LIMIT 1;

    SELECT p.id INTO foil_id
    FROM app.printing p
    JOIN app.card_definition cd ON cd.id = p.definition_id
    WHERE p.set_id = p_set_id
      AND lower(cd.name) = lower(land_name)
      AND p.finish = 'foil'
    ORDER BY CASE WHEN lower(COALESCE(p.language, 'en')) = 'en' THEN 0 ELSE 1 END, p.collector_number NULLS LAST, p.id
    LIMIT 1;

    IF nonfoil_id IS NOT NULL THEN
      out_lines := out_lines || jsonb_build_array(
        jsonb_build_object(
          'kind', 'card',
          'printingId', nonfoil_id,
          'name', land_name,
          'finish', 'nonfoil',
          'quantity', CASE WHEN foil_id IS NOT NULL THEN 4 ELSE 8 END
        )
      );
    END IF;

    IF foil_id IS NOT NULL THEN
      out_lines := out_lines || jsonb_build_array(
        jsonb_build_object(
          'kind', 'card',
          'printingId', foil_id,
          'name', land_name,
          'finish', 'foil',
          'quantity', 4
        )
      );
    END IF;
  END LOOP;

  RETURN out_lines;
END $function$
;
