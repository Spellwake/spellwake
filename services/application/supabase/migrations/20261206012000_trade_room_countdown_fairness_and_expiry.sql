-- Trade Room v2: server-authoritative 5-second countdown after both players
-- ready, mutual unready on any unready/edit, live trade-restricted unevenness
-- gating on Ready, 7-day inactivity auto-close, and trade-started / completed
-- notifications.
BEGIN;

ALTER TABLE app.trade_session
  ADD COLUMN IF NOT EXISTS countdown_ends_at timestamptz,
  ADD COLUMN IF NOT EXISTS uneven_trade boolean NOT NULL DEFAULT false;

CREATE OR REPLACE FUNCTION app.trade_session_json(p_session app.trade_session) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  init_acc app.account;
  cp_acc app.account;
  init_restricted boolean;
  cp_restricted boolean;
  v_expired boolean := false;
  v_state text := p_session.state;
BEGIN
  SELECT * INTO init_acc FROM app.account WHERE id = p_session.initiator_id;
  SELECT * INTO cp_acc FROM app.account WHERE id = p_session.counterparty_id;

  IF p_session.state = 'active'
     AND p_session.updated_at < statement_timestamp() - interval '7 days' THEN
    v_expired := true;
    v_state := 'canceled';
  END IF;

  init_restricted := app.account_trade_restricted(p_session.initiator_id);
  cp_restricted := app.account_trade_restricted(p_session.counterparty_id);

  RETURN jsonb_build_object(
    'id', p_session.id,
    'state', v_state,
    'revision', p_session.revision::text,
    'initiator', app.account_identity_json(init_acc),
    'counterparty', app.account_identity_json(cp_acc),
    'initiatorReady', CASE WHEN v_expired THEN false ELSE p_session.initiator_ready END,
    'counterpartyReady', CASE WHEN v_expired THEN false ELSE p_session.counterparty_ready END,
    'initiatorConfirmed', CASE WHEN v_expired THEN false ELSE p_session.initiator_confirmed END,
    'counterpartyConfirmed', CASE WHEN v_expired THEN false ELSE p_session.counterparty_confirmed END,
    'initiatorCoins', p_session.initiator_coins::text,
    'counterpartyCoins', p_session.counterparty_coins::text,
    'initiatorItems', COALESCE((
      SELECT jsonb_agg(jsonb_build_object(
        'assetId', d.id, 'quantity', i.quantity::text, 'asset', app.asset_identity_json(d)
      ) ORDER BY d.id)
      FROM app.trade_session_item i
      JOIN app.asset_definition d ON d.id = i.asset_definition_id
      WHERE i.session_id = p_session.id AND i.owner_id = p_session.initiator_id
    ), '[]'::jsonb),
    'counterpartyItems', COALESCE((
      SELECT jsonb_agg(jsonb_build_object(
        'assetId', d.id, 'quantity', i.quantity::text, 'asset', app.asset_identity_json(d)
      ) ORDER BY d.id)
      FROM app.trade_session_item i
      JOIN app.asset_definition d ON d.id = i.asset_definition_id
      WHERE i.session_id = p_session.id AND i.owner_id = p_session.counterparty_id
    ), '[]'::jsonb),
    'settlementOperationId', p_session.settlement_operation_id,
    'countdownEndsAt', CASE WHEN v_expired THEN NULL ELSE p_session.countdown_ends_at END,
    'expiresAt', p_session.updated_at + interval '7 days',
    'unevenTrade', CASE WHEN v_expired THEN false ELSE p_session.uneven_trade END,
    'initiatorRestricted', init_restricted,
    'counterpartyRestricted', cp_restricted,
    'createdAt', p_session.created_at,
    'updatedAt', p_session.updated_at
  );
END $$;

CREATE OR REPLACE FUNCTION app.create_trade_session(p_counterparty uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  actor_name text;
  authority jsonb;
  receipt app.command_receipt;
  sess app.trade_session;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_counterparty IS NULL OR p_counterparty = actor OR p_request IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;
  receipt := app.begin_account_command(actor, p_request, 'trade_session_create_v1', p_counterparty::text, jsonb_build_object('counterparty', p_counterparty));
  IF receipt.state <> 'pending' THEN
    IF receipt.state = 'accepted' AND (receipt.response_payload->'data'->>'sessionId') IS NOT NULL THEN
      SELECT * INTO sess FROM app.trade_session WHERE id = (receipt.response_payload->'data'->>'sessionId')::uuid;
      IF sess.id IS NOT NULL THEN
        RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
      END IF;
    END IF;
    RETURN receipt.response_payload;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_counterparty AND state = 'active')
     OR EXISTS (SELECT 1 FROM app.block WHERE (blocker_id = p_counterparty AND blocked_id = actor) OR (blocker_id = actor AND blocked_id = p_counterparty)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('counterparty', 'unavailable'));
  END IF;

  -- Auto-close any stale inactive sessions (>7 days) between these two players.
  UPDATE app.trade_session
  SET
    state = 'canceled',
    initiator_ready = false,
    counterparty_ready = false,
    initiator_confirmed = false,
    counterparty_confirmed = false,
    countdown_ends_at = NULL,
    revision = revision + 1,
    updated_at = statement_timestamp()
  WHERE state = 'active'
    AND updated_at < statement_timestamp() - interval '7 days'
    AND (
      (initiator_id = actor AND counterparty_id = p_counterparty)
      OR (initiator_id = p_counterparty AND counterparty_id = actor)
    );

  INSERT INTO app.trade_session(initiator_id, counterparty_id)
  VALUES (actor, p_counterparty)
  RETURNING * INTO sess;

  SELECT username INTO actor_name FROM app.account WHERE id = actor;
  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES (
    p_counterparty,
    'trade_offer',
    sess.id::text,
    COALESCE(NULLIF(actor_name, ''), 'A player') || ' wants to trade'
  )
  ON CONFLICT DO NOTHING;

  PERFORM app.finish_account_command(receipt.id, true, jsonb_build_object('sessionId', sess.id::text));
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
END $$;

CREATE OR REPLACE FUNCTION app.list_my_trade_sessions(p_state text, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 50
     OR (p_state IS NOT NULL AND p_state NOT IN ('active', 'completed', 'canceled')) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  SELECT COALESCE(jsonb_agg(app.trade_session_json(s) ORDER BY s.updated_at DESC), '[]'::jsonb)
  INTO items
  FROM (
    SELECT * FROM app.trade_session
    WHERE actor IN (initiator_id, counterparty_id)
      AND (
        p_state IS NULL
        OR (p_state = 'active' AND state = 'active' AND updated_at >= statement_timestamp() - interval '7 days')
        OR (p_state = 'completed' AND state = 'completed')
        OR (p_state = 'canceled' AND (state = 'canceled' OR (state = 'active' AND updated_at < statement_timestamp() - interval '7 days')))
      )
    ORDER BY updated_at DESC
    LIMIT p_limit
  ) s;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('accountId', actor, 'items', items));
END $$;

CREATE OR REPLACE FUNCTION app.update_trade_session_offer(
  p_session uuid,
  p_expected_revision bigint,
  p_coins numeric,
  p_items jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  sess app.trade_session;
  v_owner_id uuid;
  item jsonb;
  a_id uuid;
  qty numeric;
  proposed_bundle jsonb;
  next_init_coins numeric;
  next_cp_coins numeric;
  init_bundle jsonb;
  cp_bundle jsonb;
  init_restricted boolean;
  cp_restricted boolean;
  v_assessment jsonb;
  v_uneven boolean := false;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_coins IS NULL OR p_coins < 0 OR p_coins <> trunc(p_coins)
     OR jsonb_typeof(COALESCE(p_items, '[]'::jsonb)) <> 'array'
     OR jsonb_array_length(COALESCE(p_items, '[]'::jsonb)) > 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('offer', 'invalid'));
  END IF;

  SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  IF v_owner_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO sess FROM app.trade_session WHERE id = p_session AND actor IN (initiator_id, counterparty_id) FOR UPDATE;
  IF sess.id IS NULL OR sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.updated_at < statement_timestamp() - interval '7 days' THEN
    UPDATE app.trade_session
    SET state = 'canceled', initiator_ready = false, counterparty_ready = false,
        initiator_confirmed = false, counterparty_confirmed = false,
        countdown_ends_at = NULL, revision = revision + 1, updated_at = statement_timestamp()
    WHERE id = p_session;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'expired'));
  END IF;
  IF sess.revision <> p_expected_revision THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('revision', 'conflict'));
  END IF;

  DELETE FROM app.trade_session_item WHERE session_id = p_session AND owner_id = actor;
  FOR item IN SELECT value FROM jsonb_array_elements(COALESCE(p_items, '[]'::jsonb)) LOOP
    a_id := (item->>'assetId')::uuid;
    qty := (item->>'quantity')::numeric;
    IF a_id IS NULL OR qty IS NULL OR qty <= 0 OR qty <> trunc(qty) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid trade item';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = a_id AND kind <> 'coin') THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid trade item';
    END IF;
    INSERT INTO app.trade_session_item(session_id, owner_id, asset_definition_id, quantity)
    VALUES (p_session, actor, a_id, qty);
  END LOOP;

  proposed_bundle := app.trade_session_bundle(p_session, actor, p_coins);
  IF jsonb_array_length(proposed_bundle) > 0 AND NOT app.bundle_available(v_owner_id, proposed_bundle) THEN
    RAISE EXCEPTION USING ERRCODE = 'P0001', MESSAGE = 'insufficient available trade assets';
  END IF;

  next_init_coins := CASE WHEN actor = sess.initiator_id THEN p_coins ELSE sess.initiator_coins END;
  next_cp_coins := CASE WHEN actor = sess.counterparty_id THEN p_coins ELSE sess.counterparty_coins END;
  init_restricted := app.account_trade_restricted(sess.initiator_id);
  cp_restricted := app.account_trade_restricted(sess.counterparty_id);
  IF init_restricted OR cp_restricted THEN
    init_bundle := app.trade_session_bundle(p_session, sess.initiator_id, next_init_coins);
    cp_bundle := app.trade_session_bundle(p_session, sess.counterparty_id, next_cp_coins);
    IF jsonb_array_length(init_bundle) > 0 OR jsonb_array_length(cp_bundle) > 0 THEN
      v_assessment := app.assess_exchange(init_bundle, cp_bundle);
      v_uneven :=
        (init_restricted AND NOT COALESCE((v_assessment->>'outgoingAllowed')::boolean, false))
        OR (cp_restricted AND NOT COALESCE((v_assessment->>'incomingAllowed')::boolean, false));
    END IF;
  END IF;

  -- Any edit resets BOTH sides' readiness and cancels any active countdown.
  UPDATE app.trade_session
  SET
    initiator_coins = next_init_coins,
    counterparty_coins = next_cp_coins,
    initiator_ready = false,
    counterparty_ready = false,
    initiator_confirmed = false,
    counterparty_confirmed = false,
    countdown_ends_at = NULL,
    uneven_trade = v_uneven,
    revision = revision + 1,
    updated_at = statement_timestamp()
  WHERE id = p_session
  RETURNING * INTO sess;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
EXCEPTION
  WHEN raise_exception THEN
    IF SQLERRM = 'insufficient available trade assets' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('assets', 'not enough available offered assets'));
    END IF;
    RAISE;
  WHEN unique_violation OR invalid_parameter_value OR invalid_text_representation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('offer', 'invalid'));
END $$;

CREATE OR REPLACE FUNCTION app.set_trade_session_ready(
  p_session uuid,
  p_expected_revision bigint,
  p_ready boolean
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  sess app.trade_session;
  v_owner_id uuid;
  init_bundle jsonb;
  cp_bundle jsonb;
  actor_bundle jsonb;
  init_restricted boolean;
  cp_restricted boolean;
  v_assessment jsonb;
  next_init_ready boolean;
  next_cp_ready boolean;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO sess FROM app.trade_session WHERE id = p_session AND actor IN (initiator_id, counterparty_id) FOR UPDATE;
  IF sess.id IS NULL OR sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.updated_at < statement_timestamp() - interval '7 days' THEN
    UPDATE app.trade_session
    SET state = 'canceled', initiator_ready = false, counterparty_ready = false,
        initiator_confirmed = false, counterparty_confirmed = false,
        countdown_ends_at = NULL, revision = revision + 1, updated_at = statement_timestamp()
    WHERE id = p_session;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'expired'));
  END IF;
  IF sess.revision <> p_expected_revision THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('revision', 'conflict'));
  END IF;

  -- Unreadying ALWAYS resets BOTH players and cancels any active countdown.
  IF NOT p_ready THEN
    UPDATE app.trade_session
    SET
      initiator_ready = false,
      counterparty_ready = false,
      initiator_confirmed = false,
      counterparty_confirmed = false,
      countdown_ends_at = NULL,
      revision = revision + 1,
      updated_at = statement_timestamp()
    WHERE id = p_session
    RETURNING * INTO sess;
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
  END IF;

  init_bundle := app.trade_session_bundle(p_session, sess.initiator_id, sess.initiator_coins);
  cp_bundle := app.trade_session_bundle(p_session, sess.counterparty_id, sess.counterparty_coins);
  IF jsonb_array_length(init_bundle) = 0 AND jsonb_array_length(cp_bundle) = 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('offer', 'empty'));
  END IF;

  SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  IF v_owner_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  actor_bundle := CASE WHEN actor = sess.initiator_id THEN init_bundle ELSE cp_bundle END;
  IF jsonb_array_length(actor_bundle) > 0 AND NOT app.bundle_available(v_owner_id, actor_bundle) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('assets', 'not enough available offered assets'));
  END IF;

  -- Enforce trade-restricted fairness right on Ready so restricted accounts cannot ready uneven trades.
  init_restricted := app.account_trade_restricted(sess.initiator_id);
  cp_restricted := app.account_trade_restricted(sess.counterparty_id);
  IF init_restricted OR cp_restricted THEN
    v_assessment := app.assess_exchange(init_bundle, cp_bundle);
    IF (init_restricted AND NOT COALESCE((v_assessment->>'outgoingAllowed')::boolean, false))
       OR (cp_restricted AND NOT COALESCE((v_assessment->>'incomingAllowed')::boolean, false)) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('value', 'uneven_trade'));
    END IF;
  END IF;

  next_init_ready := sess.initiator_ready OR (actor = sess.initiator_id);
  next_cp_ready := sess.counterparty_ready OR (actor = sess.counterparty_id);

  UPDATE app.trade_session
  SET
    initiator_ready = next_init_ready,
    counterparty_ready = next_cp_ready,
    countdown_ends_at = CASE
      WHEN next_init_ready AND next_cp_ready THEN COALESCE(sess.countdown_ends_at, statement_timestamp() + interval '5 seconds')
      ELSE NULL
    END,
    revision = revision + 1,
    updated_at = statement_timestamp()
  WHERE id = p_session
  RETURNING * INTO sess;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
END $$;

CREATE OR REPLACE FUNCTION app.confirm_trade_session(
  p_session uuid,
  p_expected_revision bigint
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  sess app.trade_session;
  peer uuid;
  init_bundle jsonb;
  cp_bundle jsonb;
  init_owner uuid;
  cp_owner uuid;
  init_name text;
  cp_name text;
  all_assets uuid[];
  v_assessment jsonb;
  init_restricted boolean;
  cp_restricted boolean;
  operation uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO sess FROM app.trade_session WHERE id = p_session AND actor IN (initiator_id, counterparty_id);
  IF sess.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.state = 'completed' THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
  END IF;
  IF sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;

  peer := CASE WHEN sess.initiator_id = actor THEN sess.counterparty_id ELSE sess.initiator_id END;
  IF NOT app.lock_contact_pair(actor, peer, true, false) OR app.contact_blocked(actor, peer) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('contact', 'trade contact unavailable'));
  END IF;

  SELECT * INTO sess FROM app.trade_session WHERE id = p_session FOR UPDATE;
  IF sess.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.state = 'completed' THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
  END IF;
  IF sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  IF sess.revision <> p_expected_revision THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('revision', 'conflict'));
  END IF;
  IF NOT (sess.initiator_ready AND sess.counterparty_ready) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ready', 'both_parties_required'));
  END IF;
  IF sess.countdown_ends_at IS NOT NULL AND statement_timestamp() < sess.countdown_ends_at THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('countdown', 'in_progress'));
  END IF;

  -- Settle atomically through the canonical double-entry ledger.
  init_bundle := app.trade_session_bundle(p_session, sess.initiator_id, sess.initiator_coins);
  cp_bundle := app.trade_session_bundle(p_session, sess.counterparty_id, sess.counterparty_coins);
  IF jsonb_array_length(init_bundle) = 0 AND jsonb_array_length(cp_bundle) = 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('offer', 'empty'));
  END IF;

  v_assessment := app.assess_exchange(init_bundle, cp_bundle);
  init_restricted := app.account_trade_restricted(sess.initiator_id);
  cp_restricted := app.account_trade_restricted(sess.counterparty_id);
  IF (init_restricted AND NOT COALESCE((v_assessment->>'outgoingAllowed')::boolean, false))
     OR (cp_restricted AND NOT COALESCE((v_assessment->>'incomingAllowed')::boolean, false)) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('value', 'uneven_trade'));
  END IF;

  SELECT id INTO init_owner FROM app.asset_owner WHERE account_id = sess.initiator_id AND state = 'active';
  SELECT id INTO cp_owner FROM app.asset_owner WHERE account_id = sess.counterparty_id AND state = 'active';
  IF init_owner IS NULL OR cp_owner IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  all_assets := app.bundle_asset_ids(init_bundle) || app.bundle_asset_ids(cp_bundle);
  PERFORM app.prepare_exchange_inventory(init_owner, cp_owner, all_assets);
  IF (jsonb_array_length(init_bundle) > 0 AND NOT app.bundle_available(init_owner, init_bundle))
     OR (jsonb_array_length(cp_bundle) > 0 AND NOT app.bundle_available(cp_owner, cp_bundle)) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('assets', 'trade assets no longer available'));
  END IF;

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('trade_settlement', p_session::text, 'trade_session_settlement', actor, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  PERFORM app.apply_exchange(init_owner, cp_owner, init_bundle, cp_bundle, operation, p_session::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  UPDATE app.trade_session
  SET
    initiator_confirmed = true,
    counterparty_confirmed = true,
    state = 'completed',
    countdown_ends_at = NULL,
    settlement_operation_id = operation,
    assessment = v_assessment || jsonb_build_object(
      'initiatorRestricted', init_restricted,
      'counterpartyRestricted', cp_restricted
    ),
    revision = revision + 1,
    updated_at = statement_timestamp()
  WHERE id = p_session
  RETURNING * INTO sess;

  SELECT username INTO init_name FROM app.account WHERE id = sess.initiator_id;
  SELECT username INTO cp_name FROM app.account WHERE id = sess.counterparty_id;

  INSERT INTO app.notification(recipient_id, source_kind, source_ref, body)
  VALUES
    (sess.initiator_id, 'trade_accepted', p_session::text, 'Trade with ' || COALESCE(NULLIF(cp_name, ''), 'player') || ' complete'),
    (sess.counterparty_id, 'trade_accepted', p_session::text, 'Trade with ' || COALESCE(NULLIF(init_name, ''), 'player') || ' complete')
  ON CONFLICT DO NOTHING;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
END $$;

CREATE OR REPLACE FUNCTION app.cancel_trade_session(p_session uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  sess app.trade_session;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO sess FROM app.trade_session WHERE id = p_session AND actor IN (initiator_id, counterparty_id) FOR UPDATE;
  IF sess.id IS NULL OR sess.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unavailable'));
  END IF;
  UPDATE app.trade_session
  SET
    state = 'canceled',
    initiator_ready = false,
    counterparty_ready = false,
    initiator_confirmed = false,
    counterparty_confirmed = false,
    countdown_ends_at = NULL,
    revision = revision + 1,
    updated_at = statement_timestamp()
  WHERE id = p_session
  RETURNING * INTO sess;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('session', app.trade_session_json(sess)));
END $$;

COMMIT;
