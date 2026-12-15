-- Fix two SQL defects in League Milestone command RPCs:
-- 1. `app.start_milestone_questline` used local variable `assignment_id`, which
--    was ambiguous against `app.account_milestone_daily_offer.assignment_id`.
-- 2. Both `app.start_milestone_questline` and `app.abandon_milestone_questline`
--    stored non-string JSON values (integers / nested `milestones` object) in
--    `app.command_receipt.response_payload`, violating the table's
--    `command_response_envelope` check constraint (which requires flat string
--    values in `response_payload.data`). Store string-only receipt metadata via
--    `app.finish_account_command`, and return the typed response with the fresh
--    `app.build_account_milestones_payload(p_actor)` (including on idempotent
--    replays).
BEGIN;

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
  v_assignment_id uuid;
  v_charged integer;
  v_remaining integer;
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
    IF receipt.state = 'accepted' THEN
      RETURN jsonb_build_object(
        'status', 'success',
        'data', jsonb_build_object(
          'assignmentId', receipt.response_payload->'data'->>'assignmentId',
          'definitionKey', receipt.response_payload->'data'->>'definitionKey',
          'chargedCoins', coalesce((receipt.response_payload->'data'->>'chargedCoins')::integer, 0),
          'remainingAvailableCoins', coalesce((receipt.response_payload->'data'->>'remainingAvailableCoins')::integer, 0),
          'milestones', app.build_account_milestones_payload(p_actor)
        )
      );
    END IF;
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
  RETURNING id INTO v_assignment_id;

  UPDATE app.account_milestone_daily_offer
  SET started_at = now_ts,
      assignment_id = v_assignment_id
  WHERE id = offer.id;

  v_charged := def.buy_in_coins::integer;
  v_remaining := greatest(0, available_coins - def.buy_in_coins)::integer;

  PERFORM app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'assignmentId', v_assignment_id::text,
      'definitionKey', def.key,
      'chargedCoins', v_charged::text,
      'remainingAvailableCoins', v_remaining::text
    )
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'assignmentId', v_assignment_id,
      'definitionKey', def.key,
      'chargedCoins', v_charged,
      'remainingAvailableCoins', v_remaining,
      'milestones', app.build_account_milestones_payload(p_actor)
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.abandon_milestone_questline(
  p_actor uuid,
  p_milestone_id uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  target app.account_milestone;
BEGIN
  IF p_actor IS NULL OR p_milestone_id IS NULL OR p_request IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('milestone', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'milestone_abandon',
    p_milestone_id::text,
    jsonb_build_object('milestoneId', p_milestone_id)
  );
  IF receipt.state <> 'pending' THEN
    IF receipt.state = 'accepted' THEN
      RETURN jsonb_build_object(
        'status', 'success',
        'data', jsonb_build_object(
          'abandonedId', receipt.response_payload->'data'->>'abandonedId',
          'milestones', app.build_account_milestones_payload(p_actor)
        )
      );
    END IF;
    RETURN receipt.response_payload;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO target
  FROM app.account_milestone
  WHERE id = p_milestone_id AND account_id = p_actor
  FOR UPDATE;

  IF target.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'not_found'));
  END IF;

  IF target.status <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'not_active'));
  END IF;

  UPDATE app.account_milestone
  SET status = 'abandoned',
      ended_at = clock_timestamp()
  WHERE id = target.id;

  PERFORM app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'abandonedId', target.id::text
    )
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'abandonedId', target.id,
      'milestones', app.build_account_milestones_payload(p_actor)
    )
  );
END $$;

REVOKE ALL ON FUNCTION
  app.start_milestone_questline(uuid, uuid, uuid),
  app.abandon_milestone_questline(uuid, uuid, uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.start_milestone_questline(uuid, uuid, uuid),
  app.abandon_milestone_questline(uuid, uuid, uuid)
TO service_role;

COMMIT;
