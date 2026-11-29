-- Blind Collection Play Limited draft pods during registration and drafting
-- to prevent Discord/queue-sync pod collusion, while preserving open friend
-- lobby visibility in Open Play and post-draft roster visibility once picks lock.
-- Also enforces a pre-start withdrawal cooldown on Collection Play Limited pods.
BEGIN;

ALTER TABLE app.limited_enrollment
  ADD COLUMN IF NOT EXISTS dropped_at timestamptz,
  ADD CONSTRAINT limited_enrollment_dropped_at_consistent
    CHECK (dropped OR dropped_at IS NULL);

CREATE INDEX IF NOT EXISTS limited_enrollment_account_dropped_idx
  ON app.limited_enrollment (account_id, dropped_at DESC)
  WHERE dropped AND dropped_at IS NOT NULL;

-- Tighten direct SELECT RLS on app.limited_enrollment:
-- - An account can always read its own enrollment row.
-- - Other participants' rows are directly readable ONLY for Open Play pods
--   OR for Collection Play pods AFTER drafting locks (deckbuilding/playing/completed).
--   Collection Play pods in registering, drafting, or canceled states NEVER leak
--   other seats' account_id or enrollment timestamps through direct PostgREST reads.
DROP POLICY IF EXISTS participant_limited_enrollment_read ON app.limited_enrollment;
CREATE POLICY participant_limited_enrollment_read ON app.limited_enrollment
  FOR SELECT TO authenticated
  USING (
    account_id = (SELECT app.current_account_id())
    OR (
      app.is_limited_event_participant(event_id)
      AND EXISTS (
        SELECT 1 FROM app.limited_event ev
        WHERE ev.id = limited_enrollment.event_id
          AND (
            ev.play_mode = 'open'
            OR ev.state IN ('deckbuilding', 'playing', 'completed')
          )
      )
    )
  );

-- Anonymized roster reader for Limited pods.
-- In Collection Play pods during registering, drafting, or canceled states,
-- other seats are projected strictly as anonymous Seat 1..N entries with
-- accountId, enrollmentId, and enrolledAt nulled out.
CREATE OR REPLACE FUNCTION app.read_limited_pod_roster(p_event uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.limited_event;
  is_participant boolean := false;
  pod_blinded boolean := false;
  seats jsonb;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.limited_event WHERE id = p_event;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'limited event not found'));
  END IF;

  is_participant := app.is_limited_event_participant(p_event);
  IF ev.play_mode = 'collection'
     AND NOT is_participant
     AND ev.state NOT IN ('registering', 'completed') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'limited pod roster unavailable'));
  END IF;

  pod_blinded := (
    ev.play_mode = 'collection'
    AND ev.state IN ('registering', 'drafting', 'canceled')
  );

  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'seatIndex', e.seat_index,
      'seatLabel', 'Seat ' || (e.seat_index + 1)::text,
      'controllerKind', e.controller_kind,
      'teamIndex', e.team_index,
      'isSelf', (e.account_id IS NOT DISTINCT FROM actor),
      'enrollmentId', CASE
        WHEN NOT pod_blinded OR e.account_id IS NOT DISTINCT FROM actor THEN e.id
        ELSE NULL
      END,
      'accountId', CASE
        WHEN NOT pod_blinded OR e.account_id IS NOT DISTINCT FROM actor THEN e.account_id
        ELSE NULL
      END,
      'wins', e.wins,
      'losses', e.losses,
      'draws', e.draws,
      'matchesCompleted', e.matches_completed,
      'dropped', e.dropped,
      'enrolledAt', CASE
        WHEN NOT pod_blinded OR e.account_id IS NOT DISTINCT FROM actor
          THEN to_char(e.enrolled_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
        ELSE NULL
      END
    ) ORDER BY e.seat_index
  ), '[]'::jsonb)
  INTO seats
  FROM app.limited_enrollment e
  WHERE e.event_id = p_event
    AND NOT e.dropped;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', ev.id,
      'playMode', ev.play_mode,
      'state', ev.state,
      'podBlinded', pod_blinded,
      'maxSeats', ev.max_seats,
      'seats', seats
    )
  );
END $$;

-- Enforce a 5-minute cooldown after 2+ voluntary pre-start withdrawals from
-- Collection Play Limited pods within a 15-minute window (queue-sync dodge guard).
-- System-canceled pods never count toward the dodge cooldown.
CREATE OR REPLACE FUNCTION app.enroll_limited_event(p_actor uuid, p_event uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  ev app.limited_event;
  next_seat smallint;
  enrollment_id uuid := gen_random_uuid();
  owner uuid;
  coin uuid;
  pack_asset uuid;
  coin_inv uuid;
  pack_inv uuid;
  required_bundle jsonb := '[]'::jsonb;
  inv_ids uuid[] := '{}'::uuid[];
  operation uuid;
  hold uuid;
  recent_drops integer := 0;
  latest_drop timestamptz;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'limited_enroll', p_event::text, '{}'::jsonb);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  SELECT * INTO ev FROM app.limited_event WHERE id = p_event FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited event not open for registration'));
  END IF;
  IF ev.economy_mode NOT IN ('open_free', 'new_player_phantom_draft') AND app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'collection prize limited pods unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF ev.play_mode = 'collection' THEN
    SELECT count(*), max(e.dropped_at)
    INTO recent_drops, latest_drop
    FROM app.limited_enrollment e
    JOIN app.limited_event prior_ev ON prior_ev.id = e.event_id
    WHERE e.account_id = p_actor
      AND e.dropped
      AND e.dropped_at IS NOT NULL
      AND e.dropped_at >= clock_timestamp() - interval '15 minutes'
      AND prior_ev.play_mode = 'collection'
      AND prior_ev.state <> 'canceled';
    IF recent_drops >= 2 AND latest_drop > clock_timestamp() - interval '5 minutes' THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object('cooldown', 'too many recent limited pod withdrawals; wait 5 minutes before joining another collection limited pod')
      );
    END IF;
  END IF;
  IF EXISTS (SELECT 1 FROM app.limited_enrollment WHERE event_id = p_event AND account_id = p_actor AND NOT dropped) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'already enrolled in this event'));
  END IF;

  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.max_seats - 1) gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.limited_enrollment e
    WHERE e.event_id = p_event AND e.seat_index = gs AND NOT e.dropped
  )
  ORDER BY gs
  LIMIT 1;
  IF next_seat IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited pod is full'));
  END IF;

  IF ev.entry_coins > 0 OR ev.entry_pack_count > 0 THEN
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    IF ev.entry_coins > 0 THEN
      SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
      coin_inv := app.ensure_inventory(owner, coin);
      inv_ids := array_append(inv_ids, coin_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', ev.entry_coins::text));
    END IF;
    IF ev.entry_pack_count > 0 THEN
      SELECT id INTO pack_asset FROM app.asset_definition WHERE kind = 'pack' AND recipe_id = ev.pack_recipe_id;
      IF pack_asset IS NULL THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('packs', 'keeper event pack definition unavailable'));
      END IF;
      pack_inv := app.ensure_inventory(owner, pack_asset);
      inv_ids := array_append(inv_ids, pack_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', pack_asset, 'quantity', ev.entry_pack_count::text));
    END IF;

    PERFORM id FROM app.inventory_asset WHERE id = ANY(inv_ids) ORDER BY id FOR NO KEY UPDATE;
    IF NOT app.bundle_available(owner, required_bundle) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available coins or owned packs for limited entry'));
    END IF;

    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry', enrollment_id::text, 'limited_enroll', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (owner, 'event_entry', enrollment_id::text, 'held', operation) RETURNING id INTO hold;
    IF ev.entry_coins > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, ev.entry_coins);
    END IF;
    IF ev.entry_pack_count > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, pack_inv, ev.entry_pack_count);
    END IF;
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  END IF;

  INSERT INTO app.limited_enrollment(
    id, event_id, seat_index, account_id, controller_kind, team_index, entry_hold_id, entry_operation_id
  ) VALUES (
    enrollment_id, p_event, next_seat, p_actor, 'human',
    CASE WHEN ev.is_two_headed_giant THEN (next_seat / 2)::smallint ELSE NULL END,
    hold, operation
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', enrollment_id, 'seatIndex', next_seat));
END $$;

-- Record dropped_at on voluntary pre-start cancellation so dodge cooldowns work accurately.
CREATE OR REPLACE FUNCTION app.cancel_event_entry_hold(p_actor uuid, p_kind text, p_target uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  parent_id uuid;
  enr app.limited_enrollment;
  ev_state text;
  reg app.swiss_registration;
  t_state text;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'event_entry_cancel', p_target::text, jsonb_build_object('kind', p_kind));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state IN ('active', 'deletion_pending') FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  IF p_kind = 'limited_enrollment' THEN
    SELECT event_id INTO parent_id FROM app.limited_enrollment WHERE id = p_target AND account_id = p_actor;
    IF parent_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'unavailable'));
    END IF;
    SELECT state INTO STRICT ev_state FROM app.limited_event WHERE id = parent_id FOR SHARE;
    SELECT * INTO enr FROM app.limited_enrollment WHERE id = p_target AND event_id = parent_id AND account_id = p_actor FOR UPDATE;
    IF NOT FOUND OR enr.dropped THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'unavailable'));
    END IF;
    IF ev_state NOT IN ('registering', 'canceled') THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'cannot cancel entry hold after limited event has started'));
    END IF;
    IF enr.entry_hold_id IS NOT NULL THEN
      UPDATE app.asset_hold SET state = 'released' WHERE id = enr.entry_hold_id AND state = 'held';
    END IF;
    UPDATE app.limited_enrollment
      SET dropped = true,
          dropped_at = clock_timestamp()
      WHERE id = enr.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', enr.id));
  ELSIF p_kind = 'swiss_registration' THEN
    SELECT tournament_id INTO parent_id FROM app.swiss_registration WHERE id = p_target AND account_id = p_actor;
    IF parent_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'unavailable'));
    END IF;
    SELECT state INTO STRICT t_state FROM app.swiss_tournament WHERE id = parent_id FOR SHARE;
    SELECT * INTO reg FROM app.swiss_registration WHERE id = p_target AND tournament_id = parent_id AND account_id = p_actor FOR UPDATE;
    IF NOT FOUND OR reg.dropped THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'unavailable'));
    END IF;
    IF t_state NOT IN ('registering', 'canceled') THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'cannot cancel entry hold after tournament has started'));
    END IF;
    IF reg.entry_hold_id IS NOT NULL THEN
      UPDATE app.asset_hold SET state = 'released' WHERE id = reg.entry_hold_id AND state = 'held';
    END IF;
    UPDATE app.swiss_registration SET dropped = true WHERE id = reg.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', reg.id));
  END IF;
  RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('kind', 'unsupported event entry kind'));
END $$;

REVOKE ALL ON FUNCTION app.read_limited_pod_roster(uuid),
  app.enroll_limited_event(uuid, uuid, uuid),
  app.cancel_event_entry_hold(uuid, text, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_limited_pod_roster(uuid) TO authenticated;
GRANT EXECUTE ON FUNCTION app.enroll_limited_event(uuid, uuid, uuid),
  app.cancel_event_entry_hold(uuid, text, uuid, uuid) TO service_role;

COMMIT;
