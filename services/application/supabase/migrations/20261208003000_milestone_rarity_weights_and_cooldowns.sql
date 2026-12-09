-- Weighted Milestone Daily Offers + Tiered Per-Track & Weekly Cooldowns
--
-- 1. Weighted daily offers (`offer_weight` on `app.milestone_definition`):
--      - Mono-Color Pillars (5):   600 (1.00x)
--      - Archetypes & Mechanics:   400 (1 / 1.5x)
--      - Format Specialist (Draft):270 (1 / 2.2x)
--      - Iconic Tribes (7):        240 (1 / 2.5x)
--      - Character Story (7):      200 (1 / 3.0x)
--      - Chase Megatrack (Alt Win):150 (1 / 4.0x)
-- 2. Tiered per-track cooldown (non-starter tracks):
--      - Net profit >= 3,000 coins: 90-day (once per season) cooldown on that track
--      - Net profit > 0 and < 3,000: 30-day cooldown on that track
--      - Net profit <= 0 (failed/abandoned at loss): 0-day cooldown
-- 3. Weekly Milestone Cooldown (UTC Monday 00:00 reset, excludes starter Welcome):
--      - Max 2 big-profit (>= 3,000 net) milestones per UTC week
--      - Max 4 profitable (> 0 net) milestones total per UTC week
--      - Active tracks can always finish; cooldown blocks starting new tracks until weekly reset.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Add `offer_weight` column to `app.milestone_definition` & seed weights
-- ---------------------------------------------------------------------------
ALTER TABLE app.milestone_definition
  ADD COLUMN IF NOT EXISTS offer_weight integer NOT NULL DEFAULT 400
  CHECK (offer_weight BETWEEN 1 AND 10000);

-- Mono-Color Pillars (600)
UPDATE app.milestone_definition
SET offer_weight = 600
WHERE key IN (
  'white-legion-v1',
  'stack-and-tempo-v1',
  'blood-pact-v1',
  'red-deck-wins-v2',
  'force-of-nature-v1'
);

-- Archetypes & Mechanics (400)
UPDATE app.milestone_definition
SET offer_weight = 400
WHERE key IN (
  'metalcraft-v1',
  'planeswalker-oath-v1',
  'storm-count-v1',
  'compleation-v1',
  'millstone-v1',
  'commander-damage-v1',
  'landfall-v1',
  'graveyard-shift-v1',
  'enchantress-v1',
  'high-roller-v1',
  'token-swarm-v1',
  'aristocrats-v1',
  'kindred-v1',
  'eldrazi-v1',
  'counters-v1',
  'blink-v1',
  'lifegain-v1',
  'five-color-v1',
  'hammer-time-v1',
  'grand-larceny-v1',
  'lockdown-v1'
);

-- Format Specialist (270)
UPDATE app.milestone_definition
SET offer_weight = 270
WHERE key = 'draft-specialist-v1';

-- Iconic Tribes (240)
UPDATE app.milestone_definition
SET offer_weight = 240
WHERE key IN (
  'goblin-horde-v1',
  'merfolk-tide-v1',
  'clerics-order-v1',
  'elven-court-v1',
  'crimson-court-v1',
  'dragonstorm-v1',
  'knights-oath-v1'
);

-- Character Story Tracks (200)
UPDATE app.milestone_definition
SET offer_weight = 200
WHERE key IN (
  'liliana-story-v1',
  'elspeth-story-v1',
  'jace-story-v1',
  'chandra-story-v1',
  'nissa-story-v1',
  'nahiri-story-v1',
  'bolas-story-v1',
  'teferi-story-v1'
);

-- Chase Megatrack (150)
UPDATE app.milestone_definition
SET offer_weight = 150
WHERE key = 'alt-win-cons-v1';

-- ---------------------------------------------------------------------------
-- 2. Helpers: per-track cooldown check & weekly Milestone Cooldown summary
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.milestone_definition_on_cooldown(
  p_actor uuid,
  p_definition_id uuid,
  p_now timestamptz DEFAULT clock_timestamp()
) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1
    FROM app.account_milestone am
    JOIN app.milestone_definition d ON d.id = am.milestone_definition_id
    LEFT JOIN LATERAL (
      SELECT coalesce(sum(p.reward_coins), 0) AS total_payout
      FROM app.account_milestone_step_payout p
      WHERE p.account_milestone_id = am.id
    ) pay ON true
    WHERE am.account_id = p_actor
      AND am.milestone_definition_id = p_definition_id
      AND d.is_starter = false
      AND am.status <> 'active'
      AND (
        (
          (pay.total_payout - d.buy_in_coins) >= 3000
          AND coalesce(am.ended_at, am.started_at) > p_now - interval '90 days'
        )
        OR (
          (pay.total_payout - d.buy_in_coins) > 0
          AND (pay.total_payout - d.buy_in_coins) < 3000
          AND coalesce(am.ended_at, am.started_at) > p_now - interval '30 days'
        )
      )
  );
$$;

CREATE OR REPLACE FUNCTION app.milestone_weekly_cooldown_status(
  p_actor uuid,
  p_now timestamptz DEFAULT clock_timestamp()
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  week_start timestamptz := (date_trunc('week', p_now AT TIME ZONE 'UTC') AT TIME ZONE 'UTC');
  week_resets_at timestamptz := week_start + interval '7 days';
  big_count integer := 0;
  profitable_count integer := 0;
  big_limit integer := 2;
  profitable_limit integer := 4;
BEGIN
  IF p_actor IS NOT NULL THEN
    WITH week_tracks AS (
      SELECT
        am.id,
        coalesce(sum(p.reward_coins), 0) - d.buy_in_coins AS net_coins
      FROM app.account_milestone am
      JOIN app.milestone_definition d ON d.id = am.milestone_definition_id
      LEFT JOIN app.account_milestone_step_payout p ON p.account_milestone_id = am.id
      WHERE am.account_id = p_actor
        AND d.is_starter = false
        AND (
          am.started_at >= week_start
          OR EXISTS (
            SELECT 1
            FROM app.account_milestone_step_payout wp
            WHERE wp.account_milestone_id = am.id
              AND wp.awarded_at >= week_start
          )
        )
      GROUP BY am.id, d.buy_in_coins
    )
    SELECT
      coalesce(count(*) FILTER (WHERE net_coins >= 3000), 0)::integer,
      coalesce(count(*) FILTER (WHERE net_coins > 0), 0)::integer
    INTO big_count, profitable_count
    FROM week_tracks;
  END IF;

  RETURN jsonb_build_object(
    'onCooldown', (big_count >= big_limit OR profitable_count >= profitable_limit),
    'bigProfitCount', big_count,
    'bigProfitLimit', big_limit,
    'profitableCount', profitable_count,
    'profitableLimit', profitable_limit,
    'resetsAt', week_resets_at
  );
END $$;

-- ---------------------------------------------------------------------------
-- 3. Update `app.ensure_account_milestones`: weighted offers + per-track cooldown
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.ensure_account_milestones(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  today text := to_char(now_ts AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  starter_def app.milestone_definition;
  has_starter boolean;
  existing_offers integer;
  slot_idx integer := 0;
  cand record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN;
  END IF;

  -- 1. Expire any active milestones past their deadline.
  UPDATE app.account_milestone
  SET status = 'expired',
      ended_at = now_ts
  WHERE account_id = p_actor
    AND status = 'active'
    AND expires_at <= now_ts;

  -- 2. Auto-assign the active starter milestone once per account (never twice across revisions).
  SELECT * INTO starter_def
  FROM app.milestone_definition
  WHERE is_starter = true AND active = true
  ORDER BY created_at DESC
  LIMIT 1;

  IF starter_def.id IS NOT NULL THEN
    SELECT EXISTS (
      SELECT 1
      FROM app.account_milestone am
      JOIN app.milestone_definition md ON md.id = am.milestone_definition_id
      WHERE am.account_id = p_actor
        AND md.is_starter = true
    ) INTO has_starter;

    IF NOT has_starter THEN
      INSERT INTO app.account_milestone (
        account_id, milestone_definition_id, source_day, status,
        current_step_index, current_step_progress, started_at, expires_at
      )
      VALUES (
        p_actor,
        starter_def.id,
        today,
        'active',
        0,
        0,
        now_ts,
        now_ts + make_interval(days => starter_def.duration_days)
      );
    END IF;
  END IF;

  -- 3. Ensure today's 3 weighted daily offers are rolled once per UTC day,
  --    excluding active tracks and tracks currently on per-track cooldown.
  SELECT count(*) INTO existing_offers
  FROM app.account_milestone_daily_offer
  WHERE account_id = p_actor AND utc_day = today;

  IF existing_offers < 3 THEN
    slot_idx := existing_offers;
    FOR cand IN
      SELECT d.id
      FROM app.milestone_definition d
      WHERE d.active = true
        AND d.is_starter = false
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone am
          WHERE am.account_id = p_actor
            AND am.milestone_definition_id = d.id
            AND am.status = 'active'
        )
        AND NOT EXISTS (
          SELECT 1 FROM app.account_milestone_daily_offer o
          WHERE o.account_id = p_actor
            AND o.utc_day = today
            AND o.milestone_definition_id = d.id
        )
        AND NOT app.milestone_definition_on_cooldown(p_actor, d.id, now_ts)
      ORDER BY
        -ln(greatest(
          1e-12::double precision,
          (('x' || substr(md5(p_actor::text || ':' || today || ':' || d.key), 1, 7))::bit(28)::int::double precision + 0.5)
            / 268435456.0
        )) / greatest(1, d.offer_weight)::double precision
      LIMIT (3 - existing_offers)
    LOOP
      INSERT INTO app.account_milestone_daily_offer (
        account_id, utc_day, slot_index, milestone_definition_id
      )
      VALUES (p_actor, today, slot_idx, cand.id)
      ON CONFLICT DO NOTHING;
      slot_idx := slot_idx + 1;
    END LOOP;
  END IF;
END $$;

-- ---------------------------------------------------------------------------
-- 4. Expose `weeklyCooldown` in `app.build_account_milestones_payload`
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.build_account_milestones_payload(p_actor uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  today text := to_char(now_ts AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  resets_at timestamptz := (date_trunc('day', now_ts AT TIME ZONE 'UTC') + interval '1 day') AT TIME ZONE 'UTC';
  active_json jsonb;
  offers_json jsonb;
  cooldown_json jsonb;
BEGIN
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'id', am.id,
      'definitionKey', d.key,
      'title', d.title,
      'artQuery', d.art_query,
      'iconKey', d.icon_key,
      'buyInCoins', d.buy_in_coins::integer,
      'status', am.status,
      'currentStepIndex', am.current_step_index,
      'currentStepProgress', am.current_step_progress,
      'startedAt', am.started_at,
      'expiresAt', am.expires_at,
      'steps', (
        SELECT coalesce(jsonb_agg(
          jsonb_build_object(
            'index', s.step_index,
            'objective', s.objective_text,
            'factKind', s.fact_kind,
            'target', s.target,
            'rewardCoins', s.reward_coins::integer,
            'iconKey', s.icon_key,
            'state', CASE
              WHEN am.current_step_index > s.step_index OR p.account_milestone_id IS NOT NULL THEN 'completed'
              WHEN am.current_step_index = s.step_index AND am.status = 'active' THEN 'active'
              ELSE 'locked'
            END,
            'current', CASE
              WHEN am.current_step_index > s.step_index OR p.account_milestone_id IS NOT NULL THEN s.target
              WHEN am.current_step_index = s.step_index AND am.status = 'active' THEN least(s.target, am.current_step_progress)
              ELSE 0
            END,
            'awardedAt', p.awarded_at
          )
          ORDER BY s.step_index
        ), '[]'::jsonb)
        FROM app.milestone_step_definition s
        LEFT JOIN app.account_milestone_step_payout p
          ON p.account_milestone_id = am.id AND p.step_index = s.step_index
        WHERE s.milestone_definition_id = d.id
      )
    )
    ORDER BY d.is_starter DESC, am.started_at ASC, am.id ASC
  ), '[]'::jsonb)
  INTO active_json
  FROM app.account_milestone am
  JOIN app.milestone_definition d ON d.id = am.milestone_definition_id
  WHERE am.account_id = p_actor
    AND am.status = 'active';

  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'offerId', o.id,
      'slotIndex', o.slot_index,
      'definitionKey', d.key,
      'title', d.title,
      'artQuery', d.art_query,
      'iconKey', d.icon_key,
      'durationDays', d.duration_days,
      'buyInCoins', d.buy_in_coins::integer,
      'stepCount', (
        SELECT count(*)::integer
        FROM app.milestone_step_definition s
        WHERE s.milestone_definition_id = d.id
      ),
      'totalRewardCoins', (
        SELECT coalesce(sum(s.reward_coins), 0)::integer
        FROM app.milestone_step_definition s
        WHERE s.milestone_definition_id = d.id
      ),
      'startedToday', (o.started_at IS NOT NULL)
    )
    ORDER BY o.slot_index ASC
  ), '[]'::jsonb)
  INTO offers_json
  FROM app.account_milestone_daily_offer o
  JOIN app.milestone_definition d ON d.id = o.milestone_definition_id
  WHERE o.account_id = p_actor
    AND o.utc_day = today;

  cooldown_json := app.milestone_weekly_cooldown_status(p_actor, now_ts);

  RETURN jsonb_build_object(
    'activeMilestones', active_json,
    'dailyOffers', offers_json,
    'maxActiveSlots', 2,
    'utcDay', today,
    'resetsAt', resets_at,
    'weeklyCooldown', cooldown_json
  );
END $$;

-- ---------------------------------------------------------------------------
-- 5. Enforce weekly Milestone Cooldown & per-track cooldown in `start_milestone_questline`
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.start_milestone_questline(
  p_actor uuid,
  p_offer_id uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  today text := to_char(now_ts AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  receipt app.command_receipt;
  offer app.account_milestone_daily_offer;
  def app.milestone_definition;
  active_count integer;
  cooldown_status jsonb;
  actor_owner uuid;
  coin_def uuid;
  coin_inv uuid;
  available_coins numeric := 0;
  op_id uuid;
  assignment_id uuid;
BEGIN
  IF p_actor IS NULL OR p_offer_id IS NULL OR p_request IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('milestone', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'milestone_start',
    p_offer_id::text,
    jsonb_build_object('offerId', p_offer_id)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_milestones(p_actor);

  SELECT * INTO offer
  FROM app.account_milestone_daily_offer
  WHERE id = p_offer_id AND account_id = p_actor AND utc_day = today
  FOR UPDATE;

  IF offer.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('offer', 'unavailable'));
  END IF;

  IF offer.started_at IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('offer', 'already_started'));
  END IF;

  SELECT * INTO def
  FROM app.milestone_definition
  WHERE id = offer.milestone_definition_id AND active = true;

  IF def.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'unavailable'));
  END IF;

  cooldown_status := app.milestone_weekly_cooldown_status(p_actor, now_ts);
  IF coalesce((cooldown_status->>'onCooldown')::boolean, false) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object(
        'cooldown', 'Milestone cooldown active until weekly reset',
        'resetsAt', cooldown_status->>'resetsAt'
      )
    );
  END IF;

  IF app.milestone_definition_on_cooldown(p_actor, def.id, now_ts) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('milestone', 'This milestone is currently on cooldown')
    );
  END IF;

  SELECT count(*) INTO active_count
  FROM app.account_milestone
  WHERE account_id = p_actor AND status = 'active';

  IF active_count >= 2 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('slots', 'full'));
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.account_milestone
    WHERE account_id = p_actor
      AND milestone_definition_id = def.id
      AND status = 'active'
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'already_active'));
  END IF;

  IF def.buy_in_coins > 0 THEN
    SELECT id INTO actor_owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    IF actor_owner IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    PERFORM app.lock_asset_account_for_write(actor_owner);

    SELECT id INTO coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    IF coin_def IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'unavailable'));
    END IF;

    SELECT i.id INTO coin_inv
    FROM app.inventory_asset i
    WHERE i.owner_id = actor_owner AND i.asset_definition_id = coin_def
    FOR UPDATE;

    IF coin_inv IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    SELECT coalesce(v.available, 0) INTO available_coins
    FROM app.asset_availability v
    WHERE v.id = coin_inv;

    IF available_coins < def.buy_in_coins THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
    END IF;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('milestone_buy_in', p_request::text, 'milestone_buy_in', p_actor, now_ts, 'pending')
    RETURNING id INTO op_id;

    INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES (op_id, coin_inv, 'debit', def.buy_in_coins, 'milestone_buy_in', def.key);

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = op_id;
    UPDATE app.command_receipt SET operation_id = op_id WHERE id = receipt.id;
  END IF;

  INSERT INTO app.account_milestone (
    account_id, milestone_definition_id, source_day, status,
    buy_in_operation_id, current_step_index, current_step_progress,
    started_at, expires_at
  )
  VALUES (
    p_actor,
    def.id,
    today,
    'active',
    op_id,
    0,
    0,
    now_ts,
    now_ts + make_interval(days => def.duration_days)
  )
  RETURNING id INTO assignment_id;

  UPDATE app.account_milestone_daily_offer
  SET started_at = now_ts,
      assignment_id = assignment_id
  WHERE id = offer.id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'assignmentId', assignment_id,
      'definitionKey', def.key,
      'chargedCoins', def.buy_in_coins::integer,
      'remainingAvailableCoins', greatest(0, available_coins - def.buy_in_coins)::integer,
      'milestones', app.build_account_milestones_payload(p_actor)
    )
  );
END $$;

REVOKE ALL ON FUNCTION
  app.milestone_definition_on_cooldown(uuid, uuid, timestamptz),
  app.milestone_weekly_cooldown_status(uuid, timestamptz)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.milestone_definition_on_cooldown(uuid, uuid, timestamptz),
  app.milestone_weekly_cooldown_status(uuid, timestamptz)
TO service_role;

COMMIT;
