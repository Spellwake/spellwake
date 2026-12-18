BEGIN;

-- 1. Extend native_player_prepared_is_valid to permit:
--    (a) viewless accepts for handle-free pass/concede commands (`viewReceiptId` omitted/null), and
--    (b) atomic cast-batch continuation steps referencing the root issued View (`batchRootViewReceiptId` + `batchRootRevision`).
CREATE OR REPLACE FUNCTION app.native_player_prepared_is_valid(p_prepared jsonb, p_original jsonb, p_actor uuid)
 RETURNS boolean
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
DECLARE
  kind text;
  action_kind text;
  has_view boolean;
  has_batch_root boolean;
BEGIN
  IF NOT app.native_player_original_is_valid(p_original)
   OR jsonb_typeof(p_prepared) IS DISTINCT FROM 'object'
   OR octet_length(p_prepared::text) > 2097152 THEN
    RETURN false;
  END IF;
  kind := p_prepared->>'version';
  action_kind := p_original->'action'->>'kind';
  IF kind IS NULL OR kind NOT IN ('native-player-accept-v1', 'native-player-reject-v1')
   OR p_prepared->'basis' IS DISTINCT FROM p_original->'basis'
   OR p_prepared->>'actorSeatId' IS DISTINCT FROM p_actor::text
   OR jsonb_typeof(p_prepared->'runtimeId') IS DISTINCT FROM 'string'
   OR p_prepared->>'runtimeId' !~ '^[0-9a-f]{64}$'
   OR jsonb_typeof(p_prepared->'programSourceId') IS DISTINCT FROM 'string'
   OR p_prepared->>'programSourceId' !~ '^[0-9a-f]{64}$' THEN
    RETURN false;
  END IF;

  IF kind = 'native-player-reject-v1' THEN
    IF jsonb_typeof(p_prepared->'viewReceiptId') IS DISTINCT FROM 'string'
     OR NOT app.native_uuid_is_canonical(p_prepared->>'viewReceiptId') THEN
      RETURN false;
    END IF;
    RETURN NOT EXISTS (
      SELECT 1 FROM jsonb_object_keys(p_prepared) k
      WHERE k NOT IN ('version', 'basis', 'actorSeatId', 'viewReceiptId', 'runtimeId', 'programSourceId', 'errors')
    ) AND app.native_rejection_is_valid(p_prepared->'errors');
  END IF;

  IF EXISTS (
    SELECT 1 FROM jsonb_object_keys(p_prepared) k
    WHERE k NOT IN (
      'version', 'basis', 'actorSeatId', 'viewReceiptId',
      'batchRootViewReceiptId', 'batchRootRevision',
      'runtimeId', 'programSourceId', 'inputRef', 'owner', 'fenceEpoch', 'candidate'
    )
  )
   OR jsonb_typeof(p_prepared->'owner') IS DISTINCT FROM 'string'
   OR length(btrim(p_prepared->>'owner')) NOT BETWEEN 1 AND 256
   OR jsonb_typeof(p_prepared->'fenceEpoch') IS DISTINCT FROM 'string'
   OR p_prepared->>'fenceEpoch' !~ '^(0|[1-9][0-9]{0,77})$'
   OR NOT app.native_artifact_ref_is_valid(
        p_prepared->>'inputRef',
        (p_original->'basis'->>'gameId')::uuid,
        (p_original->'basis'->>'contextId')::uuid,
        'input'
      ) THEN
    RETURN false;
  END IF;

  has_view := p_prepared ? 'viewReceiptId' AND jsonb_typeof(p_prepared->'viewReceiptId') IS DISTINCT FROM 'null';
  has_batch_root := (p_prepared ? 'batchRootViewReceiptId') OR (p_prepared ? 'batchRootRevision');

  IF has_view AND has_batch_root THEN
    RETURN false;
  ELSIF has_view THEN
    IF jsonb_typeof(p_prepared->'viewReceiptId') IS DISTINCT FROM 'string'
     OR NOT app.native_uuid_is_canonical(p_prepared->>'viewReceiptId') THEN
      RETURN false;
    END IF;
  ELSIF has_batch_root THEN
    IF action_kind NOT IN (
      'activate-mana',
      'cast-untargeted',
      'cast-targeted',
      'cast-with-resources',
      'cast-face-down',
      'activate-ability',
      'activate-untargeted-ability'
    )
     OR jsonb_typeof(p_prepared->'batchRootViewReceiptId') IS DISTINCT FROM 'string'
     OR NOT app.native_uuid_is_canonical(p_prepared->>'batchRootViewReceiptId')
     OR jsonb_typeof(p_prepared->'batchRootRevision') IS DISTINCT FROM 'string'
     OR NOT app.native_u64_is_canonical(p_prepared->>'batchRootRevision')
     OR (p_prepared->>'batchRootRevision')::numeric >= (p_original->'basis'->>'revision')::numeric THEN
      RETURN false;
    END IF;
  ELSE
    -- Viewless acceptance is strictly limited to handle-free pass and concede commands.
    IF action_kind NOT IN ('pass', 'concede') THEN
      RETURN false;
    END IF;
  END IF;

  RETURN app.native_candidate_refs_are_valid(
    p_prepared->'candidate',
    (p_original->'basis'->>'gameId')::uuid,
    (p_original->'basis'->>'contextId')::uuid
  );
END $function$;

-- 2. Extend submit_native_player_command to honor viewless pass/concede and cast-batch root views
--    while preserving every lock, operational fence, BO3 clock, SW004 response deadline, and receipt invariant.
CREATE OR REPLACE FUNCTION app.submit_native_player_command(
  p_subject uuid,
  p_session uuid,
  p_grant uuid,
  p_epoch numeric,
  p_secret_ref text,
  p_original jsonb,
  p_prepared jsonb
)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  player app.account;
  actor jsonb;
  parent app.command_receipt;
  child app.command_receipt;
  native_game_id uuid;
  native_match_id uuid;
  native_seat_id uuid;
  source jsonb;
  basis_state jsonb;
  view_receipt app.command_receipt;
  expired_choice jsonb;
  canonical jsonb;
  ack jsonb;
  checkpoint_id uuid;
  normalized jsonb;
  prepared_valid boolean;
  is_accept boolean;
  is_human boolean := p_subject IS NOT NULL;
  viewless_accept boolean;
  batch_root_accept boolean;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native player commit requires read committed retry';
  END IF;
  PERFORM pg_advisory_xact_lock_shared(hashtextextended('supply-population-cutoff-v1', 0));
  IF is_human THEN
    IF p_grant IS NOT NULL OR p_epoch IS NOT NULL OR p_secret_ref IS NOT NULL THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'mixed native authority';
    END IF;
    player := app.lock_session_account(p_subject, p_session);
  ELSIF p_session IS NOT NULL OR p_grant IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('actor', 'unavailable'));
  END IF;
  IF NOT app.native_player_original_is_valid(p_original) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;
  native_game_id := (p_original->'basis'->>'gameId')::uuid;
  SELECT g.match_id INTO native_match_id FROM app.game g WHERE g.id = native_game_id;
  IF is_human THEN
    SELECT jsonb_build_object('seatId', seat.id, 'kind', 'human', 'accountId', player.id, 'grantId', NULL, 'bindingId', NULL, 'bindingEpoch', NULL)
      INTO actor
      FROM app.match_seat seat
     WHERE seat.match_id = native_match_id AND seat.account_id = player.id AND seat.controller_kind = 'human';
  ELSE
    actor := app.lock_native_controller_actor(p_grant, p_epoch, p_secret_ref, native_match_id);
  END IF;
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('actor', 'unavailable'));
  END IF;
  native_seat_id := (actor->>'seatId')::uuid;
  parent := app.begin_native_source_receipt(
    'native-seat:' || native_seat_id::text,
    p_original->>'requestId',
    'native_player_v1',
    native_game_id,
    jsonb_build_object('actorSeatId', native_seat_id, 'original', p_original),
    player.id,
    p_grant
  );
  -- This lookup precedes current basis, host fence, new handles and preparation.
  IF parent.state <> 'pending' THEN
    RETURN parent.response_payload;
  END IF;
  prepared_valid := app.native_player_prepared_is_valid(p_prepared, p_original, native_seat_id);
  is_accept := prepared_valid AND p_prepared->>'version' = 'native-player-accept-v1';
  IF is_accept AND (
    p_prepared->'candidate'->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-v1"'::jsonb
    AND p_prepared->'candidate'->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-activity-v1"'::jsonb
    AND p_prepared->'candidate'->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-land-play-v1"'::jsonb
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'new native player acceptance requires transition event schema';
  END IF;
  batch_root_accept := is_accept AND (p_prepared ? 'batchRootViewReceiptId');
  viewless_accept := is_accept AND NOT batch_root_accept AND (
    NOT (p_prepared ? 'viewReceiptId') OR jsonb_typeof(p_prepared->'viewReceiptId') = 'null'
  );

  BEGIN
    IF is_accept THEN
      child := app.claim_accept_host_candidate(
        native_game_id,
        p_prepared->>'owner',
        (p_prepared->>'fenceEpoch')::numeric,
        (p_original->'basis'->>'revision')::numeric,
        parent.id,
        p_prepared->'candidate'
      );
      IF child.state <> 'pending' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'new native original has preexisting canonical child';
      END IF;
    END IF;
    source := app.lock_native_game_source(native_game_id);
    PERFORM app.recheck_native_player_actor(p_subject, p_session, p_grant, p_epoch, p_secret_ref, actor, native_match_id);
    IF is_accept AND (
      p_prepared->>'owner' IS DISTINCT FROM source->'native'->'operational'->>'ownerRef'
      OR p_prepared->>'fenceEpoch' IS DISTINCT FROM source->'native'->'operational'->>'fenceEpoch'
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native prepared operational fence lost';
    END IF;
    basis_state := app.native_original_basis_state(p_original, source);
    IF basis_state->>'state' = 'stale' THEN
      RAISE EXCEPTION USING ERRCODE = 'SW003', MESSAGE = 'verified stale native original';
    END IF;
    IF NOT prepared_valid THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'current native original requires valid trusted preparation';
    END IF;
    IF p_prepared->>'runtimeId' IS DISTINCT FROM source->'opening'->>'runtimeId'
     OR p_prepared->>'programSourceId' IS DISTINCT FROM source->'opening'->>'programSourceId' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native preparation has different original runtime source';
    END IF;

    IF viewless_accept THEN
      view_receipt := NULL;
    ELSIF batch_root_accept THEN
      SELECT * INTO view_receipt
        FROM app.command_receipt
       WHERE id = (p_prepared->>'batchRootViewReceiptId')::uuid
         AND scope = 'native_view_v1'
         AND state = 'accepted';
      IF view_receipt.id IS NULL
       OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
       OR view_receipt.normalized_source->'basis'->>'gameId' IS DISTINCT FROM p_original->'basis'->>'gameId'
       OR view_receipt.normalized_source->'basis'->>'contextId' IS DISTINCT FROM p_original->'basis'->>'contextId'
       OR view_receipt.normalized_source->'basis'->>'epoch' IS DISTINCT FROM p_original->'basis'->>'epoch'
       OR view_receipt.normalized_source->'basis'->>'revision' IS DISTINCT FROM p_prepared->>'batchRootRevision'
       OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM native_seat_id::text
       OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native batch step lacks own exact issued root View';
      END IF;
      PERFORM app.check_native_view_receipt(view_receipt.id);
    ELSE
      SELECT * INTO view_receipt
        FROM app.command_receipt
       WHERE id = (p_prepared->>'viewReceiptId')::uuid
         AND scope = 'native_view_v1'
         AND state = 'accepted';
      IF view_receipt.id IS NULL
       OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
       OR view_receipt.normalized_source->'basis' IS DISTINCT FROM p_original->'basis'
       OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM native_seat_id::text
       OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native preparation lacks own exact issued View';
      END IF;
      PERFORM app.check_native_view_receipt(view_receipt.id);
    END IF;

    normalized := jsonb_build_object(
      'version', 'native-player-v1',
      'actorSeatId', native_seat_id,
      'original', p_original,
      'prepared', p_prepared,
      'openingReceiptId', source->'opening'->>'receiptId',
      'childReceiptId', NULL,
      'acceptedCheckpointId', NULL
    );
    IF NOT is_accept THEN
      UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;
      ack := app.finish_account_command(parent.id, false, p_prepared->'errors');
    ELSE
      IF p_original->'basis'->>'revision' = '18446744073709551615' THEN
        RAISE EXCEPTION USING ERRCODE = '22003', MESSAGE = 'native revision exhausted';
      END IF;
      IF p_prepared->'candidate'->>'eventSchemaRevision' IN (
        'native-transition-land-play-v1',
        'native-transition-activity-v1'
      ) THEN
        UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;
      END IF;
      canonical := app.apply_accept_host_candidate(
        child.id,
        native_game_id,
        p_prepared->>'owner',
        (p_prepared->>'fenceEpoch')::numeric,
        (p_original->'basis'->>'revision')::numeric,
        parent.id,
        p_prepared->'candidate'
      );
      IF canonical->>'status' IS DISTINCT FROM 'success' THEN
        IF canonical->'data' ? 'basis' THEN
          basis_state := app.native_original_basis_state(p_original, app.lock_native_game_source(native_game_id));
          IF basis_state->>'state' = 'stale' THEN
            RAISE EXCEPTION USING ERRCODE = 'SW003', MESSAGE = 'verified stale native original';
          END IF;
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'canonical basis failure disagrees with locked native source';
        ELSIF canonical->'data' ?| ARRAY['game', 'context', 'availability', 'fence', 'clocks'] THEN
          RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native operational candidate not accepted';
        ELSE
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'unexpected canonical native rejection';
        END IF;
      END IF;
      -- Use the same locked database instant as the tentative checkpoint. An
      -- expired reply rolls back its child and every resulting game mutation.
      IF p_original->'action'->>'kind' <> 'concede' THEN
        SELECT jsonb_build_object(
                 'kind', 'expired-response',
                 'decisionRef', w.decision_ref,
                 'expiresAt', to_char(w.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                 'observedAt', h.normalized_source->>'acceptedAt'
               )
               || CASE WHEN view_receipt.id IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('viewReceiptId', view_receipt.id) END
               || CASE WHEN op.restoration_receipt_id IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('restorationId', op.restoration_receipt_id) END
          INTO expired_choice
          FROM app.operational_state op
          CROSS JOIN LATERAL app.native_response_wait_for_fence(
            native_game_id,
            (p_original->'basis'->>'revision')::numeric,
            op.fence_epoch
          ) w
          JOIN app.command_receipt h ON h.id = child.id AND h.state = 'accepted'
         WHERE op.game_id = native_game_id
           AND op.availability = 'available'
           AND w.seat_id = native_seat_id
           AND app.financial_instant(h.normalized_source->>'acceptedAt') >= w.expires_at;
        IF FOUND THEN
          RAISE EXCEPTION USING ERRCODE = 'SW004', MESSAGE = 'native response interval elapsed';
        END IF;
      END IF;
      checkpoint_id := (canonical->'data'->>'resourceId')::uuid;
      normalized := normalized || jsonb_build_object('childReceiptId', child.id, 'acceptedCheckpointId', checkpoint_id);
      UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;
      ack := app.finish_account_command(
        parent.id,
        true,
        jsonb_build_object(
          'requestId', p_original->>'requestId',
          'actorSeatId', native_seat_id,
          'gameId', native_game_id,
          'contextId', p_original->'basis'->>'contextId',
          'epoch', p_original->'basis'->>'epoch',
          'revision', canonical->'data'->>'revision'
        )
      );
    END IF;
    PERFORM app.recheck_native_player_actor(p_subject, p_session, p_grant, p_epoch, p_secret_ref, actor, native_match_id);
  EXCEPTION
    WHEN SQLSTATE 'SW004' THEN
      IF expired_choice IS NULL THEN RAISE; END IF;
      source := app.lock_native_game_source(native_game_id);
      PERFORM app.recheck_native_player_actor(p_subject, p_session, p_grant, p_epoch, p_secret_ref, actor, native_match_id);
      UPDATE app.command_receipt
         SET normalized_source = jsonb_build_object(
               'version', 'native-player-v1',
               'actorSeatId', native_seat_id,
               'original', p_original,
               'prepared', NULL,
               'openingReceiptId', source->'opening'->>'receiptId',
               'childReceiptId', NULL,
               'acceptedCheckpointId', NULL,
               'rejectionSource', expired_choice
             )
       WHERE id = parent.id;
      ack := app.finish_account_command(parent.id, false, jsonb_build_object('decision', 'stale'));
    WHEN SQLSTATE 'SW003' THEN
      child := NULL; source := NULL; basis_state := NULL; view_receipt := NULL;
      canonical := NULL; ack := NULL; checkpoint_id := NULL; normalized := NULL;
      source := app.lock_native_game_source(native_game_id);
      PERFORM app.recheck_native_player_actor(p_subject, p_session, p_grant, p_epoch, p_secret_ref, actor, native_match_id);
      IF is_accept AND (
        p_prepared->>'owner' IS DISTINCT FROM source->'native'->'operational'->>'ownerRef'
        OR p_prepared->>'fenceEpoch' IS DISTINCT FROM source->'native'->'operational'->>'fenceEpoch'
      ) THEN
        RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native prepared operational fence lost';
      END IF;
      basis_state := app.native_original_basis_state(p_original, source);
      IF basis_state->>'state' IS DISTINCT FROM 'stale' THEN
        RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native stale observation changed before rejection fence';
      END IF;
      normalized := jsonb_build_object(
        'version', 'native-player-v1',
        'actorSeatId', native_seat_id,
        'original', p_original,
        'prepared', NULL,
        'openingReceiptId', source->'opening'->>'receiptId',
        'childReceiptId', NULL,
        'acceptedCheckpointId', NULL,
        'rejectionSource', basis_state->'rejectionSource'
      );
      UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;
      ack := app.finish_account_command(parent.id, false, jsonb_build_object('basis', 'stale'));
  END;
  RETURN ack;
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object(CASE WHEN is_human THEN 'session' ELSE 'actor' END, CASE WHEN is_human THEN 'unauthorized' ELSE 'unavailable' END));
  WHEN SQLSTATE 'SW002' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('game', 'unavailable'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $function$;

-- 3. Mirror viewless pass/concede and cast-batch root View checks inside check_native_commit_receipt.
CREATE OR REPLACE FUNCTION app.check_native_commit_receipt(p_receipt uuid)
 RETURNS void
 LANGUAGE plpgsql
 STABLE
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  parent app.command_receipt;
  child app.command_receipt;
  opening app.command_receipt;
  checkpoint app.game_checkpoint;
  old_checkpoint app.game_checkpoint;
  observed_checkpoint app.game_checkpoint;
  view_receipt app.command_receipt;
  seat app.match_seat;
  game_row app.game;
  source jsonb;
  original jsonb;
  prepared jsonb;
  expected jsonb;
  terms jsonb;
  basis jsonb;
  rejection jsonb;
  observed jsonb;
  actor_id uuid;
  is_player boolean;
  native_game_id uuid;
  native_context_id uuid;
  next_revision numeric;
BEGIN
  SELECT * INTO parent FROM app.command_receipt WHERE id = p_receipt AND scope IN ('native_player_v1', 'native_host_input_v1');
  IF parent.id IS NULL THEN RETURN; END IF;
  source := parent.normalized_source;
  original := source->'original';
  prepared := source->'prepared';
  is_player := parent.scope = 'native_player_v1';
  IF parent.state = 'pending' OR jsonb_typeof(source) IS DISTINCT FROM 'object'
   OR (is_player AND (NOT app.native_player_original_is_valid(original) OR source->>'version' IS DISTINCT FROM 'native-player-v1'))
   OR (NOT is_player AND (NOT app.native_host_original_is_valid(original) OR source->>'version' IS DISTINCT FROM 'native-host-commit-v1')) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original lacks complete terminal source';
  END IF;
  basis := original->'basis';
  native_game_id := (basis->>'gameId')::uuid;
  native_context_id := (basis->>'contextId')::uuid;
  SELECT * INTO game_row FROM app.game WHERE id = native_game_id;
  SELECT * INTO opening FROM app.command_receipt WHERE id = (source->>'openingReceiptId')::uuid AND scope = 'native_opening_v1' AND state = 'accepted';
  IF game_row.id IS NULL OR opening.id IS NULL OR opening.target_ref IS DISTINCT FROM native_game_id::text
   OR opening.normalized_source->'opening'->>'contextId' IS DISTINCT FROM native_context_id::text
   OR opening.normalized_source->>'nativeEpoch' IS DISTINCT FROM basis->>'epoch'
   OR parent.target_ref IS DISTINCT FROM native_game_id::text THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original has different opening lineage';
  END IF;
  PERFORM app.check_native_opening_receipt(opening.id);
  expected := jsonb_build_object(
    'version', CASE WHEN is_player THEN 'native-player-v1' ELSE 'native-host-commit-v1' END,
    'original', original,
    'prepared', prepared,
    'openingReceiptId', opening.id,
    'childReceiptId', source->'childReceiptId',
    'acceptedCheckpointId', source->'acceptedCheckpointId'
  );
  IF is_player THEN
    IF (parent.account_id IS NULL) = (parent.controller_grant_id IS NULL) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original requires one retained actor owner';
    END IF;
    IF NOT app.native_uuid_is_canonical(source->>'actorSeatId') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original actor absent';
    END IF;
    actor_id := (source->>'actorSeatId')::uuid;
    SELECT * INTO seat FROM app.match_seat WHERE id = actor_id AND match_id = game_row.match_id;
    IF seat.id IS NULL OR seat.deck_accepted_at IS NULL
     OR parent.principal_key IS DISTINCT FROM 'native-seat:' || actor_id::text
     OR parent.request_ref IS DISTINCT FROM original->>'requestId'
     OR parent.payload_hash IS DISTINCT FROM app.auth_json_hash(jsonb_build_object('actorSeatId', actor_id, 'original', original))
     OR NOT (
       (seat.controller_kind = 'human' AND parent.account_id = seat.account_id AND parent.controller_grant_id IS NULL)
       OR (seat.controller_kind = 'ai' AND parent.account_id IS NULL AND parent.controller_grant_id IS NOT NULL
           AND EXISTS (SELECT 1 FROM app.controller_grant WHERE id = parent.controller_grant_id AND match_seat_id = seat.id))
     ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original has different retained actor';
    END IF;
    expected := expected || jsonb_build_object('actorSeatId', actor_id);
  ELSE
    IF parent.principal_key IS DISTINCT FROM 'native-system:' || native_game_id::text
     OR NOT app.native_uuid_is_canonical(parent.request_ref)
     OR parent.account_id IS NOT NULL OR parent.controller_grant_id IS NOT NULL
     OR parent.payload_hash IS DISTINCT FROM app.auth_json_hash(original)
     OR original->>'runtimeId' IS DISTINCT FROM opening.normalized_source->>'runtimeId'
     OR original->>'programSourceId' IS DISTINCT FROM opening.normalized_source->>'programSourceId' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native system original has different retained source';
    END IF;
  END IF;

  IF parent.state = 'accepted' THEN
    IF jsonb_typeof(prepared) IS DISTINCT FROM 'object'
     OR NOT app.native_uuid_is_canonical(source->>'childReceiptId')
     OR NOT app.native_uuid_is_canonical(source->>'acceptedCheckpointId') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'accepted native original lacks canonical frame';
    END IF;
    IF is_player THEN
      IF NOT app.native_player_prepared_is_valid(prepared, original, actor_id)
       OR prepared->>'version' IS DISTINCT FROM 'native-player-accept-v1'
       OR prepared->>'runtimeId' IS DISTINCT FROM opening.normalized_source->>'runtimeId'
       OR prepared->>'programSourceId' IS DISTINCT FROM opening.normalized_source->>'programSourceId' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'accepted native original preparation differs';
      END IF;
    ELSE
      IF EXISTS (SELECT 1 FROM jsonb_object_keys(prepared) k WHERE k NOT IN ('owner', 'fenceEpoch', 'candidate'))
       OR jsonb_typeof(prepared->'owner') IS DISTINCT FROM 'string'
       OR length(btrim(prepared->>'owner')) NOT BETWEEN 1 AND 256
       OR jsonb_typeof(prepared->'fenceEpoch') IS DISTINCT FROM 'string'
       OR prepared->>'fenceEpoch' !~ '^(0|[1-9][0-9]{0,77})$'
       OR NOT app.native_candidate_refs_are_valid(prepared->'candidate', native_game_id, native_context_id) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'accepted native system preparation differs';
      END IF;
    END IF;
    SELECT * INTO child FROM app.command_receipt WHERE id = (source->>'childReceiptId')::uuid;
    SELECT * INTO checkpoint FROM app.game_checkpoint WHERE id = (source->>'acceptedCheckpointId')::uuid;
    next_revision := (basis->>'revision')::numeric + 1;
    terms := jsonb_build_object('owner', prepared->>'owner', 'epoch', prepared->>'fenceEpoch', 'basis', basis->>'revision', 'candidate', prepared->'candidate');
    IF NOT app.native_u64_is_canonical(next_revision::text) OR child.id IS NULL OR checkpoint.id IS NULL
     OR child.scope <> 'host_candidate_v1' OR child.state <> 'accepted'
     OR child.principal_key IS DISTINCT FROM 'host:' || native_game_id::text
     OR child.target_ref IS DISTINCT FROM native_game_id::text OR child.request_ref IS DISTINCT FROM parent.id::text
     OR child.payload_hash IS DISTINCT FROM app.auth_json_hash(terms)
     OR child.normalized_source->>'version' IS DISTINCT FROM 'host-clock-transition-v1'
     OR child.normalized_source->>'basisRevision' IS DISTINCT FROM basis->>'revision'
     OR child.normalized_source->>'acceptedRevision' IS DISTINCT FROM next_revision::text
     OR child.normalized_source->'candidate' IS DISTINCT FROM prepared->'candidate'
     OR checkpoint.game_id IS DISTINCT FROM native_game_id OR checkpoint.context_id IS DISTINCT FROM native_context_id
     OR checkpoint.accepted_revision IS DISTINCT FROM next_revision OR checkpoint.source_receipt_id IS DISTINCT FROM child.id
     OR checkpoint.private_state_ref IS DISTINCT FROM prepared->'candidate'->>'stateRef'
     OR checkpoint.facts_ref IS DISTINCT FROM prepared->'candidate'->>'factsRef'
     OR child.response_payload IS DISTINCT FROM jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', checkpoint.id, 'revision', next_revision::text)) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native original and canonical frame are not reciprocal';
    END IF;
    PERFORM app.check_native_creator_frame(child.id);
    IF is_player THEN
      IF parent.response_payload IS DISTINCT FROM jsonb_build_object(
        'status', 'success',
        'data', jsonb_build_object(
          'requestId', original->>'requestId',
          'actorSeatId', actor_id,
          'gameId', native_game_id,
          'contextId', native_context_id,
          'epoch', basis->>'epoch',
          'revision', next_revision::text
        )
      ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native player acknowledgment or issued View differs';
      END IF;
      IF prepared ? 'batchRootViewReceiptId' THEN
        SELECT * INTO view_receipt
          FROM app.command_receipt
         WHERE id = (prepared->>'batchRootViewReceiptId')::uuid AND scope = 'native_view_v1' AND state = 'accepted';
        IF view_receipt.id IS NULL OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
         OR view_receipt.normalized_source->'basis'->>'gameId' IS DISTINCT FROM basis->>'gameId'
         OR view_receipt.normalized_source->'basis'->>'contextId' IS DISTINCT FROM basis->>'contextId'
         OR view_receipt.normalized_source->'basis'->>'epoch' IS DISTINCT FROM basis->>'epoch'
         OR view_receipt.normalized_source->'basis'->>'revision' IS DISTINCT FROM prepared->>'batchRootRevision'
         OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM actor_id::text
         OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native player acknowledgment or issued View differs';
        END IF;
        PERFORM app.check_native_view_receipt(view_receipt.id);
      ELSIF prepared ? 'viewReceiptId' AND jsonb_typeof(prepared->'viewReceiptId') IS DISTINCT FROM 'null' THEN
        SELECT * INTO view_receipt
          FROM app.command_receipt
         WHERE id = (prepared->>'viewReceiptId')::uuid AND scope = 'native_view_v1' AND state = 'accepted';
        IF view_receipt.id IS NULL OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
         OR view_receipt.normalized_source->'basis' IS DISTINCT FROM basis
         OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM actor_id::text
         OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native player acknowledgment or issued View differs';
        END IF;
        PERFORM app.check_native_view_receipt(view_receipt.id);
      ELSIF original->'action'->>'kind' NOT IN ('pass', 'concede') THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native player acknowledgment or issued View differs';
      END IF;
    ELSIF parent.response_payload IS DISTINCT FROM child.response_payload THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native system acknowledgment differs';
    END IF;
  ELSE
    IF NOT is_player OR parent.state <> 'rejected' OR source->'childReceiptId' IS DISTINCT FROM 'null'::jsonb
     OR source->'acceptedCheckpointId' IS DISTINCT FROM 'null'::jsonb
     OR NOT app.native_rejection_is_valid(parent.response_payload->'data')
     OR EXISTS (SELECT 1 FROM app.command_receipt c WHERE c.scope = 'host_candidate_v1' AND c.principal_key = 'host:' || native_game_id::text AND c.request_ref = parent.id::text) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native rejection has a canonical side effect or invalid response';
    END IF;
    IF prepared = 'null'::jsonb AND source->'rejectionSource'->>'kind' = 'expired-response' THEN
      rejection := source->'rejectionSource';
      IF rejection ? 'viewReceiptId' THEN
        SELECT * INTO view_receipt
          FROM app.command_receipt
         WHERE id = (rejection->>'viewReceiptId')::uuid AND scope = 'native_view_v1' AND state = 'accepted';
        IF view_receipt.id IS NULL OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
         OR view_receipt.normalized_source->'basis'->>'gameId' IS DISTINCT FROM basis->>'gameId'
         OR view_receipt.normalized_source->'basis'->>'contextId' IS DISTINCT FROM basis->>'contextId'
         OR view_receipt.normalized_source->'basis'->>'epoch' IS DISTINCT FROM basis->>'epoch'
         OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM actor_id::text
         OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'expired response lacks the original chooser, View and elapsed deadline';
        END IF;
        PERFORM app.check_native_view_receipt(view_receipt.id);
      ELSIF original->'action'->>'kind' <> 'pass' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'expired response lacks the original chooser, View and elapsed deadline';
      END IF;
      IF original->'action'->>'kind' = 'concede'
       OR parent.response_payload IS DISTINCT FROM '{"status":"fail","data":{"decision":"stale"}}'::jsonb
       OR NOT EXISTS (
         SELECT 1
           FROM app.native_response_wait_for_fence(
             native_game_id,
             (basis->>'revision')::numeric,
             CASE WHEN rejection ? 'restorationId' THEN
               (SELECT (r.response_payload->'data'->>'epoch')::numeric FROM app.command_receipt r
                 WHERE r.id::text = rejection->>'restorationId' AND r.scope = 'game_restoration_v1' AND r.state = 'accepted'
                   AND r.target_ref = native_game_id::text AND r.principal_key = 'recovery:' || native_game_id::text
                   AND app.financial_instant(r.normalized_source->>'resumedAt') <= app.financial_instant(rejection->>'observedAt'))
             ELSE 1 END
           ) w
          WHERE w.seat_id = actor_id
            AND app.financial_instant(rejection->>'observedAt') >= w.expires_at
            AND rejection = jsonb_build_object(
                  'kind', 'expired-response',
                  'decisionRef', w.decision_ref,
                  'expiresAt', to_char(w.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                  'observedAt', to_char(app.financial_instant(rejection->>'observedAt') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
                )
                || CASE WHEN rejection ? 'viewReceiptId' THEN jsonb_build_object('viewReceiptId', view_receipt.id) ELSE '{}'::jsonb END
                || CASE WHEN rejection ? 'restorationId' THEN jsonb_build_object('restorationId', rejection->>'restorationId') ELSE '{}'::jsonb END
       ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'expired response lacks the original chooser, View and elapsed deadline';
      END IF;
      expected := expected || jsonb_build_object('rejectionSource', rejection);
    ELSIF prepared = 'null'::jsonb THEN
      rejection := source->'rejectionSource';
      observed := rejection->'observedBasis';
      IF jsonb_typeof(rejection) IS DISTINCT FROM 'object' OR rejection->>'kind' IS DISTINCT FROM 'stale-basis'
       OR NOT app.native_basis_is_valid(observed) OR observed->>'gameId' IS DISTINCT FROM basis->>'gameId'
       OR observed->>'contextId' IS DISTINCT FROM basis->>'contextId' OR observed->>'epoch' IS DISTINCT FROM basis->>'epoch'
       OR jsonb_typeof(rejection->'terminal') IS DISTINCT FROM 'boolean'
       OR NOT app.native_uuid_is_canonical(rejection->>'originalCheckpointId')
       OR NOT app.native_uuid_is_canonical(rejection->>'observedCheckpointId')
       OR parent.response_payload IS DISTINCT FROM jsonb_build_object('status', 'fail', 'data', jsonb_build_object('basis', 'stale')) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native stale rejection lacks exact observed source';
      END IF;
      SELECT * INTO old_checkpoint FROM app.game_checkpoint cp
       WHERE cp.id = (rejection->>'originalCheckpointId')::uuid AND cp.game_id = native_game_id
         AND cp.context_id = native_context_id AND accepted_revision = (basis->>'revision')::numeric;
      SELECT * INTO observed_checkpoint FROM app.game_checkpoint cp
       WHERE cp.id = (rejection->>'observedCheckpointId')::uuid AND cp.game_id = native_game_id
         AND cp.context_id = native_context_id AND accepted_revision = (observed->>'revision')::numeric;
      IF old_checkpoint.id IS NULL OR observed_checkpoint.id IS NULL OR old_checkpoint.accepted_revision > observed_checkpoint.accepted_revision
       OR (old_checkpoint.id = observed_checkpoint.id AND rejection->'terminal' <> 'true'::jsonb)
       OR (rejection->'terminal' = 'true'::jsonb AND game_row.state = 'active')
       OR rejection IS DISTINCT FROM jsonb_build_object(
            'kind', 'stale-basis',
            'originalCheckpointId', old_checkpoint.id,
            'observedCheckpointId', observed_checkpoint.id,
            'observedBasis', observed,
            'terminal', rejection->'terminal'
          ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native stale rejection does not prove accepted history';
      END IF;
      PERFORM app.check_native_creator_frame(old_checkpoint.source_receipt_id);
      PERFORM app.check_native_creator_frame(observed_checkpoint.source_receipt_id);
      expected := expected || jsonb_build_object('rejectionSource', rejection);
    ELSE
      IF NOT app.native_player_prepared_is_valid(prepared, original, actor_id)
       OR prepared->>'version' IS DISTINCT FROM 'native-player-reject-v1'
       OR prepared->>'runtimeId' IS DISTINCT FROM opening.normalized_source->>'runtimeId'
       OR prepared->>'programSourceId' IS DISTINCT FROM opening.normalized_source->>'programSourceId'
       OR parent.response_payload IS DISTINCT FROM jsonb_build_object('status', 'fail', 'data', prepared->'errors') THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native rejection differs from native validation source';
      END IF;
      SELECT * INTO view_receipt FROM app.command_receipt WHERE id = (prepared->>'viewReceiptId')::uuid AND scope = 'native_view_v1' AND state = 'accepted';
      IF view_receipt.id IS NULL OR view_receipt.target_ref IS DISTINCT FROM native_game_id::text
       OR view_receipt.normalized_source->'basis' IS DISTINCT FROM basis
       OR view_receipt.normalized_source->>'viewerSeatId' IS DISTINCT FROM actor_id::text
       OR view_receipt.normalized_source->>'disclosure' IS DISTINCT FROM 'live' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native rejection has different issued View';
      END IF;
      PERFORM app.check_native_view_receipt(view_receipt.id);
    END IF;
  END IF;
  IF source IS DISTINCT FROM expected THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native terminal source has unrecognized fields';
  END IF;
END $function$;

-- 4. Atomic mana-and-cast batch RPC: executes 1..=33 contiguous steps (0..=32 activate-mana + 1 cast/activation)
--    in a single PostgreSQL transaction, rolling back all steps if any step does not succeed.
CREATE OR REPLACE FUNCTION app.submit_native_player_cast_batch(
  p_subject uuid,
  p_session uuid,
  p_grant uuid,
  p_epoch numeric,
  p_secret_ref text,
  p_steps jsonb
)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  step_count integer;
  step_idx integer;
  step_item jsonb;
  step_original jsonb;
  step_prepared jsonb;
  root_game text;
  root_context text;
  root_epoch text;
  root_rev numeric;
  root_view_id text;
  expected_rev numeric;
  action_kind text;
  last_ack jsonb;
  failed_ack jsonb;
BEGIN
  IF jsonb_typeof(p_steps) IS DISTINCT FROM 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
  END IF;
  step_count := jsonb_array_length(p_steps);
  IF step_count < 1 OR step_count > 33 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
  END IF;

  -- Pre-validate contiguous batch shape before mutating any rows.
  FOR step_idx IN 0..(step_count - 1) LOOP
    step_item := p_steps->step_idx;
    IF jsonb_typeof(step_item) IS DISTINCT FROM 'object'
     OR NOT (step_item ? 'original') OR NOT (step_item ? 'prepared') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
    END IF;
    step_original := step_item->'original';
    step_prepared := step_item->'prepared';
    IF NOT app.native_player_original_is_valid(step_original)
     OR jsonb_typeof(step_prepared) IS DISTINCT FROM 'object'
     OR step_prepared->>'version' IS DISTINCT FROM 'native-player-accept-v1' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
    END IF;
    action_kind := step_original->'action'->>'kind';
    IF step_idx < step_count - 1 THEN
      IF action_kind IS DISTINCT FROM 'activate-mana' THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
      END IF;
    ELSE
      IF action_kind NOT IN (
        'cast-untargeted',
        'cast-targeted',
        'cast-with-resources',
        'cast-face-down',
        'activate-ability',
        'activate-untargeted-ability'
      ) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
      END IF;
    END IF;

    IF step_idx = 0 THEN
      root_game := step_original->'basis'->>'gameId';
      root_context := step_original->'basis'->>'contextId';
      root_epoch := step_original->'basis'->>'epoch';
      root_rev := (step_original->'basis'->>'revision')::numeric;
      root_view_id := step_prepared->>'viewReceiptId';
      IF root_view_id IS NULL OR NOT app.native_uuid_is_canonical(root_view_id) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
      END IF;
    ELSE
      expected_rev := root_rev + step_idx;
      IF step_original->'basis'->>'gameId' IS DISTINCT FROM root_game
       OR step_original->'basis'->>'contextId' IS DISTINCT FROM root_context
       OR step_original->'basis'->>'epoch' IS DISTINCT FROM root_epoch
       OR (step_original->'basis'->>'revision')::numeric IS DISTINCT FROM expected_rev
       OR step_prepared->>'batchRootViewReceiptId' IS DISTINCT FROM root_view_id
       OR step_prepared->>'batchRootRevision' IS DISTINCT FROM root_rev::text THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid mana-and-cast batch'));
      END IF;
    END IF;
  END LOOP;

  -- Execute all steps atomically inside a savepoint so any failure rolls back all earlier mana taps.
  BEGIN
    FOR step_idx IN 0..(step_count - 1) LOOP
      step_item := p_steps->step_idx;
      step_prepared := step_item->'prepared';
      -- Preserve exact BO3 / anti-rope clock continuity across contiguous steps in the
      -- same transaction by refreshing each clock row's observed revision and remaining_ms
      -- from the locked match_clock rows after the preceding step committed.
      IF step_idx > 0 AND jsonb_typeof(step_prepared->'candidate'->'clocks') = 'array' THEN
        step_prepared := jsonb_set(
          step_prepared,
          '{candidate,clocks}',
          (
            SELECT COALESCE(jsonb_agg(
              CASE
                WHEN mc.id IS NOT NULL THEN
                  c_elem || jsonb_build_object(
                    'clockRevision', mc.clock_revision::text,
                    'remainingMs', mc.remaining_ms::text
                  )
                ELSE c_elem
              END
              ORDER BY ord
            ), '[]'::jsonb)
            FROM jsonb_array_elements(step_prepared->'candidate'->'clocks') WITH ORDINALITY AS t(c_elem, ord)
            LEFT JOIN app.match_clock mc
              ON mc.match_seat_id = (c_elem->>'seatId')::uuid
          ),
          false
        );
      END IF;
      last_ack := app.submit_native_player_command(
        p_subject,
        p_session,
        p_grant,
        p_epoch,
        p_secret_ref,
        step_item->'original',
        step_prepared
      );
      IF last_ack->>'status' IS DISTINCT FROM 'success' THEN
        failed_ack := last_ack;
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'native cast batch step rejected';
      END IF;
    END LOOP;
  EXCEPTION
    WHEN SQLSTATE 'SW005' THEN
      RETURN failed_ack;
  END;

  RETURN last_ack;
END $function$;

CREATE OR REPLACE FUNCTION app.submit_native_human_cast_batch(
  p_subject uuid,
  p_session uuid,
  p_steps jsonb
)
 RETURNS jsonb
 LANGUAGE sql
 SECURITY DEFINER
 SET search_path TO ''
AS $$
  SELECT app.submit_native_player_cast_batch(p_subject, p_session, NULL, NULL, NULL, p_steps)
$$;

CREATE OR REPLACE FUNCTION app.submit_native_controller_cast_batch(
  p_grant uuid,
  p_epoch numeric,
  p_secret_ref text,
  p_steps jsonb
)
 RETURNS jsonb
 LANGUAGE sql
 SECURITY DEFINER
 SET search_path TO ''
AS $$
  SELECT app.submit_native_player_cast_batch(NULL, NULL, p_grant, p_epoch, p_secret_ref, p_steps)
$$;

REVOKE ALL ON FUNCTION app.submit_native_player_cast_batch(uuid, uuid, uuid, numeric, text, jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION app.submit_native_human_cast_batch(uuid, uuid, jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION app.submit_native_controller_cast_batch(uuid, numeric, text, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.submit_native_human_cast_batch(uuid, uuid, jsonb) TO service_role;
GRANT EXECUTE ON FUNCTION app.submit_native_controller_cast_batch(uuid, numeric, text, jsonb) TO service_role;

COMMIT;
