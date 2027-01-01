BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Resolve the active season by UTC [start_at, end_at) quarter boundary first.
--    Matches competitive match settlement (`start_at <= clock_timestamp() AND
--    end_at > clock_timestamp()`) so leaderboards and rank badges never lag on
--    an expired prior quarter across a UTC quarter or New Year boundary, while
--    still falling back cleanly to `(state = 'active') DESC, start_at DESC`
--    for historical fixture tests without a current-quarter row.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.active_season_id() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT id
  FROM app.season
  ORDER BY
    (start_at <= clock_timestamp() AND end_at > clock_timestamp()) DESC,
    (state = 'active' AND end_at > clock_timestamp()) DESC,
    (state = 'active') DESC,
    start_at DESC
  LIMIT 1
$$;

-- ---------------------------------------------------------------------------
-- 2. Close ended seasons during quarterly rollover in
--    `app.sweep_quarterly_seasons_and_supply()`.
--    Previously step 2 promoted the new quarter from 'planned' to 'active' and
--    pre-created the next quarter, but left ended quarters in `state = 'active'`
--    indefinitely.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.sweep_quarterly_seasons_and_supply() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  cur_q_utc timestamp := date_trunc('quarter', now_ts AT TIME ZONE 'UTC');
  next_q_utc timestamp := cur_q_utc + interval '3 months';
  after_q_utc timestamp := cur_q_utc + interval '6 months';
  cur_q_start timestamptz := cur_q_utc AT TIME ZONE 'UTC';
  next_q_start timestamptz := next_q_utc AT TIME ZONE 'UTC';
  after_q_start timestamptz := after_q_utc AT TIME ZONE 'UTC';
  template_row record;
  ended_season record;
  upcoming_season record;
  due_tally record;
  due_drop record;
  cutoff_deep date := (now_ts AT TIME ZONE 'UTC')::date - interval '5 years';
  published_crucible_codes text[];
  candidates jsonb;
  candidate_count integer;
  manifest jsonb;
  seasons_created integer := 0;
  seasons_closed integer := 0;
  seasons_finalized integer := 0;
  ballots_opened integer := 0;
  ballots_tallied integer := 0;
  drops_activated integer := 0;
  waves_unlocked integer := 0;
  sweep_errors integer := 0;
  added integer := 0;
BEGIN
  -- 1a. Retire any superseded older active pools once their event reservations have cleared.
  UPDATE app.set_supply_pool old_p
  SET state = 'retired', updated_at = now_ts
  WHERE old_p.state = 'active'
    AND old_p.reserved_pack_units = 0
    AND EXISTS (
      SELECT 1
      FROM app.set_supply_pool newer
      WHERE upper(newer.set_code) = upper(old_p.set_code)
        AND newer.state = 'active'
        AND (newer.created_at > old_p.created_at OR (newer.created_at = old_p.created_at AND newer.id > old_p.id))
    );

  -- 1b. Advance Wave 2 / Wave 3 unlocks for active wave-gated supply pools.
  waves_unlocked := app.sweep_supply_pool_wave_unlocks();

  -- 2a. Ensure current and upcoming quarterly seasons exist (bootstrapping cleanly even on an
  --     empty `app.season` table using the table's canonical default `elo-v1` ranking policy, and
  --     promoting a rolled-over `'planned'` current quarter to `'active'`).
  SELECT policy_ref, ranking_policy INTO template_row
  FROM app.season
  ORDER BY start_at DESC
  LIMIT 1;

  IF FOUND AND template_row.policy_ref IS NOT NULL AND template_row.ranking_policy IS NOT NULL THEN
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      template_row.policy_ref,
      'active',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO UPDATE
      SET state = 'active'
      WHERE app.season.state = 'planned';
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      template_row.policy_ref,
      'planned',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  ELSE
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      'policy:quarterly-supply-v6',
      'active'
    )
    ON CONFLICT (year, quarter) DO UPDATE
      SET state = 'active'
      WHERE app.season.state = 'planned';
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      'policy:quarterly-supply-v6',
      'planned'
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  END IF;

  -- 2b. Transition any ended seasons out of 'active'/'planned' into 'closed' so
  --     every quarter and year boundary leaves strictly one active current quarter.
  UPDATE app.season
  SET state = 'closed'
  WHERE end_at <= now_ts
    AND state <> 'closed';
  GET DIAGNOSTICS seasons_closed = ROW_COUNT;

  -- 3. Finalize ended ranked seasons.
  FOR ended_season IN
    SELECT id FROM app.season
    WHERE end_at <= now_ts AND ranks_finalized_at IS NULL
    ORDER BY start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_rank_season(ended_season.id);
      seasons_finalized := seasons_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_rank_season(%) failed: % (%)', ended_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 4a. Cutoff gate (start_at - 168h): tally votes & publish winners IMMEDIATELY when voting closes.
  FOR due_tally IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at - interval '168 hours'
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_ballot_result_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.tally_quarterly_supply(due_tally.id);
      ballots_tallied := ballots_tallied + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'tally_quarterly_supply(%) failed: % (%)', due_tally.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 4b. Quarter-start activation gate (start_at): activate supply drops & set pools on Day 0.
  FOR due_drop IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_drop_activated_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.activate_quarterly_supply_drop(due_drop.id);
      -- Validate all deferred drop/stock/window triggers inside this subtransaction so any
      -- error is isolated to this season and cannot roll back the outer cron sweep.
      SET CONSTRAINTS ALL IMMEDIATE;
      SET CONSTRAINTS ALL DEFERRED;
      drops_activated := drops_activated + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'activate_quarterly_supply_drop(%) failed: % (%)', due_drop.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- 5. Symmetrical ballot opening window: open 1 week AFTER the current quarter begins
  --    (UTC-anchored `[quarter_start + 7d, next_quarter_start - 168h)`), aligned with Crucible reveals.
  FOR upcoming_season IN
    SELECT s.id, s.year, s.quarter, s.start_at
    FROM app.season s
    WHERE now_ts >= (((s.start_at AT TIME ZONE 'UTC') - interval '3 months') + interval '7 days') AT TIME ZONE 'UTC'
      AND now_ts < s.start_at - interval '168 hours'
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt r
        WHERE r.principal_key = 'supply-season:' || s.id::text
          AND r.scope = 'supply_ballot_open_v1'
          AND r.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      -- Zero-leak: exclude ONLY Crucible sets whose season reveal is already published.
      published_crucible_codes := app.crucible_incoming_set_codes_for_season(
        upcoming_season.start_at,
        true
      );

      SELECT coalesce(jsonb_agg(c.entry ORDER BY c.set_id), '[]'::jsonb) INTO candidates
      FROM (
        SELECT
          cs.id AS set_id,
          jsonb_build_object(
            'setId', cs.id::text,
            'slotKind', CASE
              WHEN lower(coalesce(cs.set_type, '')) IN (
                'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
                'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
                'archenemy', 'spellbook', 'premium_deck', 'arsenal'
              ) THEN 'supplemental'
              WHEN cs.released_at IS NOT NULL AND cs.released_at <= cutoff_deep THEN 'deep_cut'
              ELSE 'premier'
            END,
            'products', jsonb_build_array(
              jsonb_build_object(
                'recipeId', prod.product_ref::text,
                'weight', '1',
                'normalQuantity', '1000',
                'modifierN', '1',
                'modifierD', '1',
                'modifierRef', 'sha256:' || encode(sha256(convert_to('ballot-mod:' || prod.product_ref::text, 'UTF8')), 'hex')
              )
            )
          ) AS entry
        FROM app.card_set cs
        JOIN LATERAL (
          SELECT coalesce(
            (
              SELECT pr.id
              FROM app.booster_product bp
              JOIN app.booster_recipe pr
                ON pr.product_id = bp.id
               AND pr.qualified_at IS NOT NULL
               AND pr.opening_qualified_at IS NOT NULL
              WHERE bp.set_id = cs.id
              ORDER BY pr.id
              LIMIT 1
            ),
            (
              SELECT sp.id
              FROM app.sealed_product sp
              WHERE upper(sp.set_code) = upper(cs.code)
                AND sp.active
              ORDER BY sp.pack_equivalent_units ASC, sp.id ASC
              LIMIT 1
            )
          ) AS product_ref
        ) prod ON prod.product_ref IS NOT NULL
        WHERE app.catalogue_source_visible(cs.catalogue_receipt_id)
          AND NOT app.is_excluded_non_product_set(cs.code, cs.name)
          AND lower(coalesce(cs.set_type, '')) NOT IN ('token', 'memorabilia', 'minigame', 'alchemy', 'promo', 'treasure_chest')
          AND NOT (upper(coalesce(cs.code, '')) = ANY(published_crucible_codes))
          -- UTC-anchored cooldowns: 6 quarters (eligible again at >= 6q -> strictly > -18m) for Deep-Cut,
          -- 3 quarters (eligible again at >= 3q -> strictly > -9m) for Premier & Supplemental.
          AND NOT EXISTS (
            SELECT 1
            FROM app.season prev
            JOIN app.supply_drop sd ON sd.season_id = prev.id
            WHERE sd.set_id = cs.id
              AND prev.start_at < upcoming_season.start_at
              AND prev.start_at > CASE
                WHEN lower(coalesce(cs.set_type, '')) NOT IN (
                  'masters', 'draft_innovation', 'commander', 'funny', 'jumpstart',
                  'starter', 'duel_deck', 'box', 'from_the_vault', 'planechase',
                  'archenemy', 'spellbook', 'premium_deck', 'arsenal'
                ) AND cs.released_at IS NOT NULL AND cs.released_at <= cutoff_deep
                  THEN ((upcoming_season.start_at AT TIME ZONE 'UTC') - interval '18 months') AT TIME ZONE 'UTC'
                ELSE ((upcoming_season.start_at AT TIME ZONE 'UTC') - interval '9 months') AT TIME ZONE 'UTC'
              END
          )
      ) c;

      candidate_count := jsonb_array_length(candidates);
      IF candidate_count >= 5 THEN
        manifest := jsonb_build_object(
          'version', 'supply-ballot-v1',
          'supplyCoefficient', '76',
          'sourceRef', 'sha256:' || encode(
            sha256(convert_to('spellwake-ballot:' || upcoming_season.year || 'Q' || upcoming_season.quarter || ':' || candidate_count, 'UTF8')),
            'hex'
          ),
          'tieSeed', encode(
            sha256(convert_to('spellwake-tie:' || upcoming_season.year || 'Q' || upcoming_season.quarter, 'UTF8')),
            'hex'
          ),
          'candidates', candidates
        );
        PERFORM app.open_supply_ballot(upcoming_season.id, manifest);
        ballots_opened := ballots_opened + 1;
      END IF;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'open_supply_ballot(%) failed: % (%)', upcoming_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'seasonsCreated', seasons_created,
    'seasonsClosed', seasons_closed,
    'seasonsFinalized', seasons_finalized,
    'ballotsOpened', ballots_opened,
    'ballotsTallied', ballots_tallied,
    'dropsActivated', drops_activated,
    'wavesUnlocked', waves_unlocked,
    'errors', sweep_errors
  );
END $$;

REVOKE ALL ON FUNCTION app.active_season_id(), app.sweep_quarterly_seasons_and_supply()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
