-- Stage 2G: Eliminate per-row auth lookups in match read RPCs/RLS helpers,
-- index match(host_id), deduplicate remaining native receipt guards, and
-- avoid empty-array full-table scans in guard_retired_minimization.

BEGIN;

-- 1. Index match host lookups so read_my_matches can union human-seat matches
--    and host-only AI matches via btree indexes instead of scanning app.match.
CREATE INDEX IF NOT EXISTS match_host_id_idx
  ON app.match (host_id)
  WHERE host_id IS NOT NULL;

-- 2. Mark app.read_auth_session_authority STABLE (pure read-only lookup) so
--    PostgreSQL can reuse its result within a single SQL statement.
CREATE OR REPLACE FUNCTION app.read_auth_session_authority(p_subject uuid, p_session uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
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
END
$function$;

-- 3. Bind app.current_account_id() once per call in match read RLS helpers
--    instead of re-evaluating auth session authority up to 6 times per row.
CREATE OR REPLACE FUNCTION app.can_read_match(p_match uuid)
RETURNS boolean
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
BEGIN
  IF actor IS NULL OR p_match IS NULL THEN
    RETURN false;
  END IF;

  RETURN EXISTS (
    SELECT 1
    FROM app.match adm
    WHERE adm.id = p_match
      AND adm.started_at IS NOT NULL
      AND adm.accepted_release_id IS NOT NULL
  )
  AND (
    -- Seated human participant
    EXISTS (
      SELECT 1
      FROM app.match_seat seat
      WHERE seat.match_id = p_match
        AND seat.controller_kind = 'human'
        AND seat.account_id = actor
    )
    -- Non-seated Spectator Host of the owning unified event
    OR EXISTS (
      SELECT 1
      FROM app.match m
      JOIN app.event e ON e.id = m.event_id
      WHERE m.id = p_match
        AND e.host_account_id = actor
        AND e.host_is_spectator
        AND NOT EXISTS (
          SELECT 1
          FROM app.match_seat ms
          WHERE ms.match_id = m.id
            AND actor IN (ms.account_id, ms.sponsor_id)
        )
    )
    -- Host of a non-competitive all-AI match
    OR EXISTS (
      SELECT 1
      FROM app.match m
      WHERE m.id = p_match
        AND NOT m.competitive
        AND m.host_id = actor
        AND EXISTS (
          SELECT 1
          FROM app.match_seat ms
          WHERE ms.match_id = m.id
            AND ms.controller_kind = 'ai'
        )
        AND NOT EXISTS (
          SELECT 1
          FROM app.match_seat ms
          WHERE ms.match_id = m.id
            AND ms.controller_kind = 'human'
        )
    )
    -- Non-participant viewer authorized by match spectator policy
    OR EXISTS (
      SELECT 1
      FROM app.match_spectator_policy pol
      WHERE pol.match_id = p_match
        AND pol.allow_spectators
        AND NOT EXISTS (
          SELECT 1
          FROM app.match_seat ms
          WHERE ms.match_id = p_match
            AND actor IN (ms.account_id, ms.sponsor_id)
        )
    )
  );
END
$function$;

CREATE OR REPLACE FUNCTION app.is_my_history_match(p_match uuid)
RETURNS boolean
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
BEGIN
  IF actor IS NULL OR p_match IS NULL THEN
    RETURN false;
  END IF;

  RETURN EXISTS (
    SELECT 1
    FROM app.match_seat ms
    WHERE ms.match_id = p_match
      AND ms.controller_kind = 'human'
      AND ms.account_id = actor
  )
  OR EXISTS (
    SELECT 1
    FROM app.match m
    WHERE m.id = p_match
      AND m.host_id = actor
      AND NOT EXISTS (
        SELECT 1
        FROM app.match_seat ms
        WHERE ms.match_id = m.id
          AND ms.controller_kind = 'human'
      )
  );
END
$function$;

CREATE OR REPLACE FUNCTION app.my_match_deck_name(p_match uuid)
RETURNS text
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  deck_name text;
BEGIN
  IF actor IS NULL OR p_match IS NULL OR NOT app.can_read_match(p_match) THEN
    RETURN NULL;
  END IF;

  SELECT d.name
  INTO deck_name
  FROM app.match_seat s
  JOIN app.deck_revision r ON r.id = s.source_revision_id
  JOIN app.deck d ON d.id = r.deck_id AND d.account_id = s.account_id
  WHERE s.match_id = p_match
    AND s.account_id = actor
    AND s.controller_kind = 'human';

  RETURN deck_name;
END
$function$;

-- 4. Index-drive app.read_my_matches by the caller's own human seats and hosted
--    matches, preserving the exact intersection of participant_match_read RLS
--    and app.is_my_history_match while evaluating actor once.
CREATE OR REPLACE FUNCTION app.read_my_matches(p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  WITH candidate_matches AS (
    SELECT ms.match_id AS id
    FROM app.match_seat ms
    WHERE ms.controller_kind = 'human'
      AND ms.account_id = actor
      AND (p_after IS NULL OR ms.match_id > p_after)
    UNION
    SELECT m2.id
    FROM app.match m2
    WHERE m2.host_id = actor
      AND (p_after IS NULL OR m2.id > p_after)
  )
  SELECT coalesce(jsonb_agg(body ORDER BY id), '[]'::jsonb)
  INTO items
  FROM (
    SELECT
      m.id,
      jsonb_build_object(
        'id', m.id,
        'formatId', m.format_id,
        'profileId', m.profile_id,
        'mode', m.mode,
        'competitive', m.competitive,
        'structure', m.structure,
        'state', m.state,
        'revision', m.revision::text,
        'startedAt', m.started_at,
        'currentGameId', m.current_game_id,
        'reservedGameId', m.reserved_game_id,
        'availability', m.availability,
        'availabilityRevision', m.availability_revision::text
      ) AS body
    FROM candidate_matches cm
    JOIN app.match m ON m.id = cm.id
    WHERE m.started_at IS NOT NULL
      AND m.accepted_release_id IS NOT NULL
      AND (
        EXISTS (
          SELECT 1
          FROM app.match_seat ms
          WHERE ms.match_id = m.id
            AND ms.controller_kind = 'human'
            AND ms.account_id = actor
        )
        OR (
          m.host_id = actor
          AND NOT EXISTS (
            SELECT 1
            FROM app.match_seat ms
            WHERE ms.match_id = m.id
              AND ms.controller_kind = 'human'
          )
          AND (
            (
              NOT m.competitive
              AND EXISTS (
                SELECT 1
                FROM app.match_seat ms
                WHERE ms.match_id = m.id
                  AND ms.controller_kind = 'ai'
              )
            )
            OR EXISTS (
              SELECT 1
              FROM app.event e
              WHERE e.id = m.event_id
                AND e.host_account_id = actor
                AND e.host_is_spectator
                AND NOT EXISTS (
                  SELECT 1
                  FROM app.match_seat ms
                  WHERE ms.match_id = m.id
                    AND actor IN (ms.account_id, ms.sponsor_id)
                )
            )
            OR EXISTS (
              SELECT 1
              FROM app.match_spectator_policy pol
              WHERE pol.match_id = m.id
                AND pol.allow_spectators
                AND NOT EXISTS (
                  SELECT 1
                  FROM app.match_seat ms
                  WHERE ms.match_id = m.id
                    AND actor IN (ms.account_id, ms.sponsor_id)
                )
            )
          )
        )
      )
    ORDER BY m.id
    LIMIT p_limit
  ) page;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'id')::uuid;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('accountId', actor, 'items', items, 'nextCursor', cursor_id)
  );
END
$function$;

-- 5. Align app.read_match_metadata with sibling read_match_seats / read_match_games
--    so authorization runs once via app.can_read_match(p_match) instead of re-entering
--    RLS across five separate queries and app.my_match_deck_name.
CREATE OR REPLACE FUNCTION app.read_match_metadata(p_match uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  metadata jsonb;
  result jsonb;
  own_seat uuid;
  own_deck_name text;
  own_rating jsonb;
  result_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_match IS NULL
     OR p_match = '00000000-0000-0000-0000-000000000000'::uuid
     OR NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  SELECT jsonb_build_object(
    'id', m.id,
    'formatId', m.format_id,
    'profileId', m.profile_id,
    'mode', m.mode,
    'competitive', m.competitive,
    'structure', m.structure,
    'state', m.state,
    'revision', m.revision::text,
    'startedAt', m.started_at,
    'currentGameId', m.current_game_id,
    'reservedGameId', m.reserved_game_id,
    'availability', m.availability,
    'availabilityRevision', m.availability_revision::text
  )
  INTO metadata
  FROM app.match m
  WHERE m.id = p_match;

  SELECT s.id, d.name
  INTO own_seat, own_deck_name
  FROM app.match_seat s
  LEFT JOIN app.deck_revision r ON r.id = s.source_revision_id
  LEFT JOIN app.deck d ON d.id = r.deck_id AND d.account_id = s.account_id
  WHERE s.match_id = p_match
    AND s.controller_kind = 'human'
    AND s.account_id = actor;

  SELECT
    r.id,
    jsonb_build_object(
      'id', r.id,
      'outcome', r.outcome,
      'committedAt', r.committed_at,
      'rankingFormatId', r.ranking_format_id,
      'rankSequence', r.rank_sequence::text,
      'winnerSeatIds', r.winner_seat_ids,
      'terminalKind', r.terminal_kind
    )
  INTO result_id, result
  FROM app.match_result r
  WHERE r.match_id = p_match;

  IF own_seat IS NOT NULL AND result_id IS NOT NULL THEN
    SELECT jsonb_build_object(
      'before', c.rating_before::text,
      'delta', c.rating_delta::text,
      'after', c.rating_after::text
    )
    INTO own_rating
    FROM app.competitive_result c
    WHERE c.account_id = actor
      AND c.match_result_id = result_id
      AND c.rating_before IS NOT NULL
      AND c.rating_delta IS NOT NULL
      AND c.rating_after IS NOT NULL
    LIMIT 1;
  END IF;

  -- A spectator has no personal seat. Seat zero is only the viewing perspective.
  IF own_seat IS NULL THEN
    SELECT s.id INTO own_seat
    FROM app.match_seat s
    WHERE s.match_id = p_match
    ORDER BY s.seat_index
    LIMIT 1;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'match', metadata,
      'ownSeatId', own_seat,
      'result', result,
      'ownDeckName', own_deck_name,
      'ownRating', own_rating
    )
  );
END
$function$;

-- 6. Deduplicate native opening/view receipt triggers and nested creator/opening/view
--    checks within the same transaction mutation state via app.claim_deferred_guard_once.
CREATE OR REPLACE FUNCTION app.guard_native_opening_receipt()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
BEGIN
  IF app.claim_deferred_guard_once('opening_receipt', NEW.id) THEN
    PERFORM app.check_native_opening_receipt(NEW.id);
  END IF;
  RETURN NULL;
END
$function$;

CREATE OR REPLACE FUNCTION app.guard_native_view_receipt()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
BEGIN
  IF app.claim_deferred_guard_once('view_receipt', NEW.id) THEN
    PERFORM app.check_native_view_receipt(NEW.id);
  END IF;
  RETURN NULL;
END
$function$;

CREATE OR REPLACE FUNCTION app.check_native_opening_receipt(p_receipt uuid)
RETURNS void
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE parent app.command_receipt;child app.command_receipt;source jsonb;native_game_id uuid;native_context_id uuid;
BEGIN
 SELECT * INTO parent FROM app.command_receipt WHERE id=p_receipt AND scope='native_opening_v1';
 IF parent.id IS NULL THEN RETURN;END IF;
 source:=parent.normalized_source;
 IF jsonb_typeof(source) IS DISTINCT FROM 'object'
  OR EXISTS(SELECT 1 FROM unnest(ARRAY['version','matchId','gameId','owner','originalBasis','nativeEpoch','runtimeId','programSourceId','childReceiptId']) k WHERE jsonb_typeof(source->k) IS DISTINCT FROM 'string')
  OR jsonb_typeof(source->'opening') IS DISTINCT FROM 'object'
  OR EXISTS(SELECT 1 FROM jsonb_object_keys(source) k WHERE k NOT IN('version','matchId','gameId','owner','originalBasis','opening','nativeEpoch','runtimeId','programSourceId','childReceiptId'))
  OR source->>'originalBasis' !~ '^(0|[1-9][0-9]{0,77})$'
  OR parent.state<>'accepted' OR source->>'version' IS DISTINCT FROM 'native-opening-v1'
  OR source->>'gameId' IS DISTINCT FROM parent.target_ref
  OR parent.principal_key IS DISTINCT FROM 'native-opening:'||parent.target_ref
  OR parent.request_ref IS DISTINCT FROM parent.target_ref OR parent.account_id IS NOT NULL OR parent.controller_grant_id IS NOT NULL
  OR parent.payload_hash IS DISTINCT FROM app.auth_json_hash(source-'childReceiptId')
  OR NOT app.native_u64_is_canonical(source->>'nativeEpoch')
  OR source->>'runtimeId' !~ '^[0-9a-f]{64}$' OR source->>'programSourceId' !~ '^[0-9a-f]{64}$' THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native opening lacks exact original source';END IF;
 native_game_id:=(source->>'gameId')::uuid;native_context_id:=(source->'opening'->>'contextId')::uuid;
 IF NOT app.native_artifact_ref_is_valid(source->'opening'->>'snapshotRef',native_game_id,native_context_id,'initial')
  OR NOT app.native_artifact_ref_is_valid(source->'opening'->>'stateRef',native_game_id,native_context_id,'state')
  OR NOT app.native_artifact_ref_is_valid(source->'opening'->>'factsRef',native_game_id,native_context_id,'facts')
  OR NOT app.native_artifact_ref_is_valid(source->'opening'->>'eventRef',native_game_id,native_context_id,'event') THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native opening source artifacts have wrong scope';END IF;
 SELECT * INTO child FROM app.command_receipt WHERE id=(source->>'childReceiptId')::uuid;
 IF child.id IS NULL OR child.scope<>'game_opening_v1' OR child.state<>'accepted'
  OR child.principal_key IS DISTINCT FROM 'match-opening:'||(source->>'matchId')
  OR child.target_ref IS DISTINCT FROM native_game_id::text OR child.request_ref IS DISTINCT FROM native_game_id::text
  OR child.response_payload IS DISTINCT FROM parent.response_payload
  OR child.normalized_source->>'version' IS DISTINCT FROM 'game-opening-v1'
  OR child.normalized_source->>'matchId' IS DISTINCT FROM source->>'matchId'
  OR child.normalized_source->>'gameId' IS DISTINCT FROM native_game_id::text
  OR child.normalized_source->>'owner' IS DISTINCT FROM source->>'owner'
  OR(child.normalized_source-ARRAY['version','matchId','gameId','owner','clockValues']) IS DISTINCT FROM source->'opening'
  OR NOT EXISTS(SELECT 1 FROM app.game_context c JOIN app.game_checkpoint k ON k.context_id=c.id AND k.game_id=c.game_id
   WHERE c.id=native_context_id AND c.game_id=native_game_id AND k.accepted_revision=0 AND k.source_receipt_id=child.id
    AND c.snapshot_ref=source->'opening'->>'snapshotRef' AND c.context_revision=source->'opening'->>'contextRevision'
    AND k.private_state_ref=source->'opening'->>'stateRef' AND k.facts_ref=source->'opening'->>'factsRef') THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native opening differs from canonical accepted child';END IF;
 IF app.claim_deferred_guard_once('creator_frame', child.id) THEN
  PERFORM app.check_native_creator_frame(child.id);
 END IF;
END
$function$;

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
  IF app.claim_deferred_guard_once('opening_receipt', opening.id) THEN
    PERFORM app.check_native_opening_receipt(opening.id);
  END IF;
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
    IF app.claim_deferred_guard_once('creator_frame', child.id) THEN
      PERFORM app.check_native_creator_frame(child.id);
    END IF;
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
        IF app.claim_deferred_guard_once('view_receipt', view_receipt.id) THEN
          PERFORM app.check_native_view_receipt(view_receipt.id);
        END IF;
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
        IF app.claim_deferred_guard_once('view_receipt', view_receipt.id) THEN
          PERFORM app.check_native_view_receipt(view_receipt.id);
        END IF;
      ELSIF prepared->>'ramAuthoritative' = 'true' THEN
        NULL;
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
        IF app.claim_deferred_guard_once('view_receipt', view_receipt.id) THEN
          PERFORM app.check_native_view_receipt(view_receipt.id);
        END IF;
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
      IF app.claim_deferred_guard_once('creator_frame', old_checkpoint.source_receipt_id) THEN
        PERFORM app.check_native_creator_frame(old_checkpoint.source_receipt_id);
      END IF;
      IF app.claim_deferred_guard_once('creator_frame', observed_checkpoint.source_receipt_id) THEN
        PERFORM app.check_native_creator_frame(observed_checkpoint.source_receipt_id);
      END IF;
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
      IF app.claim_deferred_guard_once('view_receipt', view_receipt.id) THEN
        PERFORM app.check_native_view_receipt(view_receipt.id);
      END IF;
    END IF;
  END IF;
  IF source IS DISTINCT FROM expected THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native terminal source has unrecognized fields';
  END IF;
END
$function$;

-- 7. Eliminate unconditional 4-way UNION / app.room sequential scans in
--    app.guard_retired_minimization when bindings/rooms/custom cards are empty
--    and short-circuit system writes that carry no account actor.
CREATE OR REPLACE FUNCTION app.guard_retired_minimization()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actors uuid[] := '{}'::uuid[];
  bindings uuid[] := '{}'::uuid[];
  rooms uuid[] := '{}'::uuid[];
  custom_cards uuid[] := '{}'::uuid[];
  custom_revisions uuid[] := '{}'::uuid[];
  a app.account;
  additional uuid[];
  source_principal text;
BEGIN
  IF TG_OP = 'DELETE' AND TG_TABLE_NAME IN ('profile', 'notification', 'friendship') THEN RETURN NULL; END IF;
  IF TG_TABLE_NAME = 'account' THEN
    IF TG_OP <> 'DELETE' AND NEW.id IS NOT NULL THEN actors := array_append(actors, NEW.id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.id IS NOT NULL THEN actors := array_append(actors, OLD.id); END IF;
  ELSIF TG_TABLE_NAME IN ('profile', 'deck', 'purchase', 'cosmetic_grant', 'patreon_membership', 'rank', 'queue_entry', 'command_receipt', 'custom_card') THEN
    IF TG_OP <> 'DELETE' AND NEW.account_id IS NOT NULL THEN actors := array_append(actors, NEW.account_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.account_id IS NOT NULL THEN actors := array_append(actors, OLD.account_id); END IF;
    IF TG_TABLE_NAME = 'command_receipt' THEN
      IF TG_OP <> 'DELETE' AND NEW.scope IN ('account_resource_cleanup_v1', 'account_resource_ack_v1') THEN source_principal := NEW.principal_key;
      ELSIF TG_OP <> 'INSERT' AND OLD.scope IN ('account_resource_cleanup_v1', 'account_resource_ack_v1') THEN source_principal := OLD.principal_key; END IF;
      IF source_principal IS NOT NULL THEN
        IF source_principal !~ '^account-resources:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'resource source principal is malformed';
        END IF;
        actors := array_append(actors, substr(source_principal, length('account-resources:') + 1)::uuid);
      END IF;
    END IF;
  ELSIF TG_TABLE_NAME = 'custom_card_revision' THEN
    IF TG_OP <> 'DELETE' AND NEW.custom_card_id IS NOT NULL THEN custom_cards := array_append(custom_cards, NEW.custom_card_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.custom_card_id IS NOT NULL THEN custom_cards := array_append(custom_cards, OLD.custom_card_id); END IF;
  ELSIF TG_TABLE_NAME = 'custom_card_revision_art' THEN
    IF TG_OP <> 'DELETE' AND NEW.revision_id IS NOT NULL THEN custom_revisions := array_append(custom_revisions, NEW.revision_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.revision_id IS NOT NULL THEN custom_revisions := array_append(custom_revisions, OLD.revision_id); END IF;
  ELSIF TG_TABLE_NAME = 'notification' THEN
    IF TG_OP <> 'DELETE' AND NEW.recipient_id IS NOT NULL THEN actors := array_append(actors, NEW.recipient_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.recipient_id IS NOT NULL THEN actors := array_append(actors, OLD.recipient_id); END IF;
  ELSIF TG_TABLE_NAME = 'friendship' THEN
    IF TG_OP <> 'DELETE' THEN
      IF NEW.account_low_id IS NOT NULL THEN actors := array_append(actors, NEW.account_low_id); END IF;
      IF NEW.account_high_id IS NOT NULL THEN actors := array_append(actors, NEW.account_high_id); END IF;
    END IF;
    IF TG_OP <> 'INSERT' THEN
      IF OLD.account_low_id IS NOT NULL THEN actors := array_append(actors, OLD.account_low_id); END IF;
      IF OLD.account_high_id IS NOT NULL THEN actors := array_append(actors, OLD.account_high_id); END IF;
    END IF;
  ELSIF TG_TABLE_NAME = 'controller_grant' THEN
    IF TG_OP <> 'DELETE' AND NEW.binding_id IS NOT NULL THEN bindings := array_append(bindings, NEW.binding_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.binding_id IS NOT NULL THEN bindings := array_append(bindings, OLD.binding_id); END IF;
  ELSIF TG_TABLE_NAME = 'ai_runner_binding' THEN
    IF TG_OP <> 'DELETE' AND NEW.id IS NOT NULL THEN bindings := array_append(bindings, NEW.id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.id IS NOT NULL THEN bindings := array_append(bindings, OLD.id); END IF;
  ELSIF TG_TABLE_NAME = 'room' THEN
    IF TG_OP <> 'DELETE' AND NEW.host_id IS NOT NULL THEN actors := array_append(actors, NEW.host_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.host_id IS NOT NULL THEN actors := array_append(actors, OLD.host_id); END IF;
  ELSIF TG_TABLE_NAME IN ('room_slot', 'match_seat') THEN
    IF TG_OP <> 'DELETE' THEN
      IF NEW.account_id IS NOT NULL THEN actors := array_append(actors, NEW.account_id); END IF;
      IF NEW.sponsor_id IS NOT NULL THEN actors := array_append(actors, NEW.sponsor_id); END IF;
    END IF;
    IF TG_OP <> 'INSERT' THEN
      IF OLD.account_id IS NOT NULL THEN actors := array_append(actors, OLD.account_id); END IF;
      IF OLD.sponsor_id IS NOT NULL THEN actors := array_append(actors, OLD.sponsor_id); END IF;
    END IF;
    IF TG_TABLE_NAME = 'room_slot' THEN
      IF TG_OP <> 'DELETE' AND NEW.room_id IS NOT NULL THEN rooms := array_append(rooms, NEW.room_id); END IF;
      IF TG_OP <> 'INSERT' AND OLD.room_id IS NOT NULL THEN rooms := array_append(rooms, OLD.room_id); END IF;
    ELSE
      SELECT COALESCE(array_agg(room_id) FILTER (WHERE room_id IS NOT NULL), '{}'::uuid[]) INTO rooms
      FROM app.match
      WHERE id IN (CASE WHEN TG_OP <> 'DELETE' THEN NEW.match_id END, CASE WHEN TG_OP <> 'INSERT' THEN OLD.match_id END);
    END IF;
  END IF;

  IF cardinality(bindings) > 0 THEN
    SELECT COALESCE(array_agg(DISTINCT account_id ORDER BY account_id), '{}'::uuid[]) INTO additional
    FROM (
      SELECT slot.sponsor_id AS account_id
      FROM app.ai_runner_binding b
      JOIN app.room_slot slot ON slot.id = b.room_slot_id
      WHERE b.id = ANY(bindings) AND slot.sponsor_id IS NOT NULL
      UNION
      SELECT room.host_id AS account_id
      FROM app.ai_runner_binding b
      JOIN app.room_slot slot ON slot.id = b.room_slot_id
      JOIN app.room room ON room.id = slot.room_id
      WHERE b.id = ANY(bindings) AND room.host_id IS NOT NULL
    ) ids;
    IF cardinality(additional) > 0 THEN
      actors := actors || additional;
    END IF;
  END IF;

  IF cardinality(rooms) > 0 THEN
    SELECT COALESCE(array_agg(DISTINCT room.host_id ORDER BY room.host_id), '{}'::uuid[]) INTO additional
    FROM app.room room
    WHERE room.id = ANY(rooms) AND room.host_id IS NOT NULL;
    IF cardinality(additional) > 0 THEN
      actors := actors || additional;
    END IF;
  END IF;

  IF cardinality(custom_cards) > 0 THEN
    SELECT COALESCE(array_agg(DISTINCT c.account_id ORDER BY c.account_id), '{}'::uuid[]) INTO additional
    FROM app.custom_card c
    WHERE c.id = ANY(custom_cards) AND c.account_id IS NOT NULL;
    IF cardinality(additional) > 0 THEN
      actors := actors || additional;
    END IF;
  END IF;

  IF cardinality(custom_revisions) > 0 THEN
    SELECT COALESCE(array_agg(DISTINCT c.account_id ORDER BY c.account_id), '{}'::uuid[]) INTO additional
    FROM app.custom_card_revision cr
    JOIN app.custom_card c ON c.id = cr.custom_card_id
    WHERE cr.id = ANY(custom_revisions) AND c.account_id IS NOT NULL;
    IF cardinality(additional) > 0 THEN
      actors := actors || additional;
    END IF;
  END IF;

  IF cardinality(actors) = 0 THEN
    RETURN NULL;
  END IF;

  FOR a IN SELECT * FROM app.account WHERE id = ANY(actors) ORDER BY id FOR KEY SHARE LOOP
    IF a.state = 'deleted' AND EXISTS (
      SELECT 1 FROM app.command_receipt source
      WHERE source.account_id = a.id
        AND source.principal_key = 'human:' || a.id::text
        AND source.scope = 'account_retirement_v1'
        AND source.request_ref = a.id::text
        AND source.normalized_source->>'version' IN ('account-minimization-v2', 'account-minimization-v3')
    ) THEN
      IF current_setting('transaction_isolation') <> 'read committed' THEN
        RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'minimized source changes require read committed retry';
      END IF;
      IF (app.read_account_retirement_proof(a.id, a.retirement_operation_id)).id IS NULL THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'retired personal rows and credential work set must retain exact minimization proof';
      END IF;
    END IF;
  END LOOP;
  RETURN NULL;
END
$function$;

COMMIT;
