BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE FUNCTION app.read_native_ai_binding_work(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE rows jsonb;
BEGIN
 IF p_after = '00000000-0000-0000-0000-000000000000'::uuid
    OR p_limit IS NULL
    OR p_limit NOT BETWEEN 1 AND 100 THEN
  RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native binding page';
 END IF;

 WITH live AS MATERIALIZED (
  SELECT r.id, r.configuration_id FROM app.room r
  WHERE r.state <> 'closed' AND NOT EXISTS (
    SELECT FROM app.match m WHERE m.room_id = r.id AND m.state IN ('completed','no_contest')
  )
 ), running AS MATERIALIZED (
   SELECT b.id, CASE WHEN b.provider_runner_ref IS NULL THEN b.provider_start_receipt_id END AS start_id
   FROM live r
   JOIN app.room_slot s ON s.room_id = r.id AND s.retired_at IS NULL
   JOIN app.ai_runner_binding b ON b.room_slot_id = s.id
   JOIN app.account a ON a.id = s.sponsor_id
   WHERE (p_after IS NULL OR b.id > p_after)
     AND b.bootstrap_receipt_id IS NOT NULL AND b.desired_state = 'running'
     AND (a.state = 'active' OR (a.state = 'deletion_pending' AND EXISTS (
       SELECT FROM app.match_seat seat JOIN app.match m ON m.id = seat.match_id
       WHERE seat.id = b.match_seat_id AND seat.sponsor_id = a.id
         AND m.accepted_release_id IS NOT NULL AND m.state IN ('ready','active','between_games')
         AND m.started_at <= a.deletion_requested_at
     )))
     -- one_desired_room_runner makes b the only possible ready binding.
     -- A missing or NULL proof must still produce work.
     AND NOT EXISTS (
       SELECT FROM app.controller_grant g JOIN app.command_receipt cr
         ON cr.controller_grant_id = g.id AND cr.principal_key = 'controller:' || g.id::text
       WHERE s.controller_kind = 'ai' AND s.ready AND b.observed_state = 'ready'
         AND b.provider_runner_ref IS NOT NULL AND b.ready_epoch = b.binding_epoch
         AND b.ready_deck_revision_id = s.deck_revision_id AND b.ready_configuration_id = r.configuration_id
         AND g.binding_id = b.id AND g.binding_epoch = b.binding_epoch AND g.state = 'active'
         AND g.match_seat_id IS NOT DISTINCT FROM b.match_seat_id
         AND (g.issue_receipt_id IS NULL OR g.delivery_state = 'delivered')
         AND cr.scope = 'ai_ready_v1' AND cr.target_ref = b.id::text AND cr.state = 'accepted'
         AND cr.response_payload->'data'->>'configurationId' = b.ready_configuration_id::text
         AND cr.response_payload->'data'->>'epoch' = b.binding_epoch::text
         AND cr.response_payload->'data'->>'revisionId' = b.ready_deck_revision_id::text
         AND cr.response_payload->'data'->>'qualificationRef' = b.ready_qualification_ref
         AND cr.response_payload->'data'->>'authenticationRef' = b.ready_authentication_ref
     )
   ORDER BY b.id LIMIT p_limit + 1
 ), starts AS MATERIALIZED (
   SELECT b.id, source.scope, source.normalized_source->>'previousStopId' AS previous_stop
   FROM running b JOIN app.command_receipt source ON source.id = b.start_id
   WHERE source.state = 'accepted' AND (
     (source.scope = 'ai_bootstrap_v1' AND source.normalized_source->>'startKey' = source.id::text)
     OR (source.scope = 'ai_rebind_v1' AND source.normalized_source->>'bindingId' = b.id::text)
   )
 ), pending AS MATERIALIZED (
   SELECT binding_id, stop_id::text AS stop_key FROM app.ai_pending_stop
   WHERE p_after IS NULL OR binding_id > p_after
 ), confirmed AS MATERIALIZED (
   -- Acknowledgements can precede the request. Probe only pending stops
   -- and the exact prior stop of a rebind, including already removed stops.
   SELECT p.binding_id, p.stop_key
   FROM (
     SELECT binding_id,stop_key FROM pending
     UNION
     SELECT id,previous_stop FROM starts WHERE scope = 'ai_rebind_v1'
   ) p
   WHERE EXISTS (
     SELECT FROM app.command_receipt stop JOIN app.command_receipt ack
       ON ack.normalized_source->>'stopId' = stop.id::text
      AND ack.normalized_source->>'epoch' = stop.normalized_source->>'epoch'
     WHERE stop.id::text = p.stop_key AND stop.scope = 'ai_stop_request_v1'
       AND ack.scope = 'ai_stop_ack_v1'
       AND stop.state = 'accepted' AND ack.state = 'accepted'
       AND stop.principal_key = 'ai-runtime' AND ack.principal_key = 'ai-runtime'
       AND stop.target_ref = p.binding_id::text AND ack.target_ref = p.binding_id::text
       AND stop.normalized_source->>'bindingId' = p.binding_id::text
       AND ack.normalized_source->>'bindingId' = p.binding_id::text
   )
 ), pending_stops AS MATERIALIZED (
   SELECT DISTINCT p.binding_id FROM pending p WHERE NOT EXISTS (
     SELECT FROM confirmed c WHERE c.binding_id = p.binding_id AND c.stop_key = p.stop_key
   )
 ), candidates AS MATERIALIZED (
   SELECT binding_id AS id FROM pending_stops
   UNION
   SELECT id FROM running
 )
 SELECT coalesce(jsonb_agg(body ORDER BY id), '[]') INTO rows
 FROM (
  SELECT b.id, jsonb_build_object(
   'id', b.id,
   'epoch', b.binding_epoch::text,
   'desiredState', b.desired_state,
   'observedState', b.observed_state,
   'aiTier', s.ai_tier,
   'roomId', s.room_id,
   'slotId', s.id,
   'matchSeatId', b.match_seat_id,
   'deckRevisionId', s.deck_revision_id,
   'configurationId', r.configuration_id,
   'formatId', r.format_id,
   'mode', r.mode,
   'startWork', CASE WHEN start.scope = 'ai_bootstrap_v1' OR EXISTS (
     SELECT FROM confirmed proof WHERE proof.binding_id = b.id AND proof.stop_key = start.previous_stop
   ) THEN jsonb_build_object('bindingId',b.id,'epoch',b.binding_epoch::text,
     'startId',b.provider_start_receipt_id,'startKey',b.provider_start_receipt_id::text,'seatId',b.match_seat_id) END,
   'hasPendingStops', b.id IN (SELECT binding_id FROM pending_stops),
   'grant', CASE WHEN g.id IS NOT NULL THEN jsonb_build_object(
     'id', g.id,
     'epoch', g.binding_epoch::text,
     'secretRef', g.grant_secret_ref,
     'deliveryRevision', g.delivery_revision::text,
     'deliveryState', g.delivery_state
   ) END
  ) body
  FROM candidates c
  JOIN app.ai_runner_binding b ON b.id = c.id
  JOIN app.room_slot s ON s.id = b.room_slot_id
  JOIN app.room r ON r.id = s.room_id
  JOIN app.account a ON a.id = s.sponsor_id
  LEFT JOIN starts start ON start.id = b.id
  LEFT JOIN app.controller_grant g ON g.binding_id = b.id AND g.binding_epoch = b.binding_epoch
    AND g.match_seat_id IS NOT DISTINCT FROM b.match_seat_id AND g.state = 'active'
  ORDER BY b.id
  LIMIT p_limit + 1
 ) selected;

 RETURN app.native_bounded_work_page(rows, p_limit);
END
$$;

CREATE OR REPLACE FUNCTION app.lock_prediction_market(p_market uuid, p_actor uuid)
 RETURNS app.prediction_market
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE before_revision numeric; market app.prediction_market;
BEGIN
 SELECT orders_revision INTO before_revision FROM app.prediction_market WHERE id=p_market;
 IF NOT FOUND THEN RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='prediction market unavailable'; END IF;
 -- All affected accounts precede the market/hold/inventory locks, including the
 -- scheduler path. A changed participant set retries instead of reversing locks.
 PERFORM a.id FROM app.account a JOIN (
   SELECT p_actor AS id
   UNION
   SELECT o.account_id FROM app.prediction_order o WHERE o.market_id=p_market
 ) participants ON participants.id=a.id
 ORDER BY a.id FOR NO KEY UPDATE OF a;
 SELECT * INTO STRICT market FROM app.prediction_market WHERE id=p_market FOR NO KEY UPDATE;
 IF market.orders_revision<>before_revision THEN RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='prediction participant snapshot changed'; END IF;
 RETURN market;
END $$;

CREATE OR REPLACE FUNCTION app.sweep_prediction_maintenance(p_limit integer DEFAULT 50)
 RETURNS integer
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path = ''
 SET DateStyle = 'ISO, YMD'
 SET lock_timeout = '10ms'
AS $$
DECLARE
  page jsonb;
  market_id uuid;
  needs_work boolean;
  -- The sampled policy observes 12:00-13:00 UTC. At 13:00 today
  -- becomes eligible. Until then the last completed window is yesterday.
  closed_through date := ((statement_timestamp() AT TIME ZONE 'UTC') - interval '13 hours')::date;
  cursor_id uuid := NULL;
  pages integer := 0;
  processed integer := 0;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN 0;
  END IF;

  LOOP
    page := app.read_prediction_maintenance_page(cursor_id, p_limit);
    IF page IS NULL OR jsonb_typeof(page->'items') <> 'array' THEN
      EXIT;
    END IF;
    FOR market_id, needs_work IN
      -- Check immutable observations before acquiring participant locks.
      -- A positive sample, missing extraction or terminal window still goes
      -- through the canonical verifier. Never infer a settlement here.
      WITH markets AS (
        SELECT m.*, (m.observation_starts_at AT TIME ZONE 'UTC')::date
          + CASE WHEN (m.observation_starts_at AT TIME ZONE 'UTC')::time > time '12:00' THEN 1 ELSE 0 END AS first_day,
          ((m.deadline AT TIME ZONE 'UTC') - interval '13 hours')::date AS last_day
        FROM jsonb_array_elements_text(page->'items') AS t(value)
        JOIN app.prediction_market m ON m.id = t.value::uuid
      )
      SELECT m.id, CASE
        WHEN m.state <> 'closed' OR closed_through >= m.last_day THEN true
        WHEN m.condition = 'at_deadline' OR closed_through < m.first_day THEN false
        WHEN m.last_day - m.first_day > 365 OR NOT app.price_decimal_valid(m.target_usd_decimal) THEN true
        ELSE EXISTS (
          SELECT FROM generate_series(0, closed_through - m.first_day) day_number
          WHERE NOT EXISTS (
            SELECT FROM app.price_observation o
            WHERE o.market_id = m.id AND o.scheduled_slot_ref = (m.first_day + day_number)::text
              AND CASE WHEN o.state <> 'valid' THEN true
                       WHEN app.price_decimal_valid(o.price_usd_decimal)
                         THEN o.price_usd_decimal::numeric < m.target_usd_decimal::numeric
                       ELSE false END
          )
        ) END
      FROM markets m ORDER BY m.id
    LOOP
      BEGIN
        IF needs_work THEN
          PERFORM app.maintain_prediction_market(market_id);
        END IF;
        processed := processed + 1;
      EXCEPTION WHEN lock_not_available THEN
        -- A busy writer wins. Retry the whole market on the next sweep.
        CONTINUE;
      WHEN OTHERS THEN
        RAISE WARNING 'prediction maintenance skipped market %: %', market_id, SQLERRM;
      END;
    END LOOP;
    pages := pages + 1;
    IF page->>'nextCursor' IS NULL OR pages >= 20 THEN
      EXIT;
    END IF;
    cursor_id := (page->>'nextCursor')::uuid;
  END LOOP;

  RETURN processed;
END $$;

CREATE OR REPLACE FUNCTION app.sweep_expired_supply_reservations()
 RETURNS integer
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE
  cutoff timestamptz := clock_timestamp();
  v_pool_id uuid;
  total_released integer := 0;
  row_cnt integer;
  actual_units bigint;
BEGIN
  -- Sweep only strictly expired rows per pool under FOR UPDATE (never touches non-expired rows).
  FOR v_pool_id IN
    SELECT DISTINCT pool_id
    FROM app.event_supply_reservation
    WHERE state = 'reserved'
      AND expires_at <= cutoff
    ORDER BY pool_id ASC
  LOOP
    PERFORM id FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE SKIP LOCKED;
    IF NOT FOUND THEN CONTINUE; END IF;

    WITH transitioned AS (
      UPDATE app.event_supply_reservation
      SET state = 'released'
      WHERE pool_id = v_pool_id
        AND state = 'reserved'
        AND expires_at <= clock_timestamp()
      RETURNING pack_equivalent_units
    )
    SELECT count(*)::integer, coalesce(sum(pack_equivalent_units), 0)::bigint
    INTO row_cnt, actual_units
    FROM transitioned;

    IF row_cnt > 0 THEN
      UPDATE app.set_supply_pool
      SET reserved_pack_units = reserved_pack_units - actual_units,
          updated_at = clock_timestamp()
      WHERE id = v_pool_id;
      total_released := total_released + row_cnt;
    END IF;
  END LOOP;

  RETURN total_released;
END $$;

CREATE OR REPLACE FUNCTION app.sweep_unified_event_lifecycle()
 RETURNS integer
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE
  cutoff timestamptz := clock_timestamp();
  v_event_id uuid;
  v_canceled integer := 0;
BEGIN
  FOR v_event_id IN
    SELECT id FROM app.event
    WHERE state = 'lobby'
      AND origin <> 'system_scheduled'
      AND lobby_expires_at IS NOT NULL
      AND lobby_expires_at <= cutoff
    ORDER BY lobby_expires_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    PERFORM app.release_event_supply_reservations(v_event_id, NULL);

    PERFORM i.id
    FROM app.inventory_asset i
    WHERE EXISTS (
      SELECT 1 FROM app.hold_line hl
      WHERE hl.inventory_asset_id = i.id
        AND hl.hold_id IN (
          SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
          UNION
          SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
          UNION
          SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
        )
    )
    ORDER BY i.id FOR UPDATE;

    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
        UNION
        SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
      );

    UPDATE app.event_prize_slot
    SET disposition = 'released',
        resolved_at = clock_timestamp()
    WHERE event_id = v_event_id AND disposition = 'pending';

    UPDATE app.event_participant
    SET active_commitment = false
    WHERE event_id = v_event_id AND active_commitment;

    UPDATE app.event
    SET state = 'canceled',
        completed_at = clock_timestamp()
    WHERE id = v_event_id;

    v_canceled := v_canceled + 1;
  END LOOP;

  RETURN v_canceled;
END $$;

CREATE OR REPLACE FUNCTION app.read_provider_evidence_work(p_provider text, p_after uuid, p_limit integer, p_bucket text)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE result jsonb;
BEGIN
 IF p_provider IS NULL OR p_provider NOT IN ('stripe','patreon') OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
 OR p_bucket IS NULL OR p_bucket !~ '^[A-Za-z0-9_-]{1,100}$' THEN
  RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid evidence work page'; END IF;
 -- The loose index bound allows timezone offset changes. Keep the
 -- exact calendar-day retention test, including across DST boundaries.
 IF pg_catalog.to_regclass('storage.objects') IS NOT NULL THEN
  -- A late upload can recreate an expired object after deletion acknowledgment.
  -- Metadata is read-only here; deletion and positive absence use Storage's API.
  EXECUTE $query$
    SELECT coalesce(jsonb_agg(id ORDER BY id), '[]') FROM (
      (SELECT e.id FROM app.provider_event e
       WHERE e.provider = $4 AND e.capture->>'kind' = 'webhook' AND e.raw_deleted_at IS NULL
         AND app.provider_evidence_matches(e.provider, e.capture, e.event_type)
         AND e.received_at <= statement_timestamp() - interval '28 days'
         AND e.received_at + interval '30 days' <= statement_timestamp() AND ($1 IS NULL OR e.id > $1)
       ORDER BY e.id LIMIT $2)
      UNION ALL
      (SELECT DISTINCT e.id FROM storage.objects o
       JOIN app.provider_event e ON e.provider = $4 AND md5(e.payload_ref) = md5(o.name) AND e.payload_ref = o.name
       WHERE o.bucket_id = $3 AND e.capture->>'kind' = 'webhook' AND e.raw_deleted_at IS NOT NULL
         AND app.provider_evidence_matches(e.provider, e.capture, e.event_type)
         AND e.received_at + interval '30 days' <= statement_timestamp() AND ($1 IS NULL OR e.id > $1)
       ORDER BY e.id LIMIT $2)
      ORDER BY id LIMIT $2
    ) page
  $query$ INTO result USING p_after, p_limit, p_bucket, p_provider;
 ELSE
  SELECT coalesce(jsonb_agg(id ORDER BY id),'[]') INTO result FROM
   (SELECT id FROM app.provider_event WHERE provider=p_provider AND capture->>'kind'='webhook'
    AND app.provider_evidence_matches(provider,capture,event_type)
    AND received_at <= statement_timestamp() - interval '28 days'
    AND received_at+interval '30 days'<=statement_timestamp() AND raw_deleted_at IS NULL
    AND (p_after IS NULL OR id>p_after) ORDER BY id LIMIT p_limit) page;
 END IF;
 RETURN result;
END $$;

COMMIT;
