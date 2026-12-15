-- Scheduled Collection lobbies share the existing occurrence lock, entry
-- settlement and pairing paths. Never charge a player to fund a system seat.
BEGIN;

-- A partially filled lobby can have gaps after unready players leave. Allocate
-- the first free index, including in a lobby whose last seat is occupied.
-- Resolve every required constructed seat before inserting any of them.
-- NULL means no qualified system deck, distinct from zero seats required.
DO $fill$
DECLARE
  src text := replace(pg_get_functiondef(
    'app.backfill_system_event_advanced_ai(uuid,uuid,uuid,integer,boolean)'::regprocedure), chr(13), '');
  first_pos integer := position('  -- Pick a valid system-pool deck' IN src);
  last_pos integer := position('      INSERT INTO app.event_participant (' IN src);
BEGIN
  IF first_pos = 0 OR last_pos <= first_pos OR position('v_format_id uuid;' IN src) = 0 THEN
    RAISE EXCEPTION 'Unexpected scheduled bot allocation';
  END IF;
  src := left(src, first_pos - 1) || $body$
  IF p_unified_event_id IS NOT NULL THEN
    SELECT e.format_id, e.commander_bracket, e.target_seats, e.card_source = 'constructed'
      INTO v_format_id, bracket, capacity, constructed
    FROM app.event e
    WHERE e.id = p_unified_event_id AND e.origin = 'system_scheduled' AND e.state = 'lobby';
    IF NOT FOUND THEN RAISE EXCEPTION 'Invalid scheduled lobby'; END IF;
  ELSIF p_swiss_tournament_id IS NOT NULL THEN
    SELECT t.format_id, t.commander_bracket, true INTO v_format_id, bracket, constructed
    FROM app.swiss_tournament t WHERE t.id = p_swiss_tournament_id;
    IF NOT FOUND THEN RAISE EXCEPTION 'Invalid scheduled Swiss tournament'; END IF;
  END IF;

  IF constructed THEN
    FOR v_i IN 1..v_needed LOOP
      pick := app.select_ai_pool_deck(jsonb_build_object(
        'formatId', v_format_id, 'playMode', 'collection',
        'targetBracket', bracket, 'exactBracket', bracket IS NOT NULL,
        'excludeRevisionIds', to_jsonb(picks)
      ));
      IF pick->>'found' IS DISTINCT FROM 'true' THEN
        RAISE WARNING 'Scheduled event % cannot fill a seat: %', p_unified_event_id, pick->>'reason';
        RETURN NULL;
      END IF;
      picks := array_append(picks, (pick->>'deckRevisionId')::uuid);
    END LOOP;
  END IF;

  FOR v_i IN 1..v_needed LOOP
    v_default_deck_rev := picks[v_i];
    IF p_unified_event_id IS NOT NULL THEN
      SELECT s::smallint INTO v_next_seat
      FROM generate_series(0, capacity - 1) s
      WHERE NOT EXISTS (
        SELECT FROM app.event_participant ep
        WHERE ep.event_id = p_unified_event_id AND ep.seat_index = s
      )
      ORDER BY s LIMIT 1;
      IF NOT FOUND THEN RAISE EXCEPTION 'Scheduled lobby capacity exhausted'; END IF;

$body$ || substring(src FROM last_pos);
  EXECUTE replace(src, 'v_format_id uuid;', $vars$v_format_id uuid;
  bracket smallint;
  capacity integer;
  constructed boolean;
  picks uuid[] := '{}';
  pick jsonb;$vars$);
END $fill$;

-- Keep the existing per-domain hold release and consumption code. Move the
-- constructed backfill before the cancellation decision so an unavailable
-- pool releases holds through the same path and is counted separately.
DO $sweep$
DECLARE
  src text := replace(pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure), chr(13), '');
  marker text;
  first_pos integer;
  last_pos integer;
  fill text;
BEGIN
  marker := 'kicked_unready := app.kick_unready_event_participants(';
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown scheduled readiness check'; END IF;
  src := replace(src, marker, $limited$
        -- Limited has no Ready button. Successful enrollment is its ready check.
        UPDATE app.event_participant ep SET is_ready = true
        FROM app.event e
        WHERE e.id = occ.unified_event_id AND ep.event_id = e.id
          AND e.origin = 'system_scheduled' AND e.card_source <> 'constructed'
          AND ep.controller_kind = 'human' AND NOT ep.dropped AND NOT ep.is_ready;
        $limited$ || marker);

  first_pos := position('        -- Mirror ready unified human entrants into swiss_registration' IN src);
  last_pos := position('        IF EXISTS (' || chr(10) || '          SELECT 1' || chr(10) ||
                       '          FROM app.swiss_registration r' IN src);
  marker := '      -- 0 ready humans -> cancel cleanly, NEVER fill an empty event with AI bots.';
  IF first_pos = 0 OR last_pos <= first_pos OR position(marker IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown scheduled Swiss settlement';
  END IF;
  fill := substring(src FROM first_pos FOR last_pos - first_pos);
  src := left(src, first_pos - 1) || substring(src FROM last_pos);
  src := replace(src, marker, E'      IF ready_human_count > 0 THEN\n' || fill || '      END IF;');

  marker := '      -- Unified-only scheduled occurrence (no legacy swiss_tournament / limited_event mirror).';
  first_pos := position('        SELECT card_source INTO ev_card_source FROM app.event WHERE id = occ.unified_event_id;' IN src);
  last_pos := position('        IF unified_state = ''lobby'' THEN' IN substring(src FROM first_pos));
  IF first_pos = 0 OR last_pos <= 1 OR position(marker IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown unified-only settlement';
  END IF;
  fill := substring(src FROM first_pos FOR last_pos - 1);
  src := left(src, first_pos - 1) || substring(src FROM first_pos + last_pos - 1);
  src := replace(src, marker, marker || E'\n      IF ready_human_count > 0 THEN\n' || fill || '      END IF;');

  src := replace(src, 'IF ready_human_count < 1 THEN', 'IF ready_human_count < 1 OR ai_filled IS NULL THEN');
  src := replace(src, 'human_entrants_at_start = 0,', 'human_entrants_at_start = ready_human_count,');
  src := replace(src, 'canceled_zero_humans = true' || chr(10) || '        WHERE id = occ.id;',
    'canceled_zero_humans = (ready_human_count = 0)' || chr(10) || '        WHERE id = occ.id;');
  EXECUTE src;
END $sweep$;

-- The cron job and calendar already run this sweep. An authorized lobby
-- poll can settle a due occurrence immediately, including on local Supabase
-- installations without pg_cron. The sweep locks occurrences with SKIP LOCKED.
DO $poll$
DECLARE
  src text := pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
  marker text := 'v_is_blind := app.is_blind_event_draft(ev.id);';
BEGIN
  IF position(marker IN src) = 0 OR position('STABLE SECURITY DEFINER' IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown participant read path';
  END IF;
  src := replace(src, 'STABLE SECURITY DEFINER', 'VOLATILE SECURITY DEFINER');
  EXECUTE replace(src, marker, $settle$
  IF ev.origin = 'system_scheduled' AND ev.state = 'lobby'
     AND ev.lobby_expires_at <= clock_timestamp() AND EXISTS (
       SELECT FROM app.collection_scheduled_occurrence o
       WHERE o.unified_event_id = ev.id AND o.state = 'open'
         AND o.starts_at + interval '30 minutes' <= clock_timestamp()
     ) THEN
    PERFORM app.sweep_collection_event_lifecycle(0);
    SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  END IF;
  $settle$ || marker);
END $poll$;
COMMIT;
