-- Stage 1 P0 scalability migration:
-- 1. Add missing hot-path indexes for inventory holds, match seats, game
--    participation, social graph, notifications, card legality, and announcements.
-- 2. Strip read-path global write sweeps out of app.read_event_participant_handles
--    and app.read_collection_event_calendar so GET reads stay pure STABLE and
--    cannot cause lock-storm cascades or starve background lifecycle sweeps.
-- 3. Harden app.sweep_collection_event_lifecycle with SKIP LOCKED on Stage 0 and
--    per-occurrence exception isolation + stale-deadline cancellation fallback in
--    Stage 2 so one failing occurrence cannot freeze other scheduled events.
-- 4. Eliminate redundant double-check_auth_receipt_shape re-queries/hashes on hot
--    auth reads in app.read_auth_session_authority (guard_auth_receipt enforces
--    receipt shape on every write) and drop the duplicate authority call in
--    app.read_native_human_access.
-- 5. Remove FOR NO KEY UPDATE row locking from read-only pack quoting via
--    app.quote_packs_readonly and convert hot SECURITY INVOKER user page readers
--    (read_my_inventory_page, read_my_notifications) to SECURITY DEFINER with
--    explicit actor filters and indexed joins.
-- 6. Replace m.id::text casts in social unread queries with indexed UUID lookups
--    and split OR/IN predicates in social_thread_candidates for index usage.

BEGIN;

-- =========================================================================
-- 1. Missing hot-path indexes
-- =========================================================================
CREATE INDEX IF NOT EXISTS hold_line_inventory_asset_idx
  ON app.hold_line (inventory_asset_id, hold_id) INCLUDE (quantity);

CREATE INDEX IF NOT EXISTS asset_hold_owner_held_idx
  ON app.asset_hold (owner_id, id) WHERE state = 'held';

CREATE INDEX IF NOT EXISTS inventory_asset_owner_pos_id_idx
  ON app.inventory_asset (owner_id, id) WHERE owned_quantity > 0;

CREATE INDEX IF NOT EXISTS match_seat_account_human_idx
  ON app.match_seat (account_id, match_id)
  WHERE controller_kind = 'human' AND account_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS game_participation_account_recent_idx
  ON app.game_participation (account_id, completed_at DESC, game_id)
  WHERE real_game;

CREATE INDEX IF NOT EXISTS friendship_high_state_idx
  ON app.friendship (account_high_id, state, account_low_id);

CREATE INDEX IF NOT EXISTS conversation_dm_high_idx
  ON app.conversation (dm_high_account_id, dm_low_account_id)
  WHERE kind = 'dm';

CREATE INDEX IF NOT EXISTS conversation_member_account_idx
  ON app.conversation_member (account_id, conversation_id);

CREATE INDEX IF NOT EXISTS account_username_trgm_active_idx
  ON app.account USING gin (lower(username) extensions.gin_trgm_ops)
  WHERE state = 'active';

CREATE INDEX IF NOT EXISTS notification_recipient_id_idx
  ON app.notification (recipient_id, id);

CREATE INDEX IF NOT EXISTS notification_recipient_unread_idx
  ON app.notification (recipient_id)
  WHERE read_at IS NULL;

CREATE INDEX IF NOT EXISTS card_legality_def_rev_idx
  ON app.card_legality (definition_id, legality_revision_id)
  INCLUDE (format_id, status);

CREATE INDEX IF NOT EXISTS system_announcement_publish_idx
  ON app.system_announcement (publish_at DESC, id DESC);

-- =========================================================================
-- 2. Strip read-path global write sweeps from lobby & calendar reads
-- =========================================================================
DO $patch_handles$
DECLARE
  src text := replace(pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure), chr(13), '');
  sweep_pos integer;
  if_pos integer;
  endif_pos integer;
BEGIN
  sweep_pos := position('PERFORM app.sweep_collection_event_lifecycle(0);' IN src);
  IF sweep_pos > 0 THEN
    if_pos := position('  IF ev.origin = ''system_scheduled'' AND ev.state = ''lobby''' IN src);
    endif_pos := position('  END IF;' IN substring(src FROM sweep_pos));
    IF if_pos = 0 OR endif_pos = 0 OR if_pos > sweep_pos THEN
      RAISE EXCEPTION 'Unexpected sweep block layout in app.read_event_participant_handles(uuid)';
    END IF;
    src := left(src, if_pos - 1) || substring(src FROM sweep_pos + endif_pos + length('  END IF;'));
    src := replace(src, 'VOLATILE SECURITY DEFINER', 'STABLE SECURITY DEFINER');
    EXECUTE src;
  END IF;
END $patch_handles$;

DO $patch_calendar$
DECLARE
  src text := replace(pg_get_functiondef('app.read_collection_event_calendar(timestamptz,timestamptz)'::regprocedure), chr(13), '');
  mat_pos integer;
  select_pos integer;
BEGIN
  mat_pos := position('  IF NOT EXISTS (' IN src);
  select_pos := position('  SELECT coalesce(jsonb_agg(jsonb_build_object(' IN src);
  IF mat_pos > 0 AND select_pos > mat_pos THEN
    src := left(src, mat_pos - 1) || substring(src FROM select_pos);
  END IF;
  src := replace(src, 'LANGUAGE plpgsql' || chr(10) || ' SECURITY DEFINER', 'LANGUAGE plpgsql' || chr(10) || ' STABLE SECURITY DEFINER');
  src := replace(src, 'VOLATILE SECURITY DEFINER', 'STABLE SECURITY DEFINER');
  EXECUTE src;
END $patch_calendar$;

-- =========================================================================
-- 3. Harden app.sweep_collection_event_lifecycle against lock storms and
--    poison-pill scheduled occurrences stuck at 00:00
-- =========================================================================
DO $patch_sweep$
DECLARE
  src text := replace(pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure), chr(13), '');
  stage0_old text := $s0old$    UPDATE app.collection_scheduled_occurrence
    SET state = 'canceled',
        canceled_zero_humans = true
    WHERE state = 'scheduled'
      AND starts_at + interval '30 minutes' <= now_ts;$s0old$;
  stage0_new text := $s0new$    UPDATE app.collection_scheduled_occurrence
    SET state = 'canceled',
        canceled_zero_humans = true
    WHERE id IN (
      SELECT id
      FROM app.collection_scheduled_occurrence
      WHERE state = 'scheduled'
        AND starts_at + interval '30 minutes' <= now_ts
      FOR UPDATE SKIP LOCKED
    );$s0new$;
  stage2_anchor text := $s2a$    unified_count := 0;
    ready_human_count := 0;
    kicked_unready := 0;
    ai_filled := 0;
    unified_state := NULL;$s2a$;
  stage3_marker text := '  -- Stage 3: Advance running Swiss rounds & sync completed/canceled events';
  stage2_start integer;
  stage3_pos integer;
  loop_end_pos integer;
  before_stage3 text;
BEGIN
  IF position(stage0_old IN src) > 0 THEN
    src := replace(src, stage0_old, stage0_new);
  END IF;

  stage2_start := position(stage2_anchor IN src);
  stage3_pos := position(stage3_marker IN src);
  IF stage2_start > 0 AND stage3_pos > stage2_start AND position('scheduled occurrence Stage 2 failed' IN src) = 0 THEN
    before_stage3 := left(src, stage3_pos - 1);
    loop_end_pos := length(before_stage3) - position(reverse('  END LOOP;') IN reverse(before_stage3)) - length('  END LOOP;') + 2;
    IF loop_end_pos > stage2_start THEN
      src :=
        left(src, stage2_start - 1)
        || E'    BEGIN\n'
        || substring(src FROM stage2_start FOR loop_end_pos - stage2_start)
        || $exc$    EXCEPTION WHEN OTHERS THEN
      RAISE WARNING 'scheduled occurrence Stage 2 failed for % (%): %', occ.id, SQLSTATE, SQLERRM;
      IF lead_mins = 0 AND occ.starts_at + interval '35 minutes' <= now_ts THEN
        BEGIN
          IF occ.unified_event_id IS NOT NULL THEN
            UPDATE app.asset_hold h
            SET state = 'released'
            FROM app.event_participant ep
            WHERE ep.event_id = occ.unified_event_id
              AND h.id = ep.entry_hold_id
              AND h.state = 'held';

            UPDATE app.event_participant
            SET active_commitment = false
            WHERE event_id = occ.unified_event_id
              AND active_commitment;

            UPDATE app.event
            SET state = 'canceled'
            WHERE id = occ.unified_event_id
              AND state = 'lobby';
          END IF;

          UPDATE app.collection_scheduled_occurrence
          SET state = 'canceled',
              canceled_zero_humans = false
          WHERE id = occ.id
            AND state = 'open';
          canceled_count := canceled_count + 1;
        EXCEPTION WHEN OTHERS THEN
          RAISE WARNING 'scheduled occurrence fallback cancel failed for % (%): %', occ.id, SQLSTATE, SQLERRM;
        END;
      END IF;
    END;
$exc$
        || substring(src FROM loop_end_pos);
    END IF;
  END IF;

  EXECUTE src;
END $patch_sweep$;

-- =========================================================================
-- 4. Collapse hot-path auth receipt verification & remove duplicate check
--    in app.read_native_human_access
-- =========================================================================
CREATE OR REPLACE FUNCTION app.read_auth_session_authority(p_subject uuid, p_session uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  principal text;
  session_hash text;
  retired boolean := false;
  binding_id uuid;
  binding_method text;
  grant_id uuid;
  grant_target text;
  initial_class text;
BEGIN
  IF p_subject IS NULL OR p_session IS NULL THEN
    RETURN NULL;
  END IF;

  principal := 'auth:' || app.auth_uuid_hash(p_subject);
  session_hash := app.auth_uuid_hash(p_session);

  -- Single indexed lookup across retirement, binding, and session grant receipts.
  -- Receipt shape and binding invariants are enforced on every write by
  -- app.guard_auth_receipt() and auth_receipt_commit.
  SELECT
    coalesce(bool_or(scope = 'auth_retirement_v1' AND request_ref = 'primary'), false),
    (array_agg(id) FILTER (WHERE scope = 'auth_binding_v1' AND request_ref = 'primary' AND state = 'accepted'))[1],
    (array_agg((result_ref::jsonb)->>'method') FILTER (WHERE scope = 'auth_binding_v1' AND request_ref = 'primary' AND state = 'accepted'))[1],
    (array_agg(id) FILTER (WHERE scope = 'auth_session_v1' AND request_ref = session_hash AND state = 'accepted'))[1],
    (array_agg(target_ref) FILTER (WHERE scope = 'auth_session_v1' AND request_ref = session_hash AND state = 'accepted'))[1],
    (array_agg((result_ref::jsonb)->>'initialClass') FILTER (WHERE scope = 'auth_session_v1' AND request_ref = session_hash AND state = 'accepted'))[1]
  INTO retired, binding_id, binding_method, grant_id, grant_target, initial_class
  FROM app.command_receipt
  WHERE principal_key = principal
    AND scope IN ('auth_retirement_v1', 'auth_binding_v1', 'auth_session_v1')
    AND request_ref IN ('primary', session_hash);

  IF retired
     OR binding_id IS NULL
     OR binding_method IS NULL
     OR grant_id IS NULL
     OR initial_class IS NULL
     OR grant_target IS DISTINCT FROM binding_id::text THEN
    RETURN NULL;
  END IF;

  IF NOT app.auth_session_is_live(p_subject, p_session, initial_class) THEN
    RETURN NULL;
  END IF;

  RETURN jsonb_build_object(
    'version', 1,
    'method', binding_method,
    'bindingId', binding_id::text,
    'sessionGrantId', grant_id::text
  );
END $$;

REVOKE ALL ON FUNCTION app.read_auth_session_authority(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_native_human_access(
  p_subject uuid,
  p_session uuid,
  p_game uuid,
  p_context uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  authority jsonb;
  player app.account;
  seat_id uuid;
  actor jsonb;
  unauthorized constant jsonb := '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
  unavailable constant jsonb := '{"status":"fail","data":{"game":"unavailable"}}'::jsonb;
BEGIN
  authority := app.read_auth_session_authority(p_subject, p_session);
  IF authority IS NULL THEN
    RETURN unauthorized;
  END IF;
  SELECT * INTO player
  FROM app.account
  WHERE auth_subject = p_subject
    AND state IN ('active', 'deletion_pending');
  IF player.id IS NULL OR player.sign_in_method IS DISTINCT FROM authority->>'method' THEN
    RETURN unauthorized;
  END IF;
  SELECT seat.id INTO seat_id
  FROM app.match_seat seat
  JOIN app.game game_row ON game_row.match_id = seat.match_id
  WHERE game_row.id = p_game
    AND seat.controller_kind = 'human'
    AND seat.account_id = player.id;
  IF seat_id IS NULL THEN
    RETURN unavailable;
  END IF;
  actor := jsonb_build_object(
    'seatId', seat_id,
    'kind', 'human',
    'accountId', player.id,
    'grantId', NULL,
    'bindingId', NULL,
    'bindingEpoch', NULL
  );
  RETURN app.read_native_actor_source(actor, p_game, p_context);
END $$;

REVOKE ALL ON FUNCTION app.read_native_human_access(uuid, uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_native_human_access(uuid, uuid, uuid, uuid) TO service_role;

-- =========================================================================
-- 5. Lock-free read-only pack quoting + SECURITY DEFINER hot user readers
-- =========================================================================
CREATE OR REPLACE FUNCTION app.quote_packs_readonly(p_recipe uuid, p_quantity integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  recipe app.booster_recipe;
  product app.booster_product;
  policy app.supply_pricing_policy;
  remaining numeric;
  total numeric := 0;
  price numeric;
  index integer;
BEGIN
  IF p_quantity IS NULL OR p_quantity NOT BETWEEN 1 AND 1000 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack quantity must be between 1 and 1000';
  END IF;
  SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = p_recipe;
  IF recipe.qualified_at IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'recipe not qualified';
  END IF;
  SELECT * INTO STRICT product FROM app.booster_product WHERE id = recipe.product_id;
  IF product.current_pricing_policy_id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'product has no published pricing basis';
  END IF;
  SELECT * INTO STRICT policy FROM app.supply_pricing_policy WHERE id = product.current_pricing_policy_id;
  SELECT coalesce(sum(remaining_quantity), 0) INTO remaining
  FROM app.supply_stock
  WHERE pricing_policy_id = policy.id;
  price := app.window_unit_price(policy, remaining);
  IF remaining >= p_quantity THEN
    FOR index IN 0..p_quantity - 1 LOOP
      total := total + app.window_unit_price(policy, remaining - index);
    END LOOP;
  ELSE
    total := NULL;
  END IF;
  IF total >= power(10::numeric, 78) THEN
    RAISE EXCEPTION USING ERRCODE = '22003', MESSAGE = 'purchase total exceeds application amount precision';
  END IF;
  RETURN jsonb_build_object(
    'recipeId', recipe.id,
    'productId', product.id,
    'policyId', policy.id,
    'revision', product.pricing_revision::text,
    'remaining', remaining::text,
    'unitPrice', price::text,
    'quantity', p_quantity::text,
    'total', total::text,
    'purpose', CASE WHEN total IS NULL THEN 'valuation_only' ELSE 'purchase' END
  );
END $$;

REVOKE ALL ON FUNCTION app.quote_packs_readonly(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.quote_packs_readonly(uuid, integer) TO service_role;

CREATE OR REPLACE FUNCTION app.read_my_pack_quote(p_recipe uuid, p_quantity integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  quote jsonb;
BEGIN
  IF p_quantity IS NULL OR p_quantity NOT BETWEEN 1 AND 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('quantity', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF NOT EXISTS (
    SELECT 1
    FROM app.booster_recipe r
    JOIN app.booster_product p ON p.id = r.product_id
    WHERE r.id = p_recipe
      AND r.qualified_at IS NOT NULL
      AND r.opening_qualified_at IS NOT NULL
      AND p.current_pricing_policy_id IS NOT NULL
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('product', 'unavailable'));
  END IF;
  quote := app.quote_packs_readonly(p_recipe, p_quantity);
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('accountId', actor, 'quote', quote));
END $$;

REVOKE ALL ON FUNCTION app.read_my_pack_quote(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_pack_quote(uuid, integer) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_inventory_page(p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  result jsonb;
  actor uuid;
  session_state jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('limit', 'must_be_between_1_and_100'));
  END IF;
  actor := app.current_account_id();
  IF actor IS NULL THEN
    session_state := app.read_current_session();
    IF session_state->>'status' = 'fail' THEN RETURN session_state; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  WITH paged AS (
    SELECT
      i.id,
      i.asset_definition_id,
      i.revision,
      i.owned_quantity
    FROM app.asset_owner o
    JOIN app.inventory_asset i ON i.owner_id = o.id
    WHERE o.account_id = actor
      AND i.owned_quantity > 0
      AND (p_after IS NULL OR i.id > p_after)
    ORDER BY i.id
    LIMIT p_limit
  )
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'id', p.id,
      'assetId', d.id,
      'revision', p.revision::text,
      'owned', p.owned_quantity::text,
      'held', coalesce(h.held_qty, 0)::text,
      'available', (p.owned_quantity - coalesce(h.held_qty, 0))::text,
      'asset', CASE d.kind
        WHEN 'coin' THEN jsonb_build_object('kind', 'coin', 'currencyKey', d.currency_key)
        WHEN 'card' THEN jsonb_build_object('kind', 'card', 'printingId', d.printing_id)
        WHEN 'pack' THEN jsonb_build_object('kind', 'pack', 'recipeId', d.recipe_id)
        WHEN 'sealed_product' THEN jsonb_build_object(
          'kind', 'sealed_product',
          'sealedProductId', d.sealed_product_id,
          'title', sp.title,
          'setCode', sp.set_code,
          'productLine', sp.product_line,
          'physicalModelKind', sp.physical_model_kind
        )
      END
    ) ORDER BY p.id
  ), '[]'::jsonb)
  INTO result
  FROM paged p
  JOIN app.asset_definition d ON d.id = p.asset_definition_id
  LEFT JOIN app.sealed_product sp ON sp.id = d.sealed_product_id
  LEFT JOIN LATERAL (
    SELECT coalesce(sum(hl.quantity), 0) AS held_qty
    FROM app.hold_line hl
    JOIN app.asset_hold ah ON ah.id = hl.hold_id AND ah.state = 'held'
    WHERE hl.inventory_asset_id = p.id
  ) h ON true;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_my_inventory_page(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_inventory_page(uuid, integer) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_notifications(p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
  unread numeric;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_after = '00000000-0000-0000-0000-000000000000'::uuid OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  SELECT count(*) INTO unread
  FROM app.notification
  WHERE recipient_id = actor AND read_at IS NULL;
  SELECT coalesce(jsonb_agg(body ORDER BY id), '[]'::jsonb) INTO items
  FROM (
    SELECT
      id,
      jsonb_build_object(
        'id', id,
        'sourceKind', source_kind,
        'sourceRef', source_ref,
        'body', body,
        'readAt', read_at
      ) AS body
    FROM app.notification
    WHERE recipient_id = actor
      AND (p_after IS NULL OR id > p_after)
    ORDER BY id
    LIMIT p_limit
  ) page;
  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'id')::uuid;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'unreadCount', unread::text,
      'items', items,
      'nextCursor', cursor_id
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_my_notifications(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_notifications(uuid, integer) TO authenticated;

-- =========================================================================
-- 6. Social index-friendly joins (no m.id::text PK bypass, index-backed unions)
-- =========================================================================
CREATE OR REPLACE FUNCTION app.social_thread_candidates(
  p_actor uuid,
  p_at timestamptz,
  p_peer uuid
)
RETURNS TABLE(id uuid)
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT f.account_high_id
  FROM app.friendship f
  WHERE f.account_low_id = p_actor
    AND f.state IN ('pending', 'accepted')
    AND (p_peer IS NULL OR f.account_high_id = p_peer)
  UNION
  SELECT f.account_low_id
  FROM app.friendship f
  WHERE f.account_high_id = p_actor
    AND f.state IN ('pending', 'accepted')
    AND (p_peer IS NULL OR f.account_low_id = p_peer)
  UNION
  SELECT b.blocked_id
  FROM app.block b
  WHERE b.blocker_id = p_actor
    AND (p_peer IS NULL OR b.blocked_id = p_peer)
  UNION
  SELECT c.dm_high_account_id
  FROM app.conversation c
  JOIN app.conversation_member cm
    ON cm.conversation_id = c.id AND cm.account_id = p_actor
  WHERE c.kind = 'dm'
    AND c.dm_low_account_id = p_actor
    AND (p_peer IS NULL OR c.dm_high_account_id = p_peer)
  UNION
  SELECT c.dm_low_account_id
  FROM app.conversation c
  JOIN app.conversation_member cm
    ON cm.conversation_id = c.id AND cm.account_id = p_actor
  WHERE c.kind = 'dm'
    AND c.dm_high_account_id = p_actor
    AND (p_peer IS NULL OR c.dm_low_account_id = p_peer)
  UNION
  SELECT b.account_id
  FROM app.game_participation a
  JOIN app.game_participation b
    ON b.game_id = a.game_id AND b.account_id <> p_actor
  WHERE a.account_id = p_actor
    AND a.real_game
    AND b.real_game
    AND greatest(a.completed_at, b.completed_at) BETWEEN p_at - interval '336 hours' AND p_at
    AND (p_peer IS NULL OR b.account_id = p_peer)
$$;

REVOKE ALL ON FUNCTION app.social_thread_candidates(uuid, timestamptz, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_my_social_status(p_peer uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  person jsonb;
  unread text;
  evaluated timestamptz := statement_timestamp();
BEGIN
  IF p_peer = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('page', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT count(*)::text INTO unread
  FROM app.notification n
  JOIN app.message m
    ON n.source_ref ~ '^[0-9a-fA-F-]{36}$'
   AND m.id = n.source_ref::uuid
   AND m.sender_id <> actor
  JOIN app.conversation c
    ON c.id = m.conversation_id
   AND c.kind = 'dm'
   AND actor IN (c.dm_low_account_id, c.dm_high_account_id)
  JOIN app.conversation_member cm
    ON cm.conversation_id = c.id
   AND cm.account_id = actor
  WHERE n.recipient_id = actor
    AND n.source_kind = 'dm_message'
    AND n.read_at IS NULL;

  IF p_peer IS NOT NULL
     AND p_peer <> actor
     AND EXISTS (
       SELECT 1
       FROM app.account a
       WHERE a.id = p_peer
         AND (a.state = 'active' OR EXISTS (SELECT 1 FROM app.social_thread_candidates(actor, evaluated, p_peer)))
     ) THEN
    person := app.social_person_snapshot(actor, p_peer, evaluated);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'unreadMessages', unread,
      'personId', p_peer,
      'person', person
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_my_social_status(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_social_status(uuid) TO authenticated;

CREATE OR REPLACE FUNCTION app.social_person_snapshot(p_actor uuid, p_peer uuid, p_at timestamptz)
RETURNS jsonb
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT app.account_identity_json(a) || jsonb_build_object(
    'relationship', CASE
      WHEN a.state = 'deleted' THEN 'none'
      WHEN f.state = 'accepted' THEN 'friend'
      WHEN f.state = 'pending' AND f.requested_by_id = p_actor THEN 'outgoing_request'
      WHEN f.state = 'pending' THEN 'incoming_request'
      ELSE 'none'
    END,
    'friendshipId', CASE
      WHEN a.state <> 'deleted' AND f.state IN ('pending', 'accepted') THEN f.id
    END,
    'isBlocked', EXISTS(
      SELECT 1 FROM app.block b
      WHERE b.blocker_id = p_actor AND b.blocked_id = a.id
    ),
    'canContact', app.contact_allowed_at(p_actor, a.id, p_at),
    'conversationId', c.id,
    'unreadMessages', (
      SELECT count(*)::text
      FROM app.notification n
      JOIN app.message m
        ON n.source_ref ~ '^[0-9a-fA-F-]{36}$'
       AND m.id = n.source_ref::uuid
       AND m.conversation_id = c.id
       AND m.sender_id <> p_actor
      WHERE n.recipient_id = p_actor
        AND n.source_kind = 'dm_message'
        AND n.read_at IS NULL
    ),
    'supporter', app.active_supporter_tier(a.id) IS NOT NULL,
    'presence', CASE
      WHEN a.state <> 'deleted'
       AND f.state = 'accepted'
       AND NOT EXISTS(
         SELECT 1 FROM app.block b
         WHERE (b.blocker_id = p_actor AND b.blocked_id = a.id)
            OR (b.blocker_id = a.id AND b.blocked_id = p_actor)
       )
      THEN CASE
        WHEN ap.updated_at IS NOT NULL AND ap.updated_at >= p_at - interval '90 seconds'
        THEN ap.status
        ELSE 'offline'
      END
      ELSE NULL
    END
  )
  FROM app.account a
  LEFT JOIN app.friendship f
    ON f.account_low_id = least(p_actor, a.id)
   AND f.account_high_id = greatest(p_actor, a.id)
  LEFT JOIN app.conversation c
    ON c.kind = 'dm'
   AND c.dm_low_account_id = least(p_actor, a.id)
   AND c.dm_high_account_id = greatest(p_actor, a.id)
   AND EXISTS(
     SELECT 1 FROM app.conversation_member cm
     WHERE cm.conversation_id = c.id AND cm.account_id = p_actor
   )
  LEFT JOIN app.account_presence ap ON ap.account_id = a.id
  WHERE a.id = p_peer AND a.id <> p_actor
$$;

COMMIT;
