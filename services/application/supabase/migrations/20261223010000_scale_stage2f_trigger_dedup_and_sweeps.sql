-- Stage 2F: Deduplicate DEFERRABLE INITIALLY DEFERRED invariant triggers within
-- the exact same transaction mutation state, eliminate PK `id::text` sequential
-- scans on hot receipts/handoffs, add missing match/game/handoff indexes, and
-- optimize the quest/milestone pg_cron activity sweeps.

BEGIN;

-- Safe canonical UUID parser so lookups against UUID PKs can use btree indexes
-- instead of `id::text = ref` sequential scans.
CREATE OR REPLACE FUNCTION app.try_parse_uuid(p_text text)
RETURNS uuid
LANGUAGE sql
IMMUTABLE
STRICT
PARALLEL SAFE
SET search_path = ''
AS $$
  SELECT CASE
    WHEN p_text ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
    THEN p_text::uuid
    ELSE NULL
  END;
$$;
REVOKE ALL ON FUNCTION app.try_parse_uuid(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Compute a strictly monotonic per-transaction mutation counter across all
-- match/game/receipt/handoff tables using PostgreSQL's in-RAM xact tuple stats.
-- Any INSERT/UPDATE/DELETE anywhere in this set (even inside a DO block between
-- two SET CONSTRAINTS ALL IMMEDIATE calls) increments the counter and invalidates
-- any previously claimed guard key; ROLLBACK TO SAVEPOINT automatically reverts
-- the transaction-local GUC set via set_config(..., true).
CREATE OR REPLACE FUNCTION app.claim_deferred_guard_once(p_guard text, p_target uuid)
RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  xid xid8;
  mut_seq bigint;
  sig text;
  setting_name text;
  existing text;
  needle text;
BEGIN
  IF p_target IS NULL THEN
    RETURN true;
  END IF;
  -- Read-only queries / unassigned transactions never allocate an XID or cache.
  xid := pg_catalog.pg_current_xact_id_if_assigned();
  IF xid IS NULL THEN
    RETURN true;
  END IF;
  mut_seq :=
      pg_catalog.pg_stat_get_xact_tuples_inserted('app.match'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.match'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.match'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_context'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_context'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_context'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_checkpoint'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_checkpoint'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_checkpoint'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_activity_fact'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_activity_fact'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_activity_fact'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.game_participation'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.game_participation'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.game_participation'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.command_receipt'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.command_receipt'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.command_receipt'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.durable_handoff'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.durable_handoff'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.durable_handoff'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.match_seat'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.match_seat'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.match_seat'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.match_clock'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.match_clock'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.match_clock'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.between_game_decision'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.between_game_decision'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.between_game_decision'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.match_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.match_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.match_result'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.operational_state'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.operational_state'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.operational_state'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.room'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.room'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.room'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.room_slot'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.room_slot'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.room_slot'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.controller_grant'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.controller_grant'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.controller_grant'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.event'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_inserted('app.event_participant'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_updated('app.event_participant'::regclass)
    + pg_catalog.pg_stat_get_xact_tuples_deleted('app.event_participant'::regclass);

  sig := xid::text || ':' || mut_seq::text;
  setting_name := 'app.dg_' || p_guard;
  existing := pg_catalog.current_setting(setting_name, true);
  needle := ',' || p_target::text || ',';

  IF existing IS NOT NULL AND pg_catalog.starts_with(existing, sig || '|') THEN
    IF pg_catalog.strpos(existing, needle) > 0 THEN
      RETURN false;
    END IF;
    -- Bound GUC length on massive batch transactions; fall back to running check.
    IF pg_catalog.length(existing) < 16384 THEN
      PERFORM pg_catalog.set_config(setting_name, existing || p_target::text || ',', true);
    END IF;
    RETURN true;
  END IF;

  PERFORM pg_catalog.set_config(setting_name, sig || '|,' || p_target::text || ',', true);
  RETURN true;
END;
$$;
REVOKE ALL ON FUNCTION app.claim_deferred_guard_once(text, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 1. Deduplicate `guard_native_creator_rows` so multi-row commits (opening,
--    RAM batch flushes) verify each game's storage and each creator frame ONCE
--    at the final transaction mutation state instead of O(K * N) times.
CREATE OR REPLACE FUNCTION app.guard_native_creator_rows()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  target_game uuid;
  source uuid;
  parent uuid;
  expected_parent uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native creator mutations require read committed retry';
  END IF;

  IF TG_TABLE_NAME = 'command_receipt' THEN
    -- Reload after pending->accepted stages; NEW may be the earlier row version.
    IF EXISTS (
      SELECT 1 FROM app.command_receipt r
      WHERE r.id = NEW.id AND r.state = 'accepted'
        AND ((r.scope = 'host_candidate_v1' AND r.principal_key = 'host:' || r.target_ref)
          OR (r.scope = 'game_opening_v1' AND r.principal_key LIKE 'match-opening:%'))
    ) THEN
      IF app.claim_deferred_guard_once('creator_frame', NEW.id) THEN
        PERFORM app.check_native_creator_frame(NEW.id);
      END IF;
    END IF;
    RETURN NULL;
  ELSIF TG_TABLE_NAME = 'match' THEN
    FOR target_game IN SELECT id FROM app.game WHERE match_id = NEW.id ORDER BY game_index LOOP
      IF app.claim_deferred_guard_once('game_storage', target_game) THEN
        PERFORM app.check_native_game_storage(target_game);
      END IF;
    END LOOP;
    RETURN NULL;
  ELSIF TG_TABLE_NAME = 'game' THEN
    target_game := NEW.id;
  ELSE
    target_game := NEW.game_id;
  END IF;

  SELECT match_id INTO expected_parent FROM app.game WHERE id = target_game;
  PERFORM id FROM app.match WHERE id = expected_parent FOR NO KEY UPDATE;
  SELECT match_id INTO parent FROM app.game WHERE id = target_game FOR SHARE;
  IF parent IS DISTINCT FROM expected_parent THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'native source parent changed before creator fence';
  END IF;

  IF TG_TABLE_NAME IN ('game_checkpoint', 'game_event') THEN
    source := NEW.source_receipt_id;
  ELSIF TG_TABLE_NAME = 'game_activity_fact' THEN
    SELECT source_receipt_id INTO source FROM app.game_event WHERE id = NEW.source_event_id;
  ELSIF TG_TABLE_NAME = 'game_result' THEN
    SELECT source_receipt_id INTO source FROM app.game_event WHERE id = NEW.source_event_id;
  ELSIF TG_TABLE_NAME = 'game_participation' THEN
    SELECT event.source_receipt_id INTO source
    FROM app.game_result result
    JOIN app.game_event event ON event.id = result.source_event_id
    WHERE result.game_id = target_game;
  END IF;

  IF TG_TABLE_NAME NOT IN ('game', 'game_context') THEN
    IF source IS NULL AND EXISTS (
      SELECT 1 FROM app.match
      WHERE id = parent AND room_id IS NOT NULL AND started_at IS NOT NULL AND accepted_release_id IS NOT NULL
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified native row requires its actual creator receipt';
    END IF;
    IF source IS NOT NULL AND app.claim_deferred_guard_once('creator_frame', source) THEN
      PERFORM app.check_native_creator_frame(source);
    END IF;
  END IF;

  IF app.claim_deferred_guard_once('game_storage', target_game) THEN
    PERFORM app.check_native_game_storage(target_game);
  END IF;
  RETURN NULL;
END
$function$;

-- Also deduplicate creator-frame re-checks inside `check_native_game_storage`
-- when called at the exact same transaction mutation state.
CREATE OR REPLACE FUNCTION app.check_native_game_storage(p_game uuid)
RETURNS void
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  g app.game;
  m app.match;
  source uuid;
BEGIN
  SELECT * INTO g FROM app.game WHERE id = p_game;
  SELECT * INTO m FROM app.match WHERE id = g.match_id;
  IF g.id IS NULL THEN
    RETURN;
  END IF;
  IF m.room_id IS NOT NULL AND m.started_at IS NOT NULL AND m.accepted_release_id IS NOT NULL THEN
    IF NOT EXISTS (SELECT 1 FROM app.game_context WHERE game_id = g.id)
       AND g.state IN ('reserved', 'canceled') THEN
      RETURN;
    END IF;
    IF EXISTS (
      SELECT 1
      FROM app.game_checkpoint checkpoint
      JOIN app.match_clock clock ON true
      JOIN app.match_seat seat ON seat.id = clock.match_seat_id
      WHERE checkpoint.game_id = g.id
        AND seat.match_id = m.id
        AND checkpoint.clock_revision > clock.clock_revision
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'persisted native checkpoint cannot outrun the actual match clock basis';
    END IF;
    IF (SELECT count(*) FROM app.game_checkpoint WHERE game_id = g.id) <> g.accepted_revision + 1
       OR EXISTS (
         SELECT 1 FROM app.game_checkpoint
         WHERE game_id = g.id AND (source_receipt_id IS NULL OR accepted_revision > g.accepted_revision)
       )
       OR EXISTS (
         SELECT 1 FROM app.game_event
         WHERE game_id = g.id AND (source_receipt_id IS NULL OR accepted_revision > g.accepted_revision)
       ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified native history requires all creator receipts and no future checkpoint/event poison';
    END IF;
  END IF;
  FOR source IN
    SELECT source_receipt_id FROM app.game_checkpoint WHERE game_id = g.id AND source_receipt_id IS NOT NULL
    UNION
    SELECT source_receipt_id FROM app.game_event WHERE game_id = g.id AND source_receipt_id IS NOT NULL
  LOOP
    IF app.claim_deferred_guard_once('creator_frame', source) THEN
      PERFORM app.check_native_creator_frame(source);
    END IF;
  END LOOP;
END
$function$;

-- Eliminate PK `id::text = ...` sequential scans on app.game and
-- app.command_receipt inside `check_native_creator_frame` (called on every
-- read_native_game_source and every native commit).
CREATE OR REPLACE FUNCTION app.check_native_creator_frame(p_source uuid)
RETURNS void
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE source app.command_receipt; g app.game; m app.match; cp app.game_checkpoint; ctx app.game_context; event app.game_event; outcome app.game_result; body jsonb; expected jsonb; original jsonb; item jsonb; terminal jsonb; fact app.game_activity_fact; participant app.game_participation; seat app.match_seat; ordinal bigint; first_sequence numeric; revision numeric; is_opening boolean; clock_values jsonb; requested_timeout jsonb; projected_timeout jsonb;
BEGIN
 SELECT * INTO source FROM app.command_receipt WHERE id=p_source;
 IF source.id IS NULL THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native creator is unavailable';END IF;
 is_opening:=source.scope='game_opening_v1';
 IF NOT ((is_opening AND source.principal_key LIKE 'match-opening:%') OR (source.scope='host_candidate_v1' AND source.principal_key LIKE 'host:%')) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native creator family is unavailable';END IF;
 IF source.state<>'accepted' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native frame creator must be accepted';END IF;
 SELECT * INTO g FROM app.game WHERE id = app.try_parse_uuid(source.target_ref);
 SELECT * INTO m FROM app.match WHERE id=g.match_id;
 SELECT * INTO cp FROM app.game_checkpoint WHERE source_receipt_id=source.id;
 SELECT * INTO ctx FROM app.game_context WHERE id=cp.context_id;
 IF g.id IS NULL OR m.id IS NULL OR (SELECT count(*) FROM app.game_checkpoint WHERE source_receipt_id=source.id)<>1 OR cp.game_id IS DISTINCT FROM g.id OR ctx.game_id IS DISTINCT FROM g.id OR source.normalized_source->>'gameId' IS DISTINCT FROM g.id::text OR source.normalized_source->>'matchId' IS DISTINCT FROM m.id::text OR cp.accepted_revision>g.accepted_revision THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native frame requires one actual same-game checkpoint';END IF;
 clock_values:=CASE WHEN is_opening THEN source.normalized_source->'clockValues' ELSE source.normalized_source->'after' END;
 IF jsonb_typeof(clock_values) IS DISTINCT FROM 'array' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native checkpoint requires its creator clock snapshot';END IF;
 IF jsonb_array_length(clock_values)=0 OR jsonb_array_length(clock_values)<>(SELECT count(*) FROM app.match_seat WHERE match_id=m.id) OR (SELECT count(DISTINCT value->>'seatId') FROM jsonb_array_elements(clock_values))<>jsonb_array_length(clock_values) OR EXISTS(SELECT 1 FROM jsonb_array_elements(clock_values) value WHERE value->>'clockRevision' IS DISTINCT FROM cp.clock_revision::text OR NOT EXISTS(SELECT 1 FROM app.match_seat WHERE id = app.try_parse_uuid(value->>'seatId') AND match_id=m.id)) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='checkpoint clock revision must match its exact complete creator snapshot';END IF;
 IF is_opening THEN
 original:=jsonb_build_object('contextId',source.normalized_source->'contextId','snapshotRef',source.normalized_source->'snapshotRef','contextRevision',source.normalized_source->'contextRevision','stateRef',source.normalized_source->'stateRef','factsRef',source.normalized_source->'factsRef','eventRef',source.normalized_source->'eventRef','qualificationRef',source.normalized_source->'qualificationRef');
 IF source.normalized_source ? 'eventSchemaRevision' THEN
  IF source.normalized_source->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-v1"'::jsonb THEN
   RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='invalid opening creator event schema';END IF;
  original:=original||jsonb_build_object('eventSchemaRevision',source.normalized_source->'eventSchemaRevision');
 END IF;
 IF source.normalized_source ? 'clockObservation' THEN
  original:=original||jsonb_build_object('clockObservation',source.normalized_source->'clockObservation');
  item:=original->'clockObservation';
  IF jsonb_typeof(item) IS DISTINCT FROM 'object' OR item->'reason' IS DISTINCT FROM '"native_decision"'::jsonb
   OR item->'acceptedRevision' IS DISTINCT FROM '"0"'::jsonb OR jsonb_typeof(item->'seatId') IS DISTINCT FROM 'string'
   OR item->>'proofRef' IS DISTINCT FROM cp.private_state_ref
   OR EXISTS(SELECT 1 FROM jsonb_object_keys(item) k WHERE k NOT IN('reason','seatId','acceptedRevision','proofRef'))
   OR NOT EXISTS(SELECT 1 FROM app.match_seat s WHERE s.match_id=m.id AND s.id = app.try_parse_uuid(item->>'seatId')) THEN
   RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='opening creator requires exact bound decision source';END IF;
 END IF;
 IF EXISTS(SELECT 1 FROM jsonb_array_elements(clock_values) value JOIN app.match_seat s ON s.id = app.try_parse_uuid(value->>'seatId') JOIN app.match_clock bank ON bank.match_seat_id=s.id
  WHERE value->'paused' IS DISTINCT FROM to_jsonb(NOT(bank.policy_ref='bo3-overall-bank-v1' AND coalesce(s.id::text=original->'clockObservation'->>'seatId',false)))
   OR(value->'paused'='false'::jsonb AND (value->>'remainingMs')::numeric<=0)) THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='opening clock snapshot must preserve exact initial waiting eligibility';END IF;
 expected:=jsonb_build_object('match' ,m.id,'game',g.id,'owner',source.normalized_source->>'owner','opening',original);
 SELECT * INTO event FROM app.game_event WHERE source_receipt_id=source.id;
 IF source.principal_key IS DISTINCT FROM 'match-opening:'||m.id::text OR source.request_ref IS DISTINCT FROM g.id::text OR source.payload_hash IS DISTINCT FROM app.auth_json_hash(expected) OR source.normalized_source->>'version' IS DISTINCT FROM 'game-opening-v1' OR source.normalized_source->>'owner' IS NULL OR ctx.id::text IS DISTINCT FROM original->>'contextId' OR cp.accepted_revision<>0 OR cp.private_state_ref IS DISTINCT FROM original->>'stateRef' OR cp.facts_ref IS DISTINCT FROM original->>'factsRef' OR ctx.snapshot_ref IS DISTINCT FROM original->>'snapshotRef' OR ctx.context_revision IS DISTINCT FROM original->>'contextRevision' OR source.response_payload->'data'->>'resourceId' IS DISTINCT FROM g.id::text OR source.response_payload->'data'->>'contextId' IS DISTINCT FROM ctx.id::text
 OR (SELECT count(*) FROM app.game_event WHERE source_receipt_id=source.id)<>1 OR event.game_id IS DISTINCT FROM g.id OR event.context_id IS DISTINCT FROM ctx.id OR event.sequence<>0 OR event.accepted_revision<>0 OR event.private_payload_ref IS DISTINCT FROM original->>'eventRef' OR EXISTS(SELECT 1 FROM app.game_activity_fact WHERE source_event_id=event.id) OR EXISTS(SELECT 1 FROM app.game_result WHERE source_event_id=event.id) OR EXISTS(SELECT 1 FROM app.game_participation WHERE game_id=g.id AND accepted_revision=0) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='opening frame differs from its exact accepted source';END IF;
 RETURN;
 END IF;
 body:=source.normalized_source->'candidate';revision:=cp.accepted_revision;
 IF body ? 'eventSchemaRevision' AND (body->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-v1"'::jsonb AND body->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-activity-v1"'::jsonb AND body->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-land-play-v1"'::jsonb) THEN
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='invalid candidate creator event schema';END IF;
 IF body->>'eventSchemaRevision' = 'native-transition-land-play-v1' THEN
  IF NOT EXISTS (
   SELECT 1 FROM app.command_receipt AS player
   JOIN app.match_seat AS actor ON actor.match_id=m.id
    AND player.principal_key='native-seat:'||actor.id::text
   WHERE player.id = app.try_parse_uuid(source.request_ref) AND player.scope='native_player_v1'
    AND player.target_ref=g.id::text AND player.state IN ('pending','accepted')
    AND player.normalized_source->>'actorSeatId'=actor.id::text
    AND player.normalized_source->'original'->'action'->>'kind'='play-land'
    AND player.payload_hash=app.auth_json_hash(jsonb_build_object('actorSeatId',actor.id,'original',player.normalized_source->'original'))
    AND player.normalized_source->'prepared'->'candidate'=body
    AND ((actor.controller_kind='ai' AND player.controller_grant_id IS NOT NULL AND body->'facts'='[]'::jsonb)
     OR (actor.controller_kind='human' AND player.account_id=actor.account_id AND body->'facts'=jsonb_build_array(
      jsonb_build_object('eventIndex','0','accountId',actor.account_id,'kind','native:land-play','revision','native-land-play-v1','value','1'))))
  ) OR jsonb_array_length(body->'events')<>1 THEN
   RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='land play requires the exact player original and attributed fact';END IF;
 END IF;
 IF body->'eventSchemaRevision' = '"native-transition-activity-v1"'::jsonb THEN
  IF jsonb_typeof(body->'events') IS DISTINCT FROM 'array' OR jsonb_typeof(body->'facts') IS DISTINCT FROM 'array' THEN
   RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid native activity arrays';END IF;
  IF jsonb_array_length(body->'events')<>1 OR jsonb_array_length(body->'facts')>4096 THEN
   RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid native activity event count';END IF;
  FOR item IN SELECT value FROM jsonb_array_elements(body->'facts') LOOP
   IF jsonb_typeof(item) IS DISTINCT FROM 'object'
    OR item->'eventIndex' IS DISTINCT FROM '"0"'::jsonb
    OR (item->'kind' IS DISTINCT FROM '"native:cast-red-or-green"'::jsonb AND item->'kind' IS DISTINCT FROM '"native:cast-black-or-green"'::jsonb)
    OR item->'revision' IS DISTINCT FROM '"native-cast-colors-v1"'::jsonb
    OR jsonb_typeof(item->'value') IS DISTINCT FROM 'string' OR item->>'value' !~ '^[1-9][0-9]{0,19}$'
    OR NOT EXISTS(SELECT 1 FROM app.match_seat s WHERE s.match_id=m.id AND s.controller_kind='human' AND s.account_id::text=item->>'accountId') THEN
    RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='invalid native cast activity fact';END IF;
   IF (item->>'value')::numeric>18446744073709551615 THEN RAISE EXCEPTION USING ERRCODE='22023',MESSAGE='native cast activity count overflow';END IF;
  END LOOP;
 END IF;

 IF jsonb_typeof(body) IS DISTINCT FROM 'object' OR jsonb_typeof(body->'events') IS DISTINCT FROM 'array' OR jsonb_typeof(body->'facts') IS DISTINCT FROM 'array' OR jsonb_typeof(body->'participation') IS DISTINCT FROM 'array' OR jsonb_typeof(body->'clocks') IS DISTINCT FROM 'array' OR jsonb_typeof(source.normalized_source->'eventIds') IS DISTINCT FROM 'array' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host frame requires its exact original normalized input';END IF;
 expected:=jsonb_build_object('owner',source.normalized_source->>'owner','epoch',source.normalized_source->>'epoch','basis',source.normalized_source->>'basisRevision','candidate',body);
 IF source.principal_key IS DISTINCT FROM 'host:'||g.id::text OR source.normalized_source->>'version' IS DISTINCT FROM 'host-clock-transition-v1' OR source.normalized_source->>'owner' IS NULL OR source.normalized_source->>'epoch' IS NULL OR source.normalized_source->>'epoch' !~ '^(0|[1-9][0-9]{0,77})$' OR source.normalized_source->>'basisRevision' IS NULL OR source.normalized_source->>'basisRevision' !~ '^(0|[1-9][0-9]{0,77})$' OR revision<>(source.normalized_source->>'basisRevision')::numeric+1 OR source.normalized_source->>'acceptedRevision' IS DISTINCT FROM revision::text OR source.payload_hash IS DISTINCT FROM app.auth_json_hash(expected) OR source.response_payload->'data'->>'resourceId' IS DISTINCT FROM cp.id::text OR source.response_payload->'data'->>'revision' IS DISTINCT FROM revision::text
 OR body->>'contextId' IS DISTINCT FROM ctx.id::text OR cp.private_state_ref IS DISTINCT FROM body->>'stateRef' OR cp.facts_ref IS DISTINCT FROM body->>'factsRef' OR jsonb_array_length(body->'events') NOT BETWEEN 1 AND 1024 OR jsonb_array_length(body->'events')<>jsonb_array_length(source.normalized_source->'eventIds') OR (SELECT count(*) FROM app.game_event WHERE source_receipt_id=source.id)<>jsonb_array_length(body->'events') THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host checkpoint or exact frame membership differs from its creator';END IF;
 IF jsonb_typeof(source.normalized_source->'before') IS DISTINCT FROM 'array' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host frame requires its prior clock basis';END IF;
 FOR item IN SELECT value FROM jsonb_array_elements(source.normalized_source->'before') LOOP
 IF item->>'clockRevision' IS NULL OR item->>'clockRevision' !~ '^(0|[1-9][0-9]{0,77})$' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host prior clock revision must be canonical';END IF;
 END LOOP;
 IF cp.clock_revision IS DISTINCT FROM (SELECT max((value->>'clockRevision')::numeric)+1 FROM jsonb_array_elements(source.normalized_source->'before')) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host checkpoint must advance the shared clock revision once';END IF;
 SELECT min(sequence) INTO first_sequence FROM app.game_event WHERE source_receipt_id=source.id;
 FOR item,ordinal IN SELECT value,ordinality FROM jsonb_array_elements(source.normalized_source->'eventIds') WITH ORDINALITY LOOP
 SELECT * INTO event FROM app.game_event WHERE id = app.try_parse_uuid(item#>>'{}');
 IF event.id IS NULL OR event.source_receipt_id IS DISTINCT FROM source.id OR event.game_id IS DISTINCT FROM g.id OR event.context_id IS DISTINCT FROM ctx.id OR event.accepted_revision<>revision OR event.sequence<>first_sequence+ordinal-1 OR event.private_payload_ref IS DISTINCT FROM body->'events'->>(ordinal-1)::int THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host events must preserve exact creator order and artifacts';END IF;
 END LOOP;
 IF first_sequence IS DISTINCT FROM (SELECT coalesce(max(sequence),-1)+1 FROM app.game_event WHERE game_id=g.id AND accepted_revision<revision) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host frame must extend the actual prior native event frontier';END IF;
 IF (SELECT count(*) FROM app.game_activity_fact f JOIN app.game_event e ON e.id=f.source_event_id WHERE e.source_receipt_id=source.id)<>jsonb_array_length(body->'facts') THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='host fact set differs from accepted normalized input';END IF;
 FOR fact IN SELECT f.* FROM app.game_activity_fact f JOIN app.game_event e ON e.id=f.source_event_id WHERE e.source_receipt_id=source.id LOOP
 SELECT ordinality-1 INTO ordinal FROM jsonb_array_elements(source.normalized_source->'eventIds') WITH ORDINALITY WHERE value#>>'{}'=fact.source_event_id::text;
 item:=jsonb_build_object('eventIndex',ordinal::text,'accountId',fact.account_id,'kind',fact.kind,'value',fact.value::text,'revision',fact.fact_revision);
 IF fact.game_id IS DISTINCT FROM g.id OR NOT coalesce(body->'facts' @> jsonb_build_array(item),false) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='normalized fact lacks exact accepted host provenance';END IF;
 END LOOP;
 IF (SELECT count(*) FROM app.game_participation WHERE game_id=g.id AND accepted_revision=revision)<>jsonb_array_length(body->'participation') THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='participation set differs from accepted native frame';END IF;
 FOR participant IN SELECT * FROM app.game_participation WHERE game_id=g.id AND accepted_revision=revision LOOP
 SELECT * INTO seat FROM app.match_seat WHERE id=participant.match_seat_id;
 item:=jsonb_build_object('seatId',participant.match_seat_id,'ownTurns',participant.own_turns::text,'reason',participant.reason);
 IF seat.match_id IS DISTINCT FROM m.id OR seat.controller_kind IS DISTINCT FROM 'human' OR participant.account_id IS DISTINCT FROM seat.account_id OR participant.real_game IS DISTINCT FROM (participant.own_turns>=3) OR participant.completed_at IS DISTINCT FROM app.financial_instant(source.normalized_source->>'acceptedAt') OR NOT coalesce(body->'participation' @> jsonb_build_array(item),false) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='human participation lacks exact accepted host provenance';END IF;
 END LOOP;
 terminal:=body->'terminal';IF terminal='null'::jsonb THEN terminal:=NULL;END IF;
 requested_timeout:=body->'bankTimeout';IF requested_timeout='null'::jsonb THEN requested_timeout:=NULL;END IF;
 projected_timeout:=source.normalized_source->'bankTimeout';IF projected_timeout='null'::jsonb THEN projected_timeout:=NULL;END IF;
 IF requested_timeout IS DISTINCT FROM (projected_timeout-'priorClockSourceId') THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='derived bank timeout must retain the exact original accepted input';END IF;

 SELECT r.* INTO outcome FROM app.game_result r JOIN app.game_event e ON e.id=r.source_event_id WHERE e.source_receipt_id=source.id;
 IF terminal IS NULL THEN
 IF outcome.id IS NOT NULL OR source.normalized_source->>'gameResultId' IS NOT NULL OR jsonb_array_length(body->'participation')<>0 THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='nonterminal host frame cannot acquire a later result or participation';END IF;
 ELSE
 IF outcome.id IS NULL OR (SELECT count(*) FROM app.game_result r JOIN app.game_event e ON e.id=r.source_event_id WHERE e.source_receipt_id=source.id)<>1 OR outcome.id::text IS DISTINCT FROM source.normalized_source->>'gameResultId' OR outcome.game_id IS DISTINCT FROM g.id OR outcome.source_event_id::text IS DISTINCT FROM source.normalized_source->'eventIds'->>-1 OR outcome.outcome IS DISTINCT FROM terminal->>'outcome' OR outcome.winners_ref IS DISTINCT FROM terminal->>'winnersRef' OR outcome.end_reason IS DISTINCT FROM terminal->>'reason' OR to_jsonb(outcome.winner_seat_ids) IS DISTINCT FROM terminal->'winnerSeatIds' THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native terminal output differs from its exact accepted frame';END IF;
 END IF;
 IF (requested_timeout IS NULL AND outcome.bank_forfeit_receipt_id IS NOT NULL) OR (requested_timeout IS NOT NULL AND (terminal IS NULL OR outcome.id IS NULL OR outcome.bank_forfeit_receipt_id IS DISTINCT FROM source.id OR outcome.bank_forfeit_seat_id::text IS DISTINCT FROM requested_timeout->>'seatId')) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='native bank result must project its actual accepted timeout';END IF;
 PERFORM app.check_native_elimination_set(source.id);
END
$function$;

-- 2. Deduplicate `guard_started_match_frontier` per match per transaction state.
CREATE OR REPLACE FUNCTION app.guard_started_match_frontier()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  parents uuid[];
  old_parent uuid;
  new_parent uuid;
  parent uuid;
BEGIN
  -- Check isolation before source discovery, including snapshots predating start.
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'match frontier mutations require read committed retry';
  END IF;
  IF TG_TABLE_NAME = 'match' THEN
    IF TG_OP <> 'INSERT' THEN old_parent := OLD.id; END IF;
    IF TG_OP <> 'DELETE' THEN new_parent := NEW.id; END IF;
  ELSIF TG_TABLE_NAME IN ('game', 'between_game_decision', 'match_result') THEN
    IF TG_OP <> 'INSERT' THEN old_parent := OLD.match_id; END IF;
    IF TG_OP <> 'DELETE' THEN new_parent := NEW.match_id; END IF;
  ELSE
    IF TG_OP <> 'INSERT' THEN SELECT match_id INTO old_parent FROM app.game WHERE id = OLD.game_id; END IF;
    IF TG_OP <> 'DELETE' THEN SELECT match_id INTO new_parent FROM app.game WHERE id = NEW.game_id; END IF;
  END IF;
  SELECT array_agg(DISTINCT id ORDER BY id) INTO parents FROM unnest(ARRAY[old_parent, new_parent]) id WHERE id IS NOT NULL;
  PERFORM id FROM app.match WHERE id = ANY(parents) ORDER BY id FOR NO KEY UPDATE;
  FOREACH parent IN ARRAY coalesce(parents, '{}'::uuid[]) LOOP
    IF app.claim_deferred_guard_once('match_frontier', parent) THEN
      PERFORM app.check_started_match_frontier(parent);
    END IF;
  END LOOP;
  RETURN NULL;
END
$function$;

-- 3. Deduplicate `guard_native_commit_receipt` per receipt per transaction state.
CREATE OR REPLACE FUNCTION app.guard_native_commit_receipt()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
BEGIN
  IF app.claim_deferred_guard_once('commit_receipt', NEW.id) THEN
    PERFORM app.check_native_commit_receipt(NEW.id);
  END IF;
  RETURN NULL;
END
$function$;

-- 4. Deduplicate `guard_handoff_source` and fix PK sequential scans in
--    `check_handoff_receipt` (`id = app.try_parse_uuid(...)` instead of `id::text = ...`).
CREATE OR REPLACE FUNCTION app.guard_handoff_source()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
BEGIN
  IF TG_TABLE_NAME = 'durable_handoff' THEN
    IF app.claim_deferred_guard_once('handoff', NEW.id) THEN
      PERFORM app.check_handoff(NEW.id);
    END IF;
  ELSE
    IF app.claim_deferred_guard_once('handoff_receipt', NEW.id) THEN
      PERFORM app.check_handoff_receipt(NEW.id);
    END IF;
  END IF;
  RETURN NULL;
END
$function$;

CREATE OR REPLACE FUNCTION app.check_handoff_receipt(p_receipt uuid)
RETURNS void
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  h app.durable_handoff;
  preparation app.command_receipt;
  input jsonb;
  manifest jsonb;
BEGIN
  SELECT * INTO receipt FROM app.command_receipt WHERE id = p_receipt;
  IF receipt.state IS DISTINCT FROM 'accepted' OR receipt.scope NOT IN ('handoff_prepare_v1', 'handoff_ack_v1') THEN
    RETURN;
  END IF;
  SELECT * INTO h FROM app.durable_handoff WHERE id = app.try_parse_uuid(receipt.target_ref);
  IF h.id IS NULL
     OR receipt.principal_key IS DISTINCT FROM 'handoff:' || h.id::text
     OR receipt.response_payload->'data'->>'resourceId' IS DISTINCT FROM h.id::text THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'handoff receipt requires its exact retained target';
  END IF;
  manifest := app.handoff_source_manifest(h.id);
  input := receipt.normalized_source->'input';
  IF receipt.payload_hash IS DISTINCT FROM app.auth_json_hash(input)
     OR receipt.normalized_source->'manifest' IS DISTINCT FROM manifest THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'handoff receipt differs from its immutable producer manifest';
  END IF;
  IF receipt.scope = 'handoff_prepare_v1' THEN
    IF receipt.request_ref IS DISTINCT FROM h.id::text
       OR receipt.normalized_source->>'version' IS DISTINCT FROM 'handoff-prepare-v1'
       OR input IS DISTINCT FROM jsonb_build_object('handoffId', h.id)
       OR receipt.response_payload->'data'->>'dispatchKey' IS DISTINCT FROM h.id::text
       OR receipt.response_payload->'data'->>'destination' IS DISTINCT FROM h.destination
       OR receipt.response_payload->'data'->>'sourceHash' IS DISTINCT FROM app.auth_json_hash(manifest) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'handoff preparation has a different publication identity';
    END IF;
  ELSE
    SELECT * INTO preparation FROM app.command_receipt WHERE id = app.try_parse_uuid(input->>'preparationId');
    IF receipt.normalized_source->>'version' IS DISTINCT FROM 'handoff-ack-v1'
       OR input->>'handoffId' IS DISTINCT FROM h.id::text
       OR input->>'outcome' IS NULL
       OR input->>'outcome' NOT IN ('unknown', 'published')
       OR input->>'proofRef' IS NULL
       OR length(btrim(input->>'proofRef')) NOT BETWEEN 1 AND 2048
       OR preparation.state IS DISTINCT FROM 'accepted'
       OR preparation.scope IS DISTINCT FROM 'handoff_prepare_v1'
       OR preparation.target_ref IS DISTINCT FROM h.id::text
       OR preparation.principal_key IS DISTINCT FROM receipt.principal_key
       OR preparation.normalized_source->'manifest' IS DISTINCT FROM manifest
       OR receipt.response_payload->'data'->>'preparationId' IS DISTINCT FROM preparation.id::text
       OR receipt.response_payload->'data'->>'outcome' IS DISTINCT FROM input->>'outcome' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'handoff observation differs from its prepared publication';
    END IF;
    IF app.claim_deferred_guard_once('handoff_receipt', preparation.id) THEN
      PERFORM app.check_handoff_receipt(preparation.id);
    END IF;
    IF input->>'outcome' = 'published'
       AND (h.state <> 'acknowledged' OR h.acknowledgement_receipt_id IS DISTINCT FROM receipt.id) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'published handoff observation must own the unique completion';
    END IF;
  END IF;
END
$function$;

-- 5. Add missing targeted indexes on hot match/game/handoff tables to eliminate
--    millions of sequential tuple reads observed in pg_stat_user_tables.
CREATE INDEX IF NOT EXISTS match_event_id_idx
  ON app.match (event_id)
  WHERE event_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS match_active_state_idx
  ON app.match (state, started_at DESC)
  WHERE state IN ('ready', 'active', 'between_games');

CREATE INDEX IF NOT EXISTS game_active_state_idx
  ON app.game (state, match_id)
  WHERE state IN ('reserved', 'active');

CREATE INDEX IF NOT EXISTS durable_handoff_pending_idx
  ON app.durable_handoff (kind, id)
  WHERE state = 'pending';

-- 6. Optimize quest & milestone pg_cron activity sweeps: evaluate the cursor
--    LEFT JOIN once per game (not per game_event row) and stagger schedules.
DO $cron$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
    PERFORM cron.unschedule(jobid)
    FROM cron.job
    WHERE jobname IN ('spellwake_quest_activity_sweep', 'spellwake_milestone_activity_sweep');

    PERFORM cron.schedule(
      'spellwake_quest_activity_sweep',
      '1-59/5 * * * *',
      $job$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            LEFT JOIN app.activity_consumer_cursor c
              ON c.consumer_key = 'quests-v1' AND c.game_id = g.id
            WHERE m.mode = 'collection'
              AND g.state IN ('active', 'completed', 'no_contest')
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_quest_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $job$
    );

    PERFORM cron.schedule(
      'spellwake_milestone_activity_sweep',
      '3-59/5 * * * *',
      $job$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            LEFT JOIN app.activity_consumer_cursor c
              ON c.consumer_key = 'milestones-v1' AND c.game_id = g.id
            WHERE m.mode = 'collection'
              AND g.state IN ('active', 'completed', 'no_contest')
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_milestone_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $job$
    );
  END IF;
END
$cron$;

COMMIT;
