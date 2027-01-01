BEGIN;

CREATE OR REPLACE FUNCTION app.read_provider_evidence_work(p_provider text, p_after uuid, p_limit integer, p_bucket text)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE result jsonb;
BEGIN
 IF p_provider IS NULL OR p_provider NOT IN ('stripe','patreon') OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
 OR p_bucket IS NULL OR p_bucket !~ '^[A-Za-z0-9_-]{1,100}$' THEN
  RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid evidence work page'; END IF;
 IF pg_catalog.to_regclass('storage.objects') IS NOT NULL THEN
  -- A late upload can recreate an expired object after deletion acknowledgment.
  -- Metadata is read-only here; deletion and positive absence use Storage's API.
  EXECUTE $query$
    SELECT coalesce(jsonb_agg(id ORDER BY id), '[]') FROM (
      (SELECT e.id FROM app.provider_event e
       WHERE e.provider = $4 AND e.capture->>'kind' = 'webhook' AND e.raw_deleted_at IS NULL
         AND app.provider_evidence_matches(e.provider, e.capture, e.event_type)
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
    AND received_at+interval '30 days'<=statement_timestamp() AND raw_deleted_at IS NULL
    AND (p_after IS NULL OR id>p_after) ORDER BY id LIMIT p_limit) page;
 END IF;
 RETURN result;
END $function$;

CREATE OR REPLACE FUNCTION app.valid_account_minimization(p_account uuid, p_retirement uuid, p_source jsonb)
 RETURNS boolean
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  a app.account; r app.command_receipt; expected jsonb; appearance jsonb;
  memberships uuid[]; jobs uuid[]; job app.command_receipt; grant_row app.controller_grant; terms jsonb;
  bindings uuid[];
  src_version text;
  expected_actions jsonb;
BEGIN
  SELECT * INTO a FROM app.account WHERE id = p_account;
  SELECT * INTO r FROM app.command_receipt WHERE id = p_retirement;
  IF a.id IS NULL OR a.state <> 'deleted' OR r.account_id IS DISTINCT FROM a.id OR r.scope IS DISTINCT FROM 'account_retirement_v1'
     OR r.operation_id IS DISTINCT FROM a.retirement_operation_id OR jsonb_typeof(p_source) IS DISTINCT FROM 'object' THEN
    RETURN false;
  END IF;
  src_version := p_source->>'version';
  IF src_version = 'account-minimization-v2' THEN
    expected_actions := app.account_minimization_actions();
  ELSIF src_version = 'account-minimization-v3' THEN
    expected_actions := app.account_minimization_actions_v3();
  ELSE
    RETURN false;
  END IF;

  appearance := p_source->'freeAppearance';
  IF jsonb_typeof(appearance) IS DISTINCT FROM 'object'
     OR (SELECT array_agg(key ORDER BY key) FROM jsonb_object_keys(appearance) key) IS DISTINCT FROM ARRAY['backId', 'diceId', 'sleeveId']::text[]
     OR EXISTS (SELECT 1 FROM jsonb_each(appearance) value WHERE jsonb_typeof(value.value) NOT IN ('string', 'null') OR (jsonb_typeof(value.value) = 'string' AND value.value#>>'{}' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')) THEN
    RETURN false;
  END IF;

  SELECT COALESCE(array_agg(source_event_id ORDER BY source_event_id), '{}'::uuid[]) INTO memberships FROM app.patreon_membership WHERE account_id = p_account;
  SELECT COALESCE(array_agg(id ORDER BY id), '{}'::uuid[]) INTO jobs FROM app.command_receipt WHERE principal_key = 'account-resources:' || p_account::text AND scope = 'account_resource_cleanup_v1';

  expected := jsonb_build_object(
    'version', src_version,
    'accountId', a.id,
    'intentId', app.accepted_deletion_intent(a.id),
    'retirementOperationId', a.retirement_operation_id,
    'usernameHash', app.auth_json_hash(to_jsonb(a.username)),
    'actions', expected_actions,
    'freeAppearance', appearance,
    'patreonSourceIds', to_jsonb(memberships),
    'resourceWorkIds', to_jsonb(jobs)
  );
  IF p_source IS DISTINCT FROM expected OR app.accepted_deletion_intent(a.id) IS NULL THEN RETURN false; END IF;

  IF NOT EXISTS (SELECT 1 FROM app.asset_owner WHERE account_id = a.id AND state = 'retired')
     OR EXISTS (SELECT 1 FROM app.inventory_asset inventory JOIN app.asset_owner owner ON owner.id = inventory.owner_id WHERE owner.account_id = a.id AND inventory.owned_quantity <> 0)
     OR EXISTS (SELECT 1 FROM app.asset_hold h JOIN app.asset_owner owner ON owner.id = h.owner_id WHERE owner.account_id = a.id AND h.state = 'held')
     OR EXISTS (SELECT 1 FROM app.profile WHERE account_id = a.id)
     OR EXISTS (SELECT 1 FROM app.notification WHERE recipient_id = a.id)
     OR EXISTS (SELECT 1 FROM app.friendship WHERE a.id IN (account_low_id, account_high_id))
     OR EXISTS (SELECT 1 FROM app.deck d WHERE d.account_id = a.id AND (d.name <> 'Deleted deck' OR d.back_id::text IS DISTINCT FROM appearance->>'backId' OR d.sleeve_id::text IS DISTINCT FROM appearance->>'sleeveId' OR d.dice_id::text IS DISTINCT FROM appearance->>'diceId' OR d.playmat_id IS NOT NULL OR d.pet_id IS NOT NULL OR d.pet_disabled))
     OR EXISTS (SELECT 1 FROM app.cosmetic_grant WHERE account_id = a.id AND state = 'active')
     OR EXISTS (SELECT 1 FROM app.purchase WHERE account_id = a.id AND checkout_url IS NOT NULL)
     OR EXISTS (SELECT 1 FROM app.patreon_membership m WHERE m.account_id = a.id AND NOT app.valid_patreon_retirement_source(m)) THEN
    RETURN false;
  END IF;

  IF src_version = 'account-minimization-v3' THEN
    IF EXISTS (SELECT 1 FROM app.deck d WHERE d.account_id = a.id AND d.face_custom_card_revision_id IS NOT NULL)
       OR EXISTS (SELECT 1 FROM app.custom_card c WHERE c.account_id = a.id AND c.archived_at IS NULL)
       OR EXISTS (
         SELECT 1 FROM app.custom_card_revision cr
         JOIN app.custom_card c ON c.id = cr.custom_card_id
         WHERE c.account_id = a.id AND (cr.flavor_texts_json <> '[]'::jsonb OR cr.collector_note IS NOT NULL)
       )
       OR EXISTS (
         SELECT 1 FROM app.custom_card_revision_art cra
         JOIN app.custom_card_revision cr ON cr.id = cra.revision_id
         JOIN app.custom_card c ON c.id = cr.custom_card_id
         WHERE c.account_id = a.id AND (cra.art_bytes IS NOT NULL OR cra.artist IS NOT NULL)
       ) THEN
      RETURN false;
    END IF;
  END IF;

  -- The old cross-table OR could join the entire room history twice for
  -- each account. Both arms now start with an indexed owner lookup.
  SELECT coalesce(array_agg(id), '{}'::uuid[]) INTO bindings FROM (
    SELECT b.id FROM app.room_slot s JOIN app.ai_runner_binding b ON b.room_slot_id = s.id
    JOIN app.room room ON room.id = s.room_id
    WHERE s.sponsor_id = a.id
    UNION
    SELECT b.id FROM app.room room JOIN app.room_slot s ON s.room_id = room.id
    JOIN app.ai_runner_binding b ON b.room_slot_id = s.id
    WHERE room.host_id = a.id
  ) related;

  FOR grant_row IN SELECT g.* FROM app.controller_grant g WHERE g.binding_id = ANY(bindings) LOOP
    terms := app.account_resource_terms(a.id, grant_row.id, r.id);
    IF terms IS NULL OR NOT EXISTS (SELECT 1 FROM app.command_receipt work WHERE work.id = ANY(jobs) AND work.principal_key = 'account-resources:' || a.id::text AND work.scope = 'account_resource_cleanup_v1' AND work.request_ref = grant_row.id::text AND work.target_ref = grant_row.id::text AND work.normalized_source = terms AND work.payload_hash = app.auth_json_hash(terms) AND work.state = 'accepted' AND work.account_id IS NULL AND work.operation_id IS NULL AND work.controller_grant_id IS NULL AND work.response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', grant_row.id, 'kind', 'controller_secret', 'disposition', 'cleanup pending'))) THEN
      RETURN false;
    END IF;
  END LOOP;
  FOR job IN SELECT * FROM app.command_receipt WHERE id = ANY(jobs) LOOP
    IF job.state <> 'accepted' OR NOT EXISTS (SELECT 1 FROM app.controller_grant g WHERE g.id::text = job.target_ref AND job.normalized_source = app.account_resource_terms(a.id, g.id, r.id)) THEN
      RETURN false;
    END IF;
  END LOOP;
  IF EXISTS (
    SELECT FROM app.ai_runner_binding b WHERE b.id = ANY(bindings)
      AND (b.bootstrap_receipt_id IS NULL OR b.desired_state <> 'stopped'
        OR NOT app.ai_stop_confirmed(b.id, b.stop_receipt_id)
        OR EXISTS (SELECT FROM app.read_ai_stop_work(b.id)))
  ) THEN
    RETURN false;
  END IF;
  RETURN true;
END $function$;

-- Only a successful full check can certify the immutable part of a retirement.
-- Accepted receipts cannot be updated or deleted, and committed operations are
-- immutable. Reuse that proof only while its inputs still match. Never use this
-- optimization for status, authorization, cleanup, or the deferred write guards.
CREATE TABLE app.account_deletion_proof (
  account_id uuid PRIMARY KEY,
  retirement_id uuid NOT NULL
);
ALTER TABLE app.account_deletion_proof ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_deletion_proof FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_deletion_proof FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.remember_deletion_proof(p_id uuid) RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  INSERT INTO app.account_deletion_proof (account_id, retirement_id)
  SELECT a.id, r.id
  FROM app.account a
  JOIN app.command_receipt r ON r.principal_key = 'human:' || a.id::text
    AND r.scope = 'account_retirement_v1' AND r.request_ref = a.id::text
  WHERE a.id = p_id AND a.state = 'deleted'
    AND a.auth_subject IS NULL AND a.auth_cleanup_subject IS NULL
    AND r.state = 'accepted'
    AND r.normalized_source->'resourceWorkIds' = '[]'::jsonb
    AND r.normalized_source->'patreonSourceIds' = '[]'::jsonb
    AND app.account_deletion_complete(a.id)
  ON CONFLICT (account_id) DO NOTHING
$$;

CREATE FUNCTION app.capture_deletion_proof() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM app.remember_deletion_proof(NEW.id);
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.remember_deletion_proof(uuid), app.capture_deletion_proof()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Backfill before taking writer-excluding locks on existing tables.
-- A concurrent deletion missed here simply stays on the full verifier.
DO $$
DECLARE account_id uuid;
BEGIN
  FOR account_id IN
    SELECT id FROM app.account
    WHERE state = 'deleted' AND auth_subject IS NULL AND auth_cleanup_subject IS NULL
  LOOP
    PERFORM app.remember_deletion_proof(account_id);
  END LOOP;
END $$;

ALTER TABLE app.account_deletion_proof
  ADD FOREIGN KEY (account_id) REFERENCES app.account(id) ON DELETE CASCADE,
  ADD FOREIGN KEY (retirement_id) REFERENCES app.command_receipt(id);

-- Auth's canonical hard delete clears the cleanup FK after accepting the receipt.
-- A cleared FK alone proves nothing. Legacy and resource-pending rows fall back.
CREATE TRIGGER capture_deletion_proof AFTER UPDATE OF auth_cleanup_subject ON app.account
  FOR EACH ROW WHEN (OLD.auth_cleanup_subject IS NOT NULL AND NEW.auth_cleanup_subject IS NULL
                     AND NEW.state = 'deleted')
  EXECUTE FUNCTION app.capture_deletion_proof();

-- The prediction page, lobby expiry, reserved pools/expiry and received provider
-- events already have partial indexes. Keep the existing SKIP LOCKED semantics.
CREATE INDEX collection_occurrence_lifecycle_idx
  ON app.collection_scheduled_occurrence (state, starts_at, id)
  WHERE state IN ('scheduled', 'open', 'running');

CREATE INDEX stripe_checkout_work_idx ON app.purchase (id)
  WHERE checkout_terms IS NOT NULL;

-- Separate never-deleted evidence from objects uploaded after acknowledgement.
-- The latter must remain discoverable, even for very old provider events.
CREATE INDEX provider_evidence_pending_idx ON app.provider_event (provider, id)
  WHERE raw_deleted_at IS NULL AND capture->>'kind' = 'webhook';
CREATE INDEX provider_evidence_object_idx ON app.provider_event (provider, md5(payload_ref))
  WHERE raw_deleted_at IS NOT NULL AND capture->>'kind' = 'webhook';

CREATE INDEX deletion_intent_account_idx ON app.command_receipt (account_id, id)
  WHERE scope = 'account_delete' AND state = 'accepted';
CREATE INDEX deletion_resource_principal_idx ON app.command_receipt (principal_key)
  WHERE scope = 'account_resource_cleanup_v1';

CREATE OR REPLACE FUNCTION app.read_deletion_account_page(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET statement_timeout TO '15s'
AS $function$
DECLARE
  result jsonb;
BEGIN
  IF p_limit IS NULL
     OR p_limit NOT BETWEEN 1 AND 100
     OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion account page bounds';
  END IF;

  -- The fast path is deliberately narrower than valid_account_minimization.
  -- Recheck every mutable absence live, including changes before deferred guards
  -- fire. Custom cards, AI bindings, memberships, cleanup jobs and any earlier
  -- possible intent fall back to the canonical verifier.
  WITH verified AS MATERIALIZED (
    SELECT a.id
    FROM app.account_deletion_proof proof
    JOIN app.command_receipt source ON source.id = proof.retirement_id
    JOIN app.account a ON a.id = proof.account_id AND a.retirement_operation_id = source.operation_id
    JOIN app.asset_owner o ON o.account_id = a.id AND o.state = 'retired'
    WHERE a.state = 'deleted' AND a.auth_subject IS NULL AND a.auth_cleanup_subject IS NULL
      AND (p_after IS NULL OR a.id > p_after)
      AND source.normalized_source->>'usernameHash' = app.auth_json_hash(to_jsonb(a.username))
      AND NOT EXISTS (SELECT FROM app.command_receipt r WHERE r.account_id = a.id
        AND r.scope = 'account_delete' AND r.state = 'accepted' AND r.id < (source.normalized_source->>'intentId')::uuid)
      AND NOT EXISTS (SELECT FROM app.command_receipt r WHERE r.scope = 'account_resource_cleanup_v1'
        AND r.principal_key = 'account-resources:' || a.id::text)
      AND NOT EXISTS (SELECT FROM app.inventory_asset WHERE owner_id = o.id AND owned_quantity > 0)
      AND NOT EXISTS (SELECT FROM app.asset_hold WHERE owner_id = o.id AND state = 'held')
      AND NOT EXISTS (SELECT FROM app.profile WHERE account_id = a.id)
      AND NOT EXISTS (SELECT FROM app.notification WHERE recipient_id = a.id)
      AND NOT EXISTS (SELECT FROM app.friendship WHERE account_low_id = a.id)
      AND NOT EXISTS (SELECT FROM app.friendship WHERE account_high_id = a.id)
      AND NOT EXISTS (SELECT FROM app.cosmetic_grant WHERE account_id = a.id AND state = 'active')
      AND NOT EXISTS (SELECT FROM app.purchase WHERE account_id = a.id AND checkout_url IS NOT NULL)
      AND NOT EXISTS (
        SELECT FROM app.deck d WHERE d.account_id = a.id AND (
          d.name <> 'Deleted deck' OR d.playmat_id IS NOT NULL OR d.pet_id IS NOT NULL OR d.pet_disabled
          OR d.face_custom_card_revision_id IS NOT NULL
          OR d.back_id::text IS DISTINCT FROM source.normalized_source#>>'{freeAppearance,backId}'
          OR d.sleeve_id::text IS DISTINCT FROM source.normalized_source#>>'{freeAppearance,sleeveId}'
          OR d.dice_id::text IS DISTINCT FROM source.normalized_source#>>'{freeAppearance,diceId}'
        )
      )
      AND NOT EXISTS (SELECT FROM app.custom_card WHERE account_id = a.id)
      AND NOT EXISTS (SELECT FROM app.patreon_membership WHERE account_id = a.id)
      AND NOT EXISTS (
        SELECT FROM app.room_slot s JOIN app.ai_runner_binding b ON b.room_slot_id = s.id
        WHERE s.sponsor_id = a.id
      )
      AND NOT EXISTS (
        SELECT FROM app.room room JOIN app.room_slot s ON s.room_id = room.id
        JOIN app.ai_runner_binding b ON b.room_slot_id = s.id WHERE room.host_id = a.id
      )
  ), candidates AS MATERIALIZED (
    SELECT a.id, a.state
    FROM app.account a
    WHERE (p_after IS NULL OR a.id > p_after) AND a.state IN ('deletion_pending', 'deleted')
      AND NOT EXISTS (SELECT FROM verified v WHERE v.id = a.id)
  )
  SELECT coalesce(jsonb_agg(page.id ORDER BY page.id), '[]'::jsonb) INTO result
  FROM (
    SELECT id FROM candidates
    WHERE state = 'deletion_pending' OR NOT app.account_deletion_complete(id)
    ORDER BY id LIMIT p_limit
  ) page;

  RETURN jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->>-1 ELSE NULL END
  );
END $function$;

CREATE OR REPLACE FUNCTION app.read_my_deck_library(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE
 SET search_path TO ''
AS $function$
DECLARE actor uuid := app.current_account_id(); authority jsonb; result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  -- Bound the visible page before reading any entries. Keep the format join
  -- inside that limit because its invoker policy can hide a format.
  WITH page AS MATERIALIZED (
    SELECT d.id, d.name, d.mode, d.current_revision_id, d.card_pool_revision_id,
           d.back_id, d.sleeve_id, d.dice_id, d.playmat_id, d.pet_id, d.pet_disabled,
           d.face_definition_id, d.face_custom_card_revision_id, d.face_printing_id,
           f.id AS format_id, f.key AS format_key, f.name AS format_name, r.id AS revision_id
    FROM app.deck d
    JOIN app.format f ON f.id = d.format_id
    LEFT JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.deck_id = d.id AND r.sealed_at IS NOT NULL
    WHERE d.account_id = actor AND d.source_kind = 'account' AND (p_after IS NULL OR d.id > p_after)
    ORDER BY d.id LIMIT p_limit
  ), official AS MATERIALIZED (
    SELECT p.id, e.definition_id, e.printing_id, e.section, c.name,
           CASE WHEN array_length(c.color_identity, 1) > 0 THEN c.color_identity ELSE c.colors END AS colors
    FROM page p
    JOIN app.deck_entry e ON e.revision_id = p.revision_id
    JOIN app.card_definition c ON c.id = e.definition_id
  ), custom AS MATERIALIZED (
    SELECT p.id, e.custom_card_revision_id, e.section, e.quantity
    FROM page p JOIN app.deck_custom_entry e ON e.revision_id = p.revision_id
  ), candidates AS (
    -- deck_entry enforces positive quantities. A visible custom entry counts
    -- for hasCustomCards even when the referenced revision is not readable.
    SELECT id, definition_id, printing_id, NULL::uuid AS custom_id, section, name FROM official
    UNION ALL
    SELECT e.id, NULL, NULL, e.custom_card_revision_id, e.section, c.name
    FROM custom e JOIN app.custom_card_revision c ON c.id = e.custom_card_revision_id
    WHERE e.quantity > 0
  ), faces AS (
    SELECT DISTINCT ON (p.id) p.id, c.definition_id, c.printing_id, c.custom_id
    FROM page p JOIN candidates c ON c.id = p.id
    ORDER BY p.id,
      (p.face_definition_id IS NOT NULL AND p.face_printing_id IS NOT NULL
       AND c.definition_id IS NOT NULL AND c.definition_id = p.face_definition_id AND c.printing_id = p.face_printing_id) DESC,
      (CASE WHEN c.definition_id IS NOT NULL THEN p.face_definition_id IS NOT NULL AND c.definition_id = p.face_definition_id
            ELSE p.face_custom_card_revision_id IS NOT NULL AND c.custom_id = p.face_custom_card_revision_id END) DESC,
      CASE c.section WHEN 'commander' THEN 0 WHEN 'companion' THEN 1 WHEN 'main' THEN 2 ELSE 3 END,
      c.name, coalesce(c.definition_id, c.custom_id), c.printing_id NULLS LAST
  ), identities AS (
    SELECT id, jsonb_agg(color ORDER BY array_position(ARRAY['W','U','B','R','G'], color)) AS colors
    FROM (
      SELECT DISTINCT o.id, upper(col) AS color
      FROM official o CROSS JOIN LATERAL unnest(o.colors) col
      WHERE o.section <> 'considering' AND upper(col) IN ('W','U','B','R','G')
    ) distinct_colors GROUP BY id
  )
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'id', p.id, 'name', p.name, 'mode', p.mode, 'currentRevisionId', p.current_revision_id,
      'format', jsonb_build_object('id', p.format_id, 'key', p.format_key, 'name', p.format_name),
      'appearance', jsonb_build_object('backId', p.back_id, 'sleeveId', p.sleeve_id, 'diceId', p.dice_id,
        'playmatId', p.playmat_id, 'petId', CASE WHEN NOT p.pet_disabled THEN coalesce(p.pet_id,
          (SELECT default_pet_id FROM app.profile WHERE account_id = actor)) END),
      'faceCard', CASE
        WHEN f.definition_id IS NOT NULL THEN jsonb_build_object('kind', 'official',
          'definitionId', f.definition_id, 'artUrl', app.card_art_url(f.definition_id, f.printing_id))
        WHEN f.custom_id IS NOT NULL THEN jsonb_build_object('kind', 'custom',
          'customCardRevisionId', f.custom_id, 'artPath', '/v1/custom-cards/revisions/' || f.custom_id::text || '/art/0')
      END,
      'hasCustomCards', p.id IN (SELECT id FROM custom),
      'colorIdentity', coalesce(i.colors, '[]'::jsonb)
    ) || CASE WHEN p.card_pool_revision_id IS NOT NULL THEN
      jsonb_build_object('cardPool', app.deck_pool_info(p.card_pool_revision_id, p.id)) ELSE '{}'::jsonb END
    ORDER BY p.id), '[]'::jsonb)
  INTO result
  FROM page p LEFT JOIN faces f ON f.id = p.id LEFT JOIN identities i ON i.id = p.id;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'items', result,
    'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
  ));
END $function$;

-- Accepted command receipts are immutable. Track request IDs (not just the
-- latest binding epoch) so rebinds and closed rooms cannot hide old stops.
-- The existing ai_stop_receipts_by_binding index serves the confirmation probe.
CREATE TABLE app.ai_pending_stop (
  stop_id uuid PRIMARY KEY REFERENCES app.command_receipt(id),
  binding_id uuid NOT NULL
);
ALTER TABLE app.ai_pending_stop ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_pending_stop FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.ai_pending_stop FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX ai_pending_stop_binding_idx ON app.ai_pending_stop (binding_id, stop_id);
CREATE INDEX ai_binding_running_work_idx ON app.ai_runner_binding (id)
  WHERE desired_state = 'running' AND bootstrap_receipt_id IS NOT NULL;

CREATE FUNCTION app.track_ai_pending_stop() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  -- Match the original text comparison against binding.id::text. A malformed
  -- or noncanonical historical target must neither throw nor match a binding.
  IF NEW.target_ref !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN
    RETURN NULL;
  END IF;
  IF NEW.scope = 'ai_stop_request_v1' THEN
    INSERT INTO app.ai_pending_stop (stop_id, binding_id) VALUES (NEW.id, NEW.target_ref::uuid);
  ELSE
    DELETE FROM app.ai_pending_stop p
    WHERE p.binding_id = NEW.target_ref::uuid AND p.stop_id::text = NEW.normalized_source->>'stopId'
      AND app.ai_stop_confirmed(p.binding_id, p.stop_id);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.track_ai_pending_stop()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER track_ai_pending_stop AFTER INSERT OR UPDATE ON app.command_receipt
  FOR EACH ROW WHEN (NEW.principal_key = 'ai-runtime' AND NEW.state = 'accepted'
    AND NEW.scope IN ('ai_stop_request_v1', 'ai_stop_ack_v1')
    AND NEW.normalized_source->>'bindingId' = NEW.target_ref)
  EXECUTE FUNCTION app.track_ai_pending_stop();

-- Install the trigger before taking the backfill snapshot. The trigger DDL
-- excludes concurrent receipt writers until this transaction commits.
INSERT INTO app.ai_pending_stop (stop_id, binding_id)
SELECT stop.id, stop.target_ref::uuid
FROM app.command_receipt stop
WHERE stop.principal_key = 'ai-runtime' AND stop.state = 'accepted' AND stop.scope = 'ai_stop_request_v1'
  AND stop.target_ref ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
  AND stop.normalized_source->>'bindingId' = stop.target_ref
  AND NOT EXISTS (
    SELECT FROM app.command_receipt ack
    WHERE ack.principal_key = 'ai-runtime' AND ack.state = 'accepted' AND ack.scope = 'ai_stop_ack_v1'
      AND ack.target_ref = stop.target_ref AND ack.normalized_source->>'bindingId' = stop.target_ref
      AND ack.normalized_source->>'stopId' = stop.id::text
      AND ack.normalized_source->>'epoch' = stop.normalized_source->>'epoch'
  );

CREATE OR REPLACE FUNCTION app.read_native_ai_binding_work(p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE rows jsonb;
BEGIN
 IF p_after = '00000000-0000-0000-0000-000000000000'::uuid
    OR p_limit IS NULL
    OR p_limit NOT BETWEEN 1 AND 100 THEN
  RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native binding page';
 END IF;

 -- An out-of-order acknowledgement may have preceded its request. Recheck
 -- only the outstanding IDs, without joining every historical binding.
 WITH pending_stops AS MATERIALIZED (
  SELECT DISTINCT p.binding_id
  FROM app.ai_pending_stop p
  WHERE (p_after IS NULL OR p.binding_id > p_after)
    AND NOT app.ai_stop_confirmed(p.binding_id, p.stop_id)
 ), candidates AS MATERIALIZED (
  SELECT binding_id AS id FROM pending_stops
  UNION
  (SELECT b.id
   FROM app.ai_runner_binding b
   JOIN app.room_slot s ON s.id = b.room_slot_id
   JOIN app.room r ON r.id = s.room_id
   JOIN app.account a ON a.id = s.sponsor_id
   WHERE (p_after IS NULL OR b.id > p_after)
     AND b.bootstrap_receipt_id IS NOT NULL AND b.desired_state = 'running'
     AND s.retired_at IS NULL AND r.state <> 'closed'
     AND NOT EXISTS (SELECT FROM app.match WHERE room_id = r.id AND state IN ('completed', 'no_contest'))
     AND (a.state = 'active' OR app.ai_sponsor_continuing_match(b.id, a.id))
     AND NOT app.ai_slot_ready(s.id)
   ORDER BY b.id LIMIT p_limit + 1)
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
   'startWork', app.read_ai_start_work(b.id, b.binding_epoch),
   'hasPendingStops', b.id IN (SELECT binding_id FROM pending_stops),
   'grant', (
     SELECT jsonb_build_object(
       'id', g.id,
       'epoch', g.binding_epoch::text,
       'secretRef', g.grant_secret_ref,
       'deliveryRevision', g.delivery_revision::text,
       'deliveryState', g.delivery_state
     )
     FROM app.controller_grant g
     WHERE g.binding_id = b.id
       AND g.binding_epoch = b.binding_epoch
       AND g.match_seat_id IS NOT DISTINCT FROM b.match_seat_id
       AND g.state = 'active'
   )
  ) body
  FROM candidates c
  JOIN app.ai_runner_binding b ON b.id = c.id
  JOIN app.room_slot s ON s.id = b.room_slot_id
  JOIN app.room r ON r.id = s.room_id
  JOIN app.account a ON a.id = s.sponsor_id
  ORDER BY b.id
  LIMIT p_limit + 1
 ) selected;

 RETURN app.native_bounded_work_page(rows, p_limit);
END
$function$;

DROP INDEX app.stripe_purchase_work; -- identical to purchase_pkey

COMMIT;
