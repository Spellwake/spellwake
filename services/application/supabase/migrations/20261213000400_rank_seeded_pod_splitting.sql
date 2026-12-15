-- Phase 4: Rank-seeded pod splitting for large system-scheduled and player events.
-- 1) Adds pod_seeding_mode ('auto' | 'snake_balanced' | 'skill_bracketed' | 'random') to
--    app.event and app.collection_event_schedule, and propagates it in sweep_collection_event_lifecycle.
-- 2) Upgrades app.assign_event_pods(uuid) to seed humans by active-season app.rank.rating for
--    ev.format_id (default 1000, random tie-breaks):
--      * 'snake_balanced' (default for shared-prize-pool Swiss events: Draft, Sealed, Cube)
--        serpentine-seeds across pods so every pod has balanced average rating and spreads AI
--        backfill evenly across pods.
--      * 'skill_bracketed' (default for separate-flight / pod-payout / multiplayer_pods events:
--        Commander Pods, Emperor, 3HG, Kingdoms) groups contiguous rating bands into pods and
--        places AI backfill in the lowest-rated pods so top skill brackets stay pure human.
--      * Team-aware odd-player trim prioritizes unpartnered/incomplete-team AI, then full-team AI,
--        then unpartnered/incomplete-team humans before ever touching a pre-formed human team.
--      * Team-first bin packing (team_size DESC) prevents solo players from fragmenting 2HG/3HG
--        pods before pre-formed multi-player teams are placed, with a clean serpentine cursor.
-- 3) Upgrades app.reseed_commander_pods_round(uuid) to use active-season rating as tie-breaker
--    on equal match_points / game record.

BEGIN;

ALTER TABLE app.event
  ADD COLUMN IF NOT EXISTS pod_seeding_mode text NOT NULL DEFAULT 'auto';

DO $ensure_event_pod_seeding_check$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'app.event'::regclass
      AND conname = 'event_pod_seeding_mode_check'
  ) THEN
    ALTER TABLE app.event
      ADD CONSTRAINT event_pod_seeding_mode_check
      CHECK (pod_seeding_mode IN ('auto', 'snake_balanced', 'skill_bracketed', 'random'));
  END IF;
END $ensure_event_pod_seeding_check$;

ALTER TABLE app.collection_event_schedule
  ADD COLUMN IF NOT EXISTS pod_seeding_mode text NOT NULL DEFAULT 'auto';

DO $ensure_schedule_pod_seeding_check$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'app.collection_event_schedule'::regclass
      AND conname = 'collection_event_schedule_pod_seeding_mode_check'
  ) THEN
    ALTER TABLE app.collection_event_schedule
      ADD CONSTRAINT collection_event_schedule_pod_seeding_mode_check
      CHECK (pod_seeding_mode IN ('auto', 'snake_balanced', 'skill_bracketed', 'random'));
  END IF;
END $ensure_schedule_pod_seeding_check$;

-- Propagate pod_seeding_mode from app.collection_event_schedule into app.event inside
-- app.sweep_collection_event_lifecycle whenever scheduled events materialize.
DO $patch_sweep_pod_seeding$
DECLARE
  src text := replace(
    pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure),
    chr(13),
    ''
  );
  old_cols text := 'state, starts_at, lobby_expires_at, trophy_title';
  new_cols text := 'state, starts_at, lobby_expires_at, trophy_title, pod_seeding_mode';
  old_vals text := '''lobby'', occ.starts_at, ev_expires_at, NULLIF(left(btrim(occ.trophy_title), 120), '''')';
  new_vals text := '''lobby'', occ.starts_at, ev_expires_at, NULLIF(left(btrim(occ.trophy_title), 120), ''''), COALESCE((SELECT s.pod_seeding_mode FROM app.collection_event_schedule s WHERE s.id = occ.schedule_id), ''auto'')';
BEGIN
  IF position('pod_seeding_mode' IN src) = 0 THEN
    IF position(old_cols IN src) = 0 OR position(old_vals IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice pod_seeding_mode into app.sweep_collection_event_lifecycle';
    END IF;
    src := replace(src, old_cols, new_cols);
    src := replace(src, old_vals, new_vals);
    EXECUTE src;
  END IF;
END $patch_sweep_pod_seeding$;

CREATE OR REPLACE FUNCTION app.assign_event_pods(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  ev app.event;
  v_profile_key text;
  v_strict_multiple integer := 1;
  v_team_size integer := 1;
  v_effective_mode text;
  v_season_id uuid;
  v_human_ids uuid[];
  v_ai_ids uuid[];
  v_trim_ids uuid[];
  v_human_count integer := 0;
  v_ai_count integer := 0;
  v_count integer := 0;
  v_excess integer := 0;
  v_drop_id uuid;
  v_drop_hold uuid;
  v_dropped_count integer := 0;
  v_pod_sizes integer[] := ARRAY[]::integer[];
  v_pod_remaining integer[];
  v_pod_count integer := 1;
  v_rem integer;
  v_fours integer;
  v_threes integer;
  v_sixes integer;
  v_fives integer;
  v_base integer;
  v_extra integer;
  v_pair_count integer;
  v_has_teams boolean := false;
  v_team_rec record;
  v_pod_idx integer;
  v_dir integer := 1;
  v_placed boolean;
  v_cursor integer;
  v_pid uuid;
  i integer;
  p integer;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'missing');
  END IF;

  SELECT tpr.key INTO v_profile_key
  FROM app.table_profile_revision tpr
  WHERE tpr.id = ev.table_profile_revision_id;

  IF ev.is_two_headed_giant OR v_profile_key = 'two_headed_giant' THEN
    v_strict_multiple := 2;
    v_team_size := 2;
  ELSIF v_profile_key IN ('emperor', 'emperor_6p', 'three_headed_giant') THEN
    v_strict_multiple := 6;
    v_team_size := 3;
  END IF;

  IF COALESCE(ev.pod_seeding_mode, 'auto') <> 'auto' THEN
    v_effective_mode := ev.pod_seeding_mode;
  ELSIF ev.tournament_structure = 'multiplayer_pods'
        OR v_profile_key IN ('emperor', 'emperor_6p', 'three_headed_giant', 'kingdoms') THEN
    v_effective_mode := 'skill_bracketed';
  ELSE
    v_effective_mode := 'snake_balanced';
  END IF;

  SELECT s.id INTO v_season_id
  FROM app.season s
  WHERE s.state = 'active'
    AND s.start_at <= clock_timestamp()
    AND s.end_at > clock_timestamp()
  ORDER BY s.start_at DESC
  LIMIT 1;

  SELECT count(*)::integer INTO v_count
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id AND NOT ep.dropped;

  -- Compute excess odd players to trim & refund for strict-multiple or 5-6p Kingdoms.
  IF v_strict_multiple > 1 AND v_count >= ev.min_seats THEN
    v_excess := mod(v_count, v_strict_multiple);
  ELSIF v_profile_key = 'kingdoms' AND v_count IN (7, 8, 9) THEN
    v_excess := v_count - 6;
  END IF;

  -- Team-aware excess trim: drop unpartnered/incomplete-team AI first, then complete AI teams,
  -- then unpartnered/incomplete-team humans (lowest rating first), and complete human teams last,
  -- ordering multi-player teams atomically by team average rating so multi-seat trims drop whole teams.
  IF v_excess > 0 AND (v_count - v_excess) >= ev.min_seats THEN
    SELECT COALESCE(
      array_agg(
        cand.id
        ORDER BY
          cand.trim_priority ASC,
          cand.group_rating ASC,
          cand.group_tie_break ASC,
          cand.group_key ASC,
          cand.seed_rating ASC,
          cand.tie_break ASC
      ),
      ARRAY[]::uuid[]
    )
    INTO v_trim_ids
    FROM (
      WITH rated AS (
        SELECT
          ep.id,
          ep.controller_kind,
          ep.team_ref,
          COALESCE(r.rating, 1000)::numeric AS seed_rating
        FROM app.event_participant ep
        LEFT JOIN app.rank r
          ON r.account_id = ep.account_id
         AND r.format_id = ev.format_id
         AND r.season_id = v_season_id
        WHERE ep.event_id = p_event_id AND NOT ep.dropped
      ),
      team_stats AS (
        SELECT
          team_ref,
          count(*)::integer AS team_sz,
          bool_or(controller_kind <> 'human') AS has_ai,
          avg(seed_rating) AS team_avg_rating,
          random() AS team_tie_break
        FROM rated
        WHERE team_ref IS NOT NULL
        GROUP BY team_ref
      )
      SELECT
        rt.id,
        CASE
          WHEN rt.controller_kind <> 'human' AND (v_team_size <= 1 OR rt.team_ref IS NULL OR COALESCE(ts.team_sz, 1) < v_team_size) THEN 1
          WHEN v_team_size > 1 AND rt.team_ref IS NOT NULL AND COALESCE(ts.team_sz, 1) >= v_team_size AND ts.has_ai THEN 2
          WHEN v_team_size <= 1 OR rt.team_ref IS NULL OR COALESCE(ts.team_sz, 1) < v_team_size THEN 3
          ELSE 4
        END AS trim_priority,
        CASE
          WHEN v_team_size > 1 AND rt.team_ref IS NOT NULL THEN ts.team_avg_rating
          ELSE rt.seed_rating
        END AS group_rating,
        CASE
          WHEN v_team_size > 1 AND rt.team_ref IS NOT NULL THEN ts.team_tie_break
          ELSE random()
        END AS group_tie_break,
        COALESCE(rt.team_ref, rt.id::text) AS group_key,
        rt.seed_rating,
        random() AS tie_break
      FROM rated rt
      LEFT JOIN team_stats ts ON ts.team_ref = rt.team_ref
    ) cand;

    FOR i IN 1..v_excess LOOP
      v_drop_id := v_trim_ids[i];
      SELECT ep.entry_hold_id INTO v_drop_hold
      FROM app.event_participant ep
      WHERE ep.id = v_drop_id;

      IF v_drop_hold IS NOT NULL THEN
        UPDATE app.asset_hold
        SET state = 'released'
        WHERE id = v_drop_hold AND state = 'held';
      END IF;

      UPDATE app.event_participant
      SET dropped = true,
          active_commitment = false
      WHERE id = v_drop_id;

      v_dropped_count := v_dropped_count + 1;
    END LOOP;

    v_count := v_count - v_excess;
  END IF;

  -- Load remaining active humans and AI seats after trimming.
  IF v_effective_mode = 'random' THEN
    SELECT COALESCE(array_agg(ep.id ORDER BY random()), ARRAY[]::uuid[])
    INTO v_human_ids
    FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND NOT ep.dropped AND ep.controller_kind = 'human';
  ELSE
    SELECT COALESCE(array_agg(q.id ORDER BY q.seed_rating DESC, q.tie_break ASC), ARRAY[]::uuid[])
    INTO v_human_ids
    FROM (
      SELECT
        ep.id,
        COALESCE(r.rating, 1000) AS seed_rating,
        random() AS tie_break
      FROM app.event_participant ep
      LEFT JOIN app.rank r
        ON r.account_id = ep.account_id
       AND r.format_id = ev.format_id
       AND r.season_id = v_season_id
      WHERE ep.event_id = p_event_id
        AND NOT ep.dropped
        AND ep.controller_kind = 'human'
    ) q;
  END IF;

  SELECT COALESCE(array_agg(ep.id ORDER BY random()), ARRAY[]::uuid[])
  INTO v_ai_ids
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id AND NOT ep.dropped AND ep.controller_kind <> 'human';

  v_human_count := coalesce(cardinality(v_human_ids), 0);
  v_ai_count := coalesce(cardinality(v_ai_ids), 0);
  v_count := v_human_count + v_ai_count;

  IF v_count < ev.min_seats OR (v_strict_multiple > 1 AND mod(v_count, v_strict_multiple) <> 0) THEN
    RETURN jsonb_build_object(
      'status', 'insufficient_players',
      'remaining', v_count,
      'dropped', v_dropped_count,
      'seedingMode', v_effective_mode
    );
  END IF;

  -- Compute balanced pod sizes.
  IF v_profile_key IN ('emperor', 'emperor_6p', 'three_headed_giant') THEN
    v_pod_count := v_count / 6;
    FOR i IN 1..v_pod_count LOOP
      v_pod_sizes := array_append(v_pod_sizes, 6);
    END LOOP;
  ELSIF v_profile_key = 'kingdoms' THEN
    v_pod_count := greatest(1, v_count / 5);
    WHILE v_pod_count * 6 < v_count LOOP
      v_pod_count := v_pod_count + 1;
    END LOOP;
    v_sixes := v_count - (v_pod_count * 5);
    v_fives := v_pod_count - v_sixes;
    FOR i IN 1..v_sixes LOOP
      v_pod_sizes := array_append(v_pod_sizes, 6);
    END LOOP;
    FOR i IN 1..v_fives LOOP
      v_pod_sizes := array_append(v_pod_sizes, 5);
    END LOOP;
  ELSIF ev.tournament_structure = 'multiplayer_pods' THEN
    IF v_count <= 5 THEN
      v_pod_sizes := ARRAY[v_count];
    ELSE
      v_rem := mod(v_count, 4);
      IF v_rem = 0 THEN
        v_fours := v_count / 4;
        v_threes := 0;
      ELSIF v_rem = 3 THEN
        v_fours := (v_count - 3) / 4;
        v_threes := 1;
      ELSIF v_rem = 2 THEN
        v_fours := (v_count - 6) / 4;
        v_threes := 2;
      ELSE
        v_fours := (v_count - 9) / 4;
        v_threes := 3;
      END IF;

      FOR i IN 1..v_fours LOOP
        v_pod_sizes := array_append(v_pod_sizes, 4);
      END LOOP;
      FOR i IN 1..v_threes LOOP
        v_pod_sizes := array_append(v_pod_sizes, 3);
      END LOOP;
    END IF;
  ELSIF (ev.card_source IN ('booster_draft', 'cube_draft') AND v_count >= 12)
        OR (ev.card_source IN ('sealed_deck', 'prerelease_sealed', 'cube_sealed') AND v_count >= 16)
        OR (ev.card_source = 'constructed' AND ev.tournament_structure = 'swiss'
            AND v_effective_mode = 'skill_bracketed' AND v_count >= 16) THEN
    IF v_strict_multiple = 2 THEN
      -- Keep 2HG pods strictly even-sized (units of 2-player teams, ~4 teams / 8 players per pod).
      v_pair_count := v_count / 2;
      v_pod_count := greatest(2, round(v_pair_count::numeric / 4.0)::integer);
      v_base := v_pair_count / v_pod_count;
      v_extra := mod(v_pair_count, v_pod_count);
      FOR i IN 1..v_pod_count LOOP
        v_pod_sizes := array_append(v_pod_sizes, 2 * (v_base + CASE WHEN i <= v_extra THEN 1 ELSE 0 END));
      END LOOP;
    ELSE
      v_pod_count := greatest(2, round(v_count::numeric / 8.0)::integer);
      v_base := v_count / v_pod_count;
      v_extra := mod(v_count, v_pod_count);
      FOR i IN 1..v_pod_count LOOP
        v_pod_sizes := array_append(v_pod_sizes, v_base + CASE WHEN i <= v_extra THEN 1 ELSE 0 END);
      END LOOP;
    END IF;
  ELSE
    v_pod_sizes := ARRAY[v_count];
  END IF;

  v_pod_count := cardinality(v_pod_sizes);
  v_pod_remaining := v_pod_sizes;

  -- Check whether pre-formed teams (team_ref) are present on remaining active participants.
  SELECT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND NOT ep.dropped AND ep.team_ref IS NOT NULL
  ) INTO v_has_teams;

  IF v_has_teams AND v_pod_count > 1 THEN
    -- Place larger pre-formed teams BEFORE solo players (team_size DESC) so solos never fragment
    -- pod capacities before multi-player teams are placed (preserving exact 2HG/3HG pod parity).
    v_dir := 1;
    v_pod_idx := 1;
    FOR v_team_rec IN
      SELECT
        COALESCE(ep.team_ref, 'solo:' || ep.id::text) AS team_key,
        array_agg(ep.id ORDER BY ep.id) AS member_ids,
        count(*)::integer AS team_size,
        avg(CASE WHEN ep.controller_kind = 'human' THEN COALESCE(r.rating, 1000) ELSE 0 END) AS team_rating,
        bool_and(ep.controller_kind <> 'human') AS all_ai
      FROM app.event_participant ep
      LEFT JOIN app.rank r
        ON r.account_id = ep.account_id
       AND r.format_id = ev.format_id
       AND r.season_id = v_season_id
      WHERE ep.event_id = p_event_id AND NOT ep.dropped
      GROUP BY COALESCE(ep.team_ref, 'solo:' || ep.id::text)
      ORDER BY
        count(*) DESC,
        CASE WHEN v_effective_mode = 'random' THEN 0 ELSE CASE WHEN bool_and(ep.controller_kind <> 'human') THEN 1 ELSE 0 END END ASC,
        CASE WHEN v_effective_mode = 'random' THEN 0 ELSE avg(CASE WHEN ep.controller_kind = 'human' THEN COALESCE(r.rating, 1000) ELSE 0 END) END DESC,
        random() ASC
    LOOP
      v_placed := false;
      IF v_effective_mode = 'snake_balanced' THEN
        -- Step cleanly along the serpentine sweep (1..N, N..1) without double-hitting any pod.
        FOR i IN 1..(v_pod_count * 2) LOOP
          p := v_pod_idx;
          -- Advance serpentine pointer for next step.
          IF v_dir = 1 THEN
            IF v_pod_idx < v_pod_count THEN
              v_pod_idx := v_pod_idx + 1;
            ELSE
              v_dir := -1;
            END IF;
          ELSE
            IF v_pod_idx > 1 THEN
              v_pod_idx := v_pod_idx - 1;
            ELSE
              v_dir := 1;
            END IF;
          END IF;

          IF v_pod_remaining[p] >= v_team_rec.team_size THEN
            UPDATE app.event_participant
            SET pod_index = (p - 1)::smallint
            WHERE id = ANY(v_team_rec.member_ids);
            v_pod_remaining[p] := v_pod_remaining[p] - v_team_rec.team_size;
            v_placed := true;
            EXIT;
          END IF;
        END LOOP;
      ELSE
        FOR p IN 1..v_pod_count LOOP
          IF v_pod_remaining[p] >= v_team_rec.team_size THEN
            UPDATE app.event_participant
            SET pod_index = (p - 1)::smallint
            WHERE id = ANY(v_team_rec.member_ids);
            v_pod_remaining[p] := v_pod_remaining[p] - v_team_rec.team_size;
            v_placed := true;
            EXIT;
          END IF;
        END LOOP;
      END IF;
      IF NOT v_placed THEN
        -- Fallback to pod with largest remaining capacity.
        p := 1;
        FOR i IN 2..v_pod_count LOOP
          IF v_pod_remaining[i] > v_pod_remaining[p] THEN
            p := i;
          END IF;
        END LOOP;
        UPDATE app.event_participant
        SET pod_index = (p - 1)::smallint
        WHERE id = ANY(v_team_rec.member_ids);
        v_pod_remaining[p] := greatest(0, v_pod_remaining[p] - v_team_rec.team_size);
      END IF;
    END LOOP;
  ELSE
    -- Step A: Place AI backfill seats:
    --   * In 'snake_balanced' / 'random': spread AI evenly across pods (reverse round-robin)
    --     so no single shared-pool Draft/Sealed pod gets clumped with bots.
    --   * In 'skill_bracketed': fill bottom/lowest-rated pods first so top-rated human skill
    --     brackets stay pure human whenever bots are present.
    IF v_ai_count > 0 THEN
      IF v_effective_mode = 'skill_bracketed' THEN
        p := v_pod_count;
        FOREACH v_pid IN ARRAY v_ai_ids LOOP
          WHILE p >= 1 AND v_pod_remaining[p] <= 0 LOOP
            p := p - 1;
          END LOOP;
          IF p >= 1 THEN
            UPDATE app.event_participant
            SET pod_index = (p - 1)::smallint
            WHERE id = v_pid;
            v_pod_remaining[p] := v_pod_remaining[p] - 1;
          END IF;
        END LOOP;
      ELSE
        p := v_pod_count;
        FOREACH v_pid IN ARRAY v_ai_ids LOOP
          FOR i IN 1..v_pod_count LOOP
            IF v_pod_remaining[p] > 0 THEN
              UPDATE app.event_participant
              SET pod_index = (p - 1)::smallint
              WHERE id = v_pid;
              v_pod_remaining[p] := v_pod_remaining[p] - 1;
              p := CASE WHEN p = 1 THEN v_pod_count ELSE p - 1 END;
              EXIT;
            END IF;
            p := CASE WHEN p = 1 THEN v_pod_count ELSE p - 1 END;
          END LOOP;
        END LOOP;
      END IF;
    END IF;

    -- Step B: Place ranked human seeds into remaining pod capacities.
    IF v_human_count > 0 THEN
      IF v_effective_mode = 'snake_balanced' AND v_pod_count > 1 THEN
        -- Serpentine snake sweep: 1..N, then N..1, repeating until every human is placed.
        v_cursor := 1;
        v_dir := 1;
        WHILE v_cursor <= v_human_count LOOP
          IF v_dir = 1 THEN
            FOR p IN 1..v_pod_count LOOP
              EXIT WHEN v_cursor > v_human_count;
              IF v_pod_remaining[p] > 0 THEN
                UPDATE app.event_participant
                SET pod_index = (p - 1)::smallint
                WHERE id = v_human_ids[v_cursor];
                v_pod_remaining[p] := v_pod_remaining[p] - 1;
                v_cursor := v_cursor + 1;
              END IF;
            END LOOP;
          ELSE
            FOR p IN REVERSE v_pod_count..1 LOOP
              EXIT WHEN v_cursor > v_human_count;
              IF v_pod_remaining[p] > 0 THEN
                UPDATE app.event_participant
                SET pod_index = (p - 1)::smallint
                WHERE id = v_human_ids[v_cursor];
                v_pod_remaining[p] := v_pod_remaining[p] - 1;
                v_cursor := v_cursor + 1;
              END IF;
            END LOOP;
          END IF;
          v_dir := -v_dir;
        END LOOP;
      ELSE
        -- Skill-bracketed (contiguous rating bands) or random sequential fill.
        v_cursor := 1;
        FOR p IN 1..v_pod_count LOOP
          WHILE v_pod_remaining[p] > 0 AND v_cursor <= v_human_count LOOP
            UPDATE app.event_participant
            SET pod_index = (p - 1)::smallint
            WHERE id = v_human_ids[v_cursor];
            v_pod_remaining[p] := v_pod_remaining[p] - 1;
            v_cursor := v_cursor + 1;
          END LOOP;
        END LOOP;
      END IF;
    END IF;
  END IF;

  RETURN jsonb_build_object(
    'status', 'assigned',
    'remaining', v_count,
    'dropped', v_dropped_count,
    'podCount', v_pod_count,
    'podSizes', to_jsonb(v_pod_sizes),
    'seedingMode', v_effective_mode,
    'humanCount', v_human_count,
    'aiCount', v_ai_count
  );
END $function$;

REVOKE ALL ON FUNCTION app.assign_event_pods(uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Upgrade app.reseed_commander_pods_round to break standing ties using active-season rating
-- (default 1000) before falling back to participant ID.
CREATE OR REPLACE FUNCTION app.reseed_commander_pods_round(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  ev app.event;
  v_season_id uuid;
  v_active_ids uuid[];
  v_count integer;
  v_rem integer;
  v_fours integer;
  v_threes integer;
  v_pod_sizes integer[] := ARRAY[]::integer[];
  v_sz integer;
  v_cursor integer := 1;
  v_pod_idx integer := 0;
  v_next_round smallint;
  i integer;
BEGIN
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
  FOR UPDATE;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'event_not_found' USING ERRCODE = 'P0002';
  END IF;

  IF ev.tournament_structure <> 'multiplayer_pods' THEN
    RAISE EXCEPTION 'not_commander_pods_event' USING ERRCODE = '22023';
  END IF;

  IF ev.state <> 'running' THEN
    RAISE EXCEPTION 'event_not_running' USING ERRCODE = '22023';
  END IF;

  IF ev.current_round >= ev.total_rounds THEN
    RETURN jsonb_build_object(
      'status', 'final_round_reached',
      'currentRound', ev.current_round,
      'totalRounds', ev.total_rounds
    );
  END IF;

  SELECT s.id INTO v_season_id
  FROM app.season s
  WHERE s.state = 'active'
    AND s.start_at <= clock_timestamp()
    AND s.end_at > clock_timestamp()
  ORDER BY s.start_at DESC
  LIMIT 1;

  SELECT coalesce(
    array_agg(
      ep.id
      ORDER BY ep.match_points DESC,
               ep.game_wins DESC,
               ep.game_losses ASC,
               CASE WHEN ep.controller_kind = 'human' THEN COALESCE(r.rating, 1000) ELSE -1 END DESC,
               ep.id ASC
    ),
    ARRAY[]::uuid[]
  )
  INTO v_active_ids
  FROM app.event_participant ep
  LEFT JOIN app.rank r
    ON r.account_id = ep.account_id
   AND r.format_id = ev.format_id
   AND r.season_id = v_season_id
  WHERE ep.event_id = p_event_id
    AND NOT ep.dropped;

  v_count := cardinality(v_active_ids);
  IF v_count = 0 THEN
    RAISE EXCEPTION 'no_active_participants' USING ERRCODE = '22023';
  END IF;

  IF v_count <= 5 THEN
    v_pod_sizes := ARRAY[v_count];
  ELSE
    v_rem := mod(v_count, 4);
    IF v_rem = 0 THEN
      v_fours := v_count / 4;
      v_threes := 0;
    ELSIF v_rem = 3 THEN
      v_fours := (v_count - 3) / 4;
      v_threes := 1;
    ELSIF v_rem = 2 THEN
      v_fours := (v_count - 6) / 4;
      v_threes := 2;
    ELSE
      v_fours := (v_count - 9) / 4;
      v_threes := 3;
    END IF;

    FOR i IN 1..v_fours LOOP
      v_pod_sizes := array_append(v_pod_sizes, 4);
    END LOOP;
    FOR i IN 1..v_threes LOOP
      v_pod_sizes := array_append(v_pod_sizes, 3);
    END LOOP;
  END IF;

  FOREACH v_sz IN ARRAY v_pod_sizes LOOP
    FOR i IN 1..v_sz LOOP
      UPDATE app.event_participant
      SET pod_index = v_pod_idx
      WHERE id = v_active_ids[v_cursor];
      v_cursor := v_cursor + 1;
    END LOOP;
    v_pod_idx := v_pod_idx + 1;
  END LOOP;

  v_next_round := ev.current_round + 1;
  UPDATE app.event
  SET current_round = v_next_round
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'reseeded',
    'currentRound', v_next_round,
    'podCount', cardinality(v_pod_sizes),
    'podSizes', to_jsonb(v_pod_sizes)
  );
END;
$function$;

REVOKE ALL ON FUNCTION app.reseed_commander_pods_round(uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reseed_commander_pods_round(uuid) TO service_role;

NOTIFY pgrst, 'reload schema';
COMMIT;
