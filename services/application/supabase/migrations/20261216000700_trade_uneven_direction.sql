-- Expose which side of a restricted P2P trade is below fair value (`unevenSide`)
-- without revealing exact assessed coin totals.

ALTER TABLE app.trade_session
  ADD COLUMN IF NOT EXISTS uneven_side text
    CHECK (uneven_side IS NULL OR uneven_side IN ('initiator', 'counterparty', 'both'));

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
    'unevenSide', CASE WHEN v_expired OR NOT p_session.uneven_trade THEN NULL ELSE p_session.uneven_side END,
    'initiatorRestricted', init_restricted,
    'counterpartyRestricted', cp_restricted,
    'createdAt', p_session.created_at,
    'updatedAt', p_session.updated_at
  );
END $$;

DO $$
DECLARE
  src text;
  old_decl text := '  v_uneven boolean := false;';
  new_decl text := E'  v_uneven boolean := false;\n  v_uneven_side text := NULL;\n  v_init_lhs numeric;\n  v_cp_rhs numeric;';
  old_calc text := E'      v_uneven :=\n        (init_restricted AND NOT COALESCE((v_assessment->>''outgoingAllowed'')::boolean, false))\n        OR (cp_restricted AND NOT COALESCE((v_assessment->>''incomingAllowed'')::boolean, false));';
  new_calc text := E'      v_uneven :=\n        (init_restricted AND NOT COALESCE((v_assessment->>''outgoingAllowed'')::boolean, false))\n        OR (cp_restricted AND NOT COALESCE((v_assessment->>''incomingAllowed'')::boolean, false));\n      IF v_uneven THEN\n        v_init_lhs := COALESCE((v_assessment->''outgoing''->''total''->>''numerator'')::numeric, 0)\n          * GREATEST(1, COALESCE((v_assessment->''incoming''->''total''->>''denominator'')::numeric, 1));\n        v_cp_rhs := COALESCE((v_assessment->''incoming''->''total''->>''numerator'')::numeric, 0)\n          * GREATEST(1, COALESCE((v_assessment->''outgoing''->''total''->>''denominator'')::numeric, 1));\n        IF v_init_lhs < v_cp_rhs THEN\n          v_uneven_side := ''initiator'';\n        ELSIF v_cp_rhs < v_init_lhs THEN\n          v_uneven_side := ''counterparty'';\n        ELSE\n          v_uneven_side := ''both'';\n        END IF;\n      END IF;';
  old_set text := '    uneven_trade = v_uneven,';
  new_set text := E'    uneven_trade = v_uneven,\n    uneven_side = v_uneven_side,';
BEGIN
  src := replace(pg_get_functiondef('app.update_trade_session_offer(uuid,bigint,numeric,jsonb)'::regprocedure), chr(13), '');
  IF position('v_uneven_side' in src) = 0 THEN
    IF position(old_decl in src) = 0 OR position(old_calc in src) = 0 OR position(old_set in src) = 0 THEN
      RAISE EXCEPTION 'expected uneven_trade snippet in app.update_trade_session_offer';
    END IF;
    src := replace(src, old_decl, new_decl);
    src := replace(src, old_calc, new_calc);
    src := replace(src, old_set, new_set);
    EXECUTE src;
  END IF;
END $$;
