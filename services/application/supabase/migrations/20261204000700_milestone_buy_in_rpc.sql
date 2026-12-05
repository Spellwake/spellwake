-- Authoritative coin buy-in debit for starting a League Milestone questline.
-- Validates the milestone catalog ID and canonical buy-in price server-side,
-- checks available (unheld) coin balance, debits coins atomically through the
-- immutable ledger, and guarantees idempotency via app.command_receipt.

CREATE OR REPLACE FUNCTION app.start_milestone_questline(
  p_actor uuid,
  p_milestone_id text,
  p_request uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  buy_in numeric;
  actor_owner uuid;
  coin_def uuid;
  coin_inv uuid;
  available_coins numeric := 0;
  op_id uuid;
BEGIN
  IF p_actor IS NULL OR p_request IS NULL OR p_milestone_id IS NULL OR length(trim(p_milestone_id)) = 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('milestone', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'milestone_start',
    p_milestone_id,
    jsonb_build_object('milestoneId', p_milestone_id)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  buy_in := CASE p_milestone_id
    WHEN 'green-mastery' THEN 600
    WHEN 'black-mastery' THEN 600
    WHEN 'stack-and-tempo' THEN 550
    WHEN 'alt-win-cons' THEN 750
    WHEN 'artifact-mastery' THEN 600
    WHEN 'planeswalker-oath' THEN 550
    WHEN 'draft-specialist' THEN 750
    WHEN 'red-fury' THEN 500
    WHEN 'white-legion' THEN 500
    ELSE NULL
  END;

  IF buy_in IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('milestone', 'unknown'));
  END IF;

  SELECT id INTO actor_owner FROM app.asset_owner WHERE account_id = p_actor;
  IF actor_owner IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
  END IF;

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

  IF available_coins < buy_in THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'insufficient'));
  END IF;

  INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('milestone_buy_in', p_request::text, 'milestone_buy_in', p_actor, clock_timestamp(), 'pending')
  RETURNING id INTO op_id;

  INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (op_id, coin_inv, 'debit', buy_in, 'milestone_buy_in', p_milestone_id);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = op_id;
  UPDATE app.command_receipt SET operation_id = op_id WHERE id = receipt.id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'operationId', op_id::text,
      'milestoneId', p_milestone_id,
      'chargedCoins', buy_in::text,
      'remainingAvailableCoins', (available_coins - buy_in)::text
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.start_milestone_questline(uuid, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.start_milestone_questline(uuid, text, uuid) TO service_role;
