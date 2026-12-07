-- 1. Core Schedule Updates:
--    - Move Old School 93/94 out of Wildcard Pool onto Sunday 3:00 PM ET (20:00 UTC)
--    - Move Keeper Sealed from Sunday 12:00 PM ET -> Saturday 12:00 PM ET (17:00 UTC)
-- 2. Wildcard Pool Updates:
--    - Disable `wildcard-old-school` (now a core Sunday slot)
--    - Add `wildcard-historical-sealed` (Historical Sealed, <= 2005)
--    - Include Alpha/Beta/Unlimited (`LEA`, `LEB`, `2ED`) in the `weird` set pool
-- 3. Remove 2HG odd-player early-cancel in `sweep_collection_event_lifecycle`
--    so 9-player 2HG launches and `app.assign_event_pods` drops & refunds 1 player -> 8.
-- 4. Add `app.resolve_event_pack_recipes(p_event_id)` for Chaos (random across all sets),
--    Spoiler Preview (`spoiler_pack_mix`), and standard/flashback/historical/weird Limited.
-- 5. Expose `spoilerPackMix` in `app.read_collection_event_calendar`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Move Old School 93/94 to Sunday 3 PM ET & Keeper Sealed to Saturday 12 PM ET
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule
SET enabled = false
WHERE slot_key = 'sun-sealed-challenge';

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  ('sat-sealed-challenge', 5, 17, 'Weekend Prime', 'sealed_challenge', 'Keeper Sealed',    'sealed',    NULL, NULL, NULL, 600, 0, 250, 64, 'play_booster', 6, 8, 64, 'Keeper Sealed Champion',    true),
  ('sun-oldschool-pm',     6, 20, 'Weekend Prime', 'weekly_swiss',     'Old School 93/94', 'oldschool', NULL, NULL, NULL, 500, 0, 150, 64, NULL,           0, 8, 64, 'Old School 93/94 Champion', true)
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  flight_label = EXCLUDED.flight_label,
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  commander_bracket = EXCLUDED.commander_bracket,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  house_bonus_coins = EXCLUDED.house_bonus_coins,
  house_bonus_max_players = EXCLUDED.house_bonus_max_players,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- ---------------------------------------------------------------------------
-- 2. Wildcard Pool: disable Old School (now core), add Historical Sealed
-- ---------------------------------------------------------------------------
UPDATE app.collection_wildcard_pool
SET enabled = false
WHERE pool_key = 'wildcard-old-school';

INSERT INTO app.collection_wildcard_pool (
  pool_key, event_kind, title, format_key, commander_bracket, set_code_mode,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players, trophy_title, enabled
) VALUES
  ('wildcard-historical-sealed', 'sealed_challenge', 'Historical Sealed', 'sealed', NULL, 'historical', 600, 0, 250, 64, 'draft_booster', 6, 8, 64, 'Historical Sealed Champion', true)
ON CONFLICT (pool_key) DO UPDATE SET
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  set_code_mode = EXCLUDED.set_code_mode,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  house_bonus_coins = EXCLUDED.house_bonus_coins,
  house_bonus_max_players = EXCLUDED.house_bonus_max_players,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- ---------------------------------------------------------------------------
-- 3. Include Alpha/Beta/Unlimited in the `weird` set pool
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.pick_weekly_limited_set(
  p_pool_mode text,
  p_week_idx integer,
  p_as_of date
) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  picked_code text;
BEGIN
  IF p_pool_mode = 'chaos' THEN
    RETURN 'CHAOS';
  ELSIF p_pool_mode = 'current_play' THEN
    SELECT code INTO picked_code
    FROM (
      SELECT upper(cs.code) AS code
      FROM app.card_set cs
      WHERE cs.set_type = 'expansion'
        AND cs.released_at IS NOT NULL
        AND cs.released_at <= p_as_of
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          WHERE upper(sp.set_code) = upper(cs.code)
            AND sp.active = true
            AND NOT sp.is_container
            AND sp.product_line = 'play_booster'
        )
      ORDER BY cs.released_at DESC
      LIMIT 10
    ) recent_ten
    ORDER BY md5('pool-play:' || p_week_idx::text || ':' || code)
    LIMIT 1;
    RETURN coalesce(picked_code, 'FDN');
  ELSIF p_pool_mode = 'flashback_draft' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core', 'masters')
      AND cs.released_at IS NOT NULL
      AND cs.released_at < (p_as_of - interval '3 years')
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY md5('pool-flashback:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'KTK');
  ELSIF p_pool_mode = 'historical' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core')
      AND cs.released_at IS NOT NULL
      AND cs.released_at <= date '2005-12-31'
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line = 'draft_booster'
      )
    ORDER BY md5('pool-historical:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'RAV');
  ELSIF p_pool_mode = 'weird' THEN
    -- Un-sets (funny), Conspiracy, Battlebond, Mystery Booster, Jumpstart, Alpha/Beta/Unlimited.
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE (
      cs.set_type = 'funny'
      OR upper(cs.code) IN ('CNS', 'CN2', 'BBD', 'MB1', 'MB2', 'MBC', 'JMP', 'J22', 'J25', 'LEA', 'LEB', '2ED')
    )
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY md5('pool-weird:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'UNF');
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.pick_weekly_limited_set(text, integer, date)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Pack Recipe Resolver for Chaos, Spoiler Preview Mix, and Standard Limited
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.resolve_event_pack_recipes(
  p_event_id uuid,
  p_pack_count integer DEFAULT 3
) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  occ app.collection_scheduled_occurrence;
  v_count integer := least(greatest(coalesce(p_pack_count, 3), 1), 12);
  v_code text;
  v_recipe_id uuid;
  v_result jsonb := '[]'::jsonb;
  i integer;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'missing');
  END IF;

  SELECT * INTO occ
  FROM app.collection_scheduled_occurrence
  WHERE unified_event_id = p_event_id
     OR idempotency_key = ev.schedule_occurrence_key
  LIMIT 1;

  -- Case 1: Spoiler Preview mixed pack recipe (e.g. ['NEW', 'TRK', 'FRA'])
  IF occ.id IS NOT NULL AND occ.spoiler_pack_mix IS NOT NULL AND cardinality(occ.spoiler_pack_mix) > 0 THEN
    FOREACH v_code IN ARRAY occ.spoiler_pack_mix LOOP
      SELECT br.id INTO v_recipe_id
      FROM app.booster_recipe br
      JOIN app.booster_product bp ON bp.id = br.product_id
      JOIN app.card_set cs ON cs.id = bp.set_id
      WHERE upper(cs.code) = upper(v_code)
      ORDER BY br.id DESC
      LIMIT 1;

      v_result := v_result || jsonb_build_object(
        'setCode', upper(v_code),
        'recipeId', v_recipe_id,
        'mode', CASE WHEN v_recipe_id IS NULL THEN 'spoiler_pool_synthesis' ELSE 'booster_recipe' END
      );
    END LOOP;
    RETURN jsonb_build_object('status', 'success', 'packs', v_result);
  END IF;

  -- Case 2: Chaos Draft / Chaos Sealed -> completely random pack from ANY active booster set per slot
  IF upper(coalesce(occ.set_code, '')) = 'CHAOS' THEN
    FOR i IN 1..v_count LOOP
      SELECT upper(cs.code), br.id INTO v_code, v_recipe_id
      FROM app.booster_recipe br
      JOIN app.booster_product bp ON bp.id = br.product_id
      JOIN app.card_set cs ON cs.id = bp.set_id
      WHERE EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('play_booster', 'draft_booster')
      )
      ORDER BY random()
      LIMIT 1;

      v_result := v_result || jsonb_build_object(
        'setCode', v_code,
        'recipeId', v_recipe_id,
        'mode', 'chaos_random'
      );
    END LOOP;
    RETURN jsonb_build_object('status', 'success', 'packs', v_result);
  END IF;

  -- Case 3: Single-set Limited (Standard, Flashback, Historical, Weird)
  v_code := upper(coalesce(occ.set_code, 'FDN'));
  SELECT br.id INTO v_recipe_id
  FROM app.booster_recipe br
  JOIN app.booster_product bp ON bp.id = br.product_id
  JOIN app.card_set cs ON cs.id = bp.set_id
  WHERE upper(cs.code) = v_code
  ORDER BY br.id DESC
  LIMIT 1;

  FOR i IN 1..v_count LOOP
    v_result := v_result || jsonb_build_object(
      'setCode', v_code,
      'recipeId', v_recipe_id,
      'mode', 'booster_recipe'
    );
  END LOOP;

  RETURN jsonb_build_object('status', 'success', 'packs', v_result);
END $$;

REVOKE ALL ON FUNCTION app.resolve_event_pack_recipes(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5. Expose `spoilerPackMix` in read_collection_event_calendar
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_collection_event_calendar(
  p_from timestamptz,
  p_until timestamptz
) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  now_ts timestamptz := clock_timestamp();
  default_week_start timestamptz := (date_trunc('week', now_ts AT TIME ZONE 'UTC') AT TIME ZONE 'UTC') - interval '1 day';
  window_from timestamptz := coalesce(p_from, default_week_start);
  window_until timestamptz := coalesce(p_until, greatest(window_from + interval '14 days', now_ts + interval '14 days'));
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF window_until < window_from OR window_until - window_from > interval '60 days' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('window', 'calendar window must be between 0 and 60 days'));
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE o.starts_at >= now_ts - interval '1 day'
      AND o.starts_at <= now_ts + interval '7 days'
  ) OR (
    window_until > now_ts + interval '7 days'
    AND window_until <= now_ts + interval '58 days'
    AND NOT EXISTS (
      SELECT 1 FROM app.collection_scheduled_occurrence o
      WHERE o.starts_at >= window_until - interval '7 days'
        AND o.starts_at <= window_until
    )
  ) THEN
    PERFORM app.materialize_collection_calendar_horizon(
      least(greatest(ceil(extract(epoch FROM (window_until - now_ts)) / 86400.0)::integer + 2, 14), 60)
    );
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE (o.state = 'scheduled' AND o.starts_at <= now_ts)
       OR (o.state = 'open' AND o.starts_at + interval '30 minutes' <= now_ts)
  ) OR EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.state = 'lobby'
      AND e.origin <> 'system_scheduled'
      AND e.lobby_expires_at IS NOT NULL
      AND e.lobby_expires_at <= now_ts
  ) THEN
    PERFORM app.sweep_collection_event_lifecycle(0);
    PERFORM app.sweep_unified_event_lifecycle();
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'setName', CASE
      WHEN upper(coalesce(o.set_code, '')) = 'CHAOS' THEN 'Chaos Mix'
      ELSE cs.name
    END,
    'spoilerPackMix', CASE
      WHEN o.spoiler_pack_mix IS NOT NULL THEN to_jsonb(o.spoiler_pack_mix)
      ELSE NULL
    END,
    'flightLabel', o.flight_label,
    'commanderBracket', o.commander_bracket,
    'entryCoins', o.entry_coins::bigint,
    'burnCoins', o.burn_coins::bigint,
    'houseBonusCoins', o.house_bonus_coins::bigint,
    'houseBonusMaxPlayers', o.house_bonus_max_players,
    'requiredProductKind', o.required_product_kind,
    'requiredProductQty', o.required_product_qty,
    'minPlayers', o.min_players,
    'maxPlayers', o.max_players,
    'trophyTitle', o.trophy_title,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'lobbyExpiresAt', CASE
      WHEN e.lobby_expires_at IS NOT NULL THEN to_char(e.lobby_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      ELSE to_char((o.starts_at + interval '30 minutes') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    END,
    'unifiedEventId', o.unified_event_id,
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'participantCount', coalesce((
      SELECT count(*)::integer FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND NOT ep.dropped
    ), 0),
    'myParticipantId', (
      SELECT ep.id FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND ep.account_id = actor AND NOT ep.dropped
      LIMIT 1
    ),
    'myOwnedPacks', coalesce((
      SELECT greatest(
        ia.owned_quantity - coalesce((
          SELECT sum(hl.quantity)
          FROM app.hold_line hl
          JOIN app.asset_hold ah ON ah.id = hl.hold_id
          WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
        ), 0),
        0
      )::integer
      FROM app.asset_owner ao
      JOIN app.asset_definition ad
        ON ad.kind = 'sealed_product'
       AND ad.sealed_product_id = e.required_sealed_product_id
      JOIN app.inventory_asset ia
        ON ia.owner_id = ao.id
       AND ia.asset_definition_id = ad.id
      WHERE ao.account_id = actor
        AND ao.state = 'active'
        AND e.required_sealed_product_id IS NOT NULL
      LIMIT 1
    ), 0),
    'state', CASE
      WHEN e.state = 'lobby' THEN 'open'
      WHEN e.state IN ('drafting', 'deckbuilding', 'running') THEN 'running'
      WHEN e.state IN ('completed', 'canceled') THEN e.state
      ELSE o.state
    END
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  LEFT JOIN app.event e ON e.id = o.unified_event_id
  LEFT JOIN app.card_set cs ON upper(cs.code) = upper(o.set_code)
  WHERE o.starts_at >= window_from
    AND o.starts_at <= window_until;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 6. Patch 2HG odd-player launch check in sweep_collection_event_lifecycle
--    so 9-player 2HG launches (and assign_event_pods drops & refunds 1 -> 8)
-- ---------------------------------------------------------------------------
DO $$
DECLARE
  v_def text;
  v_patched text;
BEGIN
  SELECT pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure) INTO v_def;
  v_patched := replace(
    v_def,
    'IF greatest(active_count, unified_count) < occ.min_players OR (lim_2hg AND mod(greatest(active_count, unified_count), 2) = 1) THEN',
    'IF greatest(active_count, unified_count) < occ.min_players OR (lim_2hg AND (greatest(active_count, unified_count) - mod(greatest(active_count, unified_count), 2)) < occ.min_players) THEN'
  );
  IF v_patched IS DISTINCT FROM v_def THEN
    EXECUTE v_patched;
  END IF;
END $$;

-- ---------------------------------------------------------------------------
-- 7. Purge future unstarted occurrences & re-materialize the 35-day horizon
-- ---------------------------------------------------------------------------
DELETE FROM app.collection_scheduled_occurrence o
WHERE o.starts_at > clock_timestamp()
  AND o.state = 'scheduled'
  AND NOT EXISTS (
    SELECT 1
    FROM app.event e
    JOIN app.event_participant ep ON ep.event_id = e.id
    WHERE e.schedule_occurrence_key = o.idempotency_key
      AND NOT ep.dropped
  );

DELETE FROM app.event e
WHERE e.origin = 'system_scheduled'
  AND e.state = 'scheduled'
  AND e.starts_at > clock_timestamp()
  AND NOT EXISTS (
    SELECT 1 FROM app.event_participant ep WHERE ep.event_id = e.id AND NOT ep.dropped
  );

SELECT app.materialize_collection_calendar_horizon(35);

COMMIT;
