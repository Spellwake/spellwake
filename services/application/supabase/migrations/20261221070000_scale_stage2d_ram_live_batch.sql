-- Stage 2D scalability migration: RAM-authoritative live match batch commits.
-- Allows the fenced native host owner (service_role) to execute active human-vs-human
-- moves in RAM with zero per-move DB/Storage I/O, then flush contiguous batches of
-- transitions atomically in ONE PostgreSQL transaction via app.commit_native_ram_batch,
-- preserving every command_receipt, game_checkpoint, game_event, activity fact, Elo,
-- quest, milestone, BO3 clock, and audit invariant.

BEGIN;

-- 1. Extend native_player_prepared_is_valid to permit host-fenced `ramAuthoritative: true`
--    preparations without a transient live `viewReceiptId`.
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
  has_ram boolean;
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
      'batchRootViewReceiptId', 'batchRootRevision', 'ramAuthoritative',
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
  has_ram := p_prepared ? 'ramAuthoritative';

  IF (CASE WHEN has_view THEN 1 ELSE 0 END)
   + (CASE WHEN has_batch_root THEN 1 ELSE 0 END)
   + (CASE WHEN has_ram THEN 1 ELSE 0 END) > 1 THEN
    RETURN false;
  ELSIF has_ram THEN
    IF jsonb_typeof(p_prepared->'ramAuthoritative') IS DISTINCT FROM 'boolean'
     OR (p_prepared->>'ramAuthoritative')::boolean IS DISTINCT FROM true THEN
      RETURN false;
    END IF;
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
    -- Viewless acceptance without ramAuthoritative is strictly limited to handle-free pass and concede.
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

-- 2. Mirror `ramAuthoritative: true` inside `check_native_commit_receipt` without relaxing
--    any non-RAM view-receipt invariant.
DO $patch_check$
DECLARE
  src text;
  marker text := $m$ELSIF original->'action'->>'kind' NOT IN ('pass', 'concede') THEN$m$;
  replacement text := $r$ELSIF prepared->>'ramAuthoritative' = 'true' THEN
        NULL;
      ELSIF original->'action'->>'kind' NOT IN ('pass', 'concede') THEN$r$;
BEGIN
  src := pg_get_functiondef('app.check_native_commit_receipt(uuid)'::regprocedure);
  IF strpos(src, marker) = 0 THEN
    RAISE EXCEPTION 'unexpected check_native_commit_receipt definition';
  END IF;
  IF strpos(src, 'ramAuthoritative') = 0 THEN
    EXECUTE replace(src, marker, replacement);
  END IF;
END $patch_check$;

-- 3. Service-role batched commit RPC for RAM-authoritative live matches.
--    Atomically commits 1..=128 contiguous human transitions under the verified host fence
--    in ONE single PostgreSQL transaction, refreshing BO3 clocks across steps and firing
--    all canonical game_checkpoint / game_event / activity / terminal handoff hooks.
CREATE OR REPLACE FUNCTION app.commit_native_ram_batch(
  p_game uuid,
  p_owner text,
  p_epoch numeric,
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
  actor_seat_id uuid;
  actor_account_id uuid;
  source jsonb;
  native_match_id uuid;
  parent app.command_receipt;
  child app.command_receipt;
  canonical jsonb;
  checkpoint_id uuid;
  normalized jsonb;
  ack jsonb;
  last_rev text;
  committed_count integer := 0;
  failed_reply jsonb;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native ram batch requires read committed retry';
  END IF;
  PERFORM pg_advisory_xact_lock_shared(hashtextextended('supply-population-cutoff-v1', 0));
  IF p_game IS NULL OR p_game = '00000000-0000-0000-0000-000000000000'::uuid
   OR p_owner IS NULL OR length(btrim(p_owner)) NOT BETWEEN 1 AND 256
   OR p_epoch IS NULL OR p_epoch::text !~ '^(0|[1-9][0-9]{0,77})$'
   OR jsonb_typeof(p_steps) IS DISTINCT FROM 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid'));
  END IF;
  step_count := jsonb_array_length(p_steps);
  IF step_count < 1 OR step_count > 128 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid'));
  END IF;

  SELECT g.match_id INTO native_match_id FROM app.game g WHERE g.id = p_game;
  IF native_match_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('game', 'unavailable'));
  END IF;

  BEGIN
    source := app.lock_native_game_source(p_game);
    IF p_owner IS DISTINCT FROM source->'native'->'operational'->>'ownerRef'
     OR p_epoch::text IS DISTINCT FROM source->'native'->'operational'->>'fenceEpoch' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('fence', 'stale or unavailable'));
    END IF;
    last_rev := source->'native'->'checkpoint'->>'acceptedRevision';

    FOR step_idx IN 0..(step_count - 1) LOOP
      step_item := p_steps->step_idx;
      IF jsonb_typeof(step_item) IS DISTINCT FROM 'object'
       OR NOT app.native_uuid_is_canonical(step_item->>'actorSeatId')
       OR NOT app.native_uuid_is_canonical(step_item->>'accountId')
       OR NOT (step_item ? 'original')
       OR NOT (step_item ? 'prepared') THEN
        failed_reply := jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid'));
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'invalid ram batch step envelope';
      END IF;
      actor_seat_id := (step_item->>'actorSeatId')::uuid;
      actor_account_id := (step_item->>'accountId')::uuid;
      step_original := step_item->'original';
      step_prepared := step_item->'prepared';

      IF NOT EXISTS (
        SELECT 1
          FROM app.match_seat s
         WHERE s.id = actor_seat_id
           AND s.match_id = native_match_id
           AND s.controller_kind = 'human'
           AND s.account_id = actor_account_id
           AND s.deck_accepted_at IS NOT NULL
      ) THEN
        failed_reply := jsonb_build_object('status', 'fail', 'data', jsonb_build_object('actor', 'unavailable'));
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'ram batch actor mismatch';
      END IF;

      IF NOT app.native_player_original_is_valid(step_original)
       OR (step_original->'basis'->>'gameId')::uuid IS DISTINCT FROM p_game THEN
        failed_reply := jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'invalid ram batch original';
      END IF;

      parent := app.begin_native_source_receipt(
        'native-seat:' || actor_seat_id::text,
        step_original->>'requestId',
        'native_player_v1',
        p_game,
        jsonb_build_object('actorSeatId', actor_seat_id, 'original', step_original),
        actor_account_id,
        NULL
      );
      IF parent.state <> 'pending' THEN
        IF parent.state = 'accepted' THEN
          last_rev := coalesce(parent.response_payload->'data'->>'revision', last_rev);
          CONTINUE;
        END IF;
        failed_reply := parent.response_payload;
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'ram batch step already rejected';
      END IF;

      -- Refresh observed clock revision and remaining_ms from locked match_clock rows across steps.
      IF jsonb_typeof(step_prepared->'candidate'->'clocks') = 'array' THEN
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

      IF NOT app.native_player_prepared_is_valid(step_prepared, step_original, actor_seat_id)
       OR step_prepared->>'version' IS DISTINCT FROM 'native-player-accept-v1'
       OR step_prepared->>'ramAuthoritative' IS DISTINCT FROM 'true'
       OR step_prepared->>'owner' IS DISTINCT FROM p_owner
       OR step_prepared->>'fenceEpoch' IS DISTINCT FROM p_epoch::text
       OR step_prepared->>'runtimeId' IS DISTINCT FROM source->'opening'->>'runtimeId'
       OR step_prepared->>'programSourceId' IS DISTINCT FROM source->'opening'->>'programSourceId'
       OR (
         step_prepared->'candidate'->>'eventSchemaRevision' IS DISTINCT FROM 'native-transition-v1'
         AND step_prepared->'candidate'->>'eventSchemaRevision' IS DISTINCT FROM 'native-transition-activity-v1'
         AND step_prepared->'candidate'->>'eventSchemaRevision' IS DISTINCT FROM 'native-transition-land-play-v1'
       ) THEN
        failed_reply := jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'invalid'));
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'invalid ram batch preparation';
      END IF;

      normalized := jsonb_build_object(
        'version', 'native-player-v1',
        'actorSeatId', actor_seat_id,
        'original', step_original,
        'prepared', step_prepared,
        'openingReceiptId', source->'opening'->>'receiptId',
        'childReceiptId', NULL,
        'acceptedCheckpointId', NULL
      );
      UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;

      child := app.claim_accept_host_candidate(
        p_game,
        p_owner,
        p_epoch,
        (step_original->'basis'->>'revision')::numeric,
        parent.id,
        step_prepared->'candidate'
      );
      IF child.state <> 'pending' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ram batch original has preexisting canonical child';
      END IF;

      canonical := app.apply_accept_host_candidate(
        child.id,
        p_game,
        p_owner,
        p_epoch,
        (step_original->'basis'->>'revision')::numeric,
        parent.id,
        step_prepared->'candidate'
      );
      IF canonical->>'status' IS DISTINCT FROM 'success' THEN
        failed_reply := canonical;
        RAISE EXCEPTION USING ERRCODE = 'SW005', MESSAGE = 'ram batch canonical step rejected';
      END IF;

      checkpoint_id := (canonical->'data'->>'resourceId')::uuid;
      last_rev := canonical->'data'->>'revision';
      normalized := normalized || jsonb_build_object(
        'childReceiptId', child.id,
        'acceptedCheckpointId', checkpoint_id
      );
      UPDATE app.command_receipt SET normalized_source = normalized WHERE id = parent.id;
      ack := app.finish_account_command(
        parent.id,
        true,
        jsonb_build_object(
          'requestId', step_original->>'requestId',
          'actorSeatId', actor_seat_id,
          'gameId', p_game,
          'contextId', step_original->'basis'->>'contextId',
          'epoch', step_original->'basis'->>'epoch',
          'revision', last_rev
        )
      );
      committed_count := committed_count + 1;
    END LOOP;
  EXCEPTION
    WHEN SQLSTATE 'SW005' THEN
      RETURN coalesce(failed_reply, jsonb_build_object('status', 'fail', 'data', jsonb_build_object('batch', 'rejected')));
    WHEN SQLSTATE 'SW002' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('game', 'unavailable'));
    WHEN check_violation THEN
      IF SQLERRM = 'request identity was used for different command terms' THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
      END IF;
      RAISE;
  END;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'gameId', p_game,
      'acceptedRevision', last_rev,
      'committedSteps', committed_count
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.commit_native_ram_batch(uuid, text, numeric, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.commit_native_ram_batch(uuid, text, numeric, jsonb) TO service_role;

COMMIT;
