-- Optimize remaining high-frequency user RPCs exposed under live concurrent load:
-- 1. app.resolve_my_card_names(text[]): use SECURITY DEFINER with explicit
--    app.current_account_id() and app.catalogue_source_visible(...) guards,
--    UNION index lookups via app.fold_card_search_text(...), and a single
--    correlated bool_or(...) printing check instead of hashing app.printing twice.
-- 2. app.read_my_account(): avoid scanning app.asset_availability (which aggregates
--    all held asset_hold rows DB-wide) on every account poll; compute the caller's
--    coin hold inline using a partial index on app.asset_hold (id) WHERE state = 'held'.
-- 3. Add partial indexes on app.event_participant and app.event for read_tables_directory.

CREATE INDEX IF NOT EXISTS asset_hold_held_id_idx
  ON app.asset_hold (id)
  WHERE state = 'held';

CREATE INDEX IF NOT EXISTS event_participant_active_event_seat_idx
  ON app.event_participant (event_id, seat_index)
  WHERE NOT dropped;

CREATE INDEX IF NOT EXISTS event_open_mode_state_idx
  ON app.event (play_mode, state, created_at DESC)
  WHERE state IN ('scheduled', 'lobby', 'drafting', 'deckbuilding', 'running');

CREATE INDEX IF NOT EXISTS card_definition_front_face_folded_idx
  ON app.card_definition (app.fold_card_search_text(split_part(name, ' // ', 1)))
  WHERE strpos(name, ' // ') > 0;

CREATE INDEX IF NOT EXISTS printing_flavor_name_folded_idx
  ON app.printing (app.fold_card_search_text(flavor_name))
  WHERE flavor_name IS NOT NULL;

CREATE INDEX IF NOT EXISTS printing_flavor_front_folded_idx
  ON app.printing (app.fold_card_search_text(split_part(flavor_name, ' // ', 1)))
  WHERE flavor_name IS NOT NULL AND strpos(flavor_name, ' // ') > 0;

CREATE OR REPLACE FUNCTION app.resolve_my_card_names(p_names text[])
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  count_in integer;
  result jsonb;
BEGIN
  IF p_names IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  count_in := coalesce(array_length(p_names, 1), 0);
  IF count_in < 1 OR count_in > 200 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM unnest(p_names) AS raw(val)
    WHERE raw.val IS NULL OR length(raw.val) > 1024
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  WITH inputs AS (
    SELECT
      ord,
      raw_name,
      app.fold_card_search_text(btrim(raw_name)) AS needle
    FROM unnest(p_names) WITH ORDINALITY AS t(raw_name, ord)
  ),
  distinct_needles AS (
    SELECT DISTINCT needle FROM inputs WHERE needle <> ''
  ),
  candidate_defs AS (
    SELECT d.id
    FROM app.card_definition d
    WHERE app.fold_card_search_text(d.name) IN (SELECT needle FROM distinct_needles)
    UNION
    SELECT d.id
    FROM app.card_definition d
    WHERE strpos(d.name, ' // ') > 0
      AND app.fold_card_search_text(split_part(d.name, ' // ', 1)) IN (SELECT needle FROM distinct_needles)
      AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
  ),
  eligible AS (
    SELECT
      d.id,
      d.name,
      app.fold_card_search_text(d.name) AS norm_name,
      CASE
        WHEN strpos(d.name, ' // ') > 0
          AND lower(split_part(d.name, ' // ', 1)) <> lower(split_part(d.name, ' // ', 2))
        THEN app.fold_card_search_text(split_part(d.name, ' // ', 1))
        ELSE NULL
      END AS norm_front
    FROM candidate_defs cd
    JOIN app.card_definition d ON d.id = cd.id
    WHERE d.stage2_playable IS DISTINCT FROM false
      AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN (
        'plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem'
      )
      AND COALESCE((
        SELECT bool_or(
          NOT app.is_excluded_non_product_set(s.code, s.name)
          AND lower(COALESCE(p.layout, '')) NOT IN (
            'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
          )
        )
        FROM app.printing p
        JOIN app.card_set s ON s.id = p.set_id
        WHERE p.definition_id = d.id
          AND (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
          AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
      ), true)
  ),
  exact_hits AS (
    SELECT norm_name AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_name IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_name
  ),
  front_hits AS (
    SELECT norm_front AS needle, count(*) AS cnt, min(id::text)::uuid AS first_id
    FROM eligible
    WHERE norm_front IS NOT NULL
      AND norm_front IN (SELECT needle FROM distinct_needles)
    GROUP BY norm_front
  ),
  unresolved_needles AS (
    SELECT dn.needle
    FROM distinct_needles dn
    LEFT JOIN exact_hits eh ON eh.needle = dn.needle
    LEFT JOIN front_hits fh ON fh.needle = dn.needle
    WHERE eh.needle IS NULL AND fh.needle IS NULL
  ),
  flavor_candidate_ids AS (
    SELECT p.id
    FROM app.printing p
    WHERE p.flavor_name IS NOT NULL
      AND app.fold_card_search_text(p.flavor_name) IN (SELECT needle FROM unresolved_needles)
    UNION
    SELECT p.id
    FROM app.printing p
    WHERE p.flavor_name IS NOT NULL
      AND strpos(p.flavor_name, ' // ') > 0
      AND app.fold_card_search_text(split_part(p.flavor_name, ' // ', 1)) IN (SELECT needle FROM unresolved_needles)
      AND lower(split_part(p.flavor_name, ' // ', 1)) <> lower(split_part(p.flavor_name, ' // ', 2))
  ),
  flavor_candidates AS (
    SELECT
      p.id AS printing_id,
      d.id AS definition_id,
      app.fold_card_search_text(p.flavor_name) AS norm_flavor,
      CASE
        WHEN strpos(p.flavor_name, ' // ') > 0
          AND lower(split_part(p.flavor_name, ' // ', 1)) <> lower(split_part(p.flavor_name, ' // ', 2))
        THEN app.fold_card_search_text(split_part(p.flavor_name, ' // ', 1))
        ELSE NULL
      END AS norm_flavor_front,
      CASE WHEN lower(COALESCE(p.finish, 'nonfoil')) IN ('nonfoil', 'non-foil') THEN 0 ELSE 1 END AS finish_rank,
      s.released_at
    FROM flavor_candidate_ids fci
    JOIN app.printing p ON p.id = fci.id
    JOIN app.card_definition d ON d.id = p.definition_id
    JOIN app.card_set s ON s.id = p.set_id
    WHERE (p.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(p.catalogue_receipt_id))
      AND (d.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(d.catalogue_receipt_id))
      AND (s.catalogue_receipt_id IS NULL OR app.catalogue_source_visible(s.catalogue_receipt_id))
      AND d.stage2_playable IS DISTINCT FROM false
      AND NOT app.is_excluded_non_product_set(s.code, s.name)
      AND lower(COALESCE(p.layout, '')) NOT IN (
        'planar', 'scheme', 'vanguard', 'token', 'double_faced_token', 'emblem', 'art_series', 'front_card'
      )
      AND COALESCE(d.type_line, '') NOT ILIKE 'Token %'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane —%'
      AND COALESCE(d.type_line, '') NOT ILIKE 'Plane -%'
      AND lower(COALESCE(d.type_line, '')) NOT IN (
        'plane', 'phenomenon', 'scheme', 'ongoing scheme', 'vanguard', 'emblem'
      )
  ),
  flavor_exact_ranked AS (
    SELECT
      norm_flavor AS needle,
      definition_id,
      printing_id,
      row_number() OVER (
        PARTITION BY norm_flavor
        ORDER BY finish_rank ASC, released_at DESC NULLS LAST, printing_id ASC
      ) AS rn
    FROM flavor_candidates
    WHERE norm_flavor IN (SELECT needle FROM unresolved_needles)
  ),
  flavor_exact_hits AS (
    SELECT
      needle,
      count(DISTINCT definition_id) AS def_cnt,
      min(definition_id::text)::uuid AS first_def_id,
      max(CASE WHEN rn = 1 THEN printing_id::text END)::uuid AS preferred_printing_id
    FROM flavor_exact_ranked
    GROUP BY needle
  ),
  flavor_front_ranked AS (
    SELECT
      norm_flavor_front AS needle,
      definition_id,
      printing_id,
      row_number() OVER (
        PARTITION BY norm_flavor_front
        ORDER BY finish_rank ASC, released_at DESC NULLS LAST, printing_id ASC
      ) AS rn
    FROM flavor_candidates
    WHERE norm_flavor_front IS NOT NULL
      AND norm_flavor_front IN (SELECT needle FROM unresolved_needles)
  ),
  flavor_front_hits AS (
    SELECT
      needle,
      count(DISTINCT definition_id) AS def_cnt,
      min(definition_id::text)::uuid AS first_def_id,
      max(CASE WHEN rn = 1 THEN printing_id::text END)::uuid AS preferred_printing_id
    FROM flavor_front_ranked
    GROUP BY needle
  )
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'name', i.raw_name,
        'state', CASE
          WHEN i.needle = '' THEN 'missing'
          WHEN eh.cnt = 1 THEN 'resolved'
          WHEN eh.cnt > 1 THEN 'ambiguous'
          WHEN fh.cnt = 1 THEN 'resolved'
          WHEN fh.cnt > 1 THEN 'ambiguous'
          WHEN flh.def_cnt = 1 THEN 'resolved'
          WHEN flh.def_cnt > 1 THEN 'ambiguous'
          WHEN flfh.def_cnt = 1 THEN 'resolved'
          WHEN flfh.def_cnt > 1 THEN 'ambiguous'
          ELSE 'missing'
        END,
        'definitionId', CASE
          WHEN i.needle = '' THEN NULL
          WHEN eh.cnt = 1 THEN eh.first_id
          WHEN eh.cnt IS NULL AND fh.cnt = 1 THEN fh.first_id
          WHEN eh.cnt IS NULL AND fh.cnt IS NULL AND flh.def_cnt = 1 THEN flh.first_def_id
          WHEN eh.cnt IS NULL AND fh.cnt IS NULL AND flh.def_cnt IS NULL AND flfh.def_cnt = 1 THEN flfh.first_def_id
          ELSE NULL
        END,
        'printingId', CASE
          WHEN i.needle = '' THEN NULL
          WHEN eh.cnt IS NOT NULL OR fh.cnt IS NOT NULL THEN NULL
          WHEN flh.def_cnt = 1 THEN flh.preferred_printing_id
          WHEN flh.def_cnt IS NULL AND flfh.def_cnt = 1 THEN flfh.preferred_printing_id
          ELSE NULL
        END
      )
      ORDER BY i.ord
    ),
    '[]'::jsonb
  )
  INTO result
  FROM inputs i
  LEFT JOIN exact_hits eh ON eh.needle = i.needle
  LEFT JOIN front_hits fh ON fh.needle = i.needle
  LEFT JOIN flavor_exact_hits flh ON flh.needle = i.needle
  LEFT JOIN flavor_front_hits flfh ON flfh.needle = i.needle;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('items', result)
  );
END;
$$;

REVOKE ALL ON FUNCTION app.resolve_my_card_names(text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_my_card_names(text[]) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_account()
RETURNS jsonb
LANGUAGE plpgsql
STABLE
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
              AND h.state = 'held'
          ), 0) AS held
        FROM app.asset_owner o
        JOIN app.inventory_asset i ON i.owner_id = o.id
        JOIN app.asset_definition d ON d.id = i.asset_definition_id
        WHERE o.account_id = actor
          AND d.kind = 'coin'
          AND d.currency_key = 'coin'
      ) w
    ),
    'tradeRestricted', app.my_account_trade_restricted()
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

REVOKE ALL ON FUNCTION app.read_my_account()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_account() TO authenticated;
