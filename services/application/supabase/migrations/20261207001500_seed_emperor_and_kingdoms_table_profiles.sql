-- Seed canonical `emperor` and `kingdoms` table_profile_revision rows matching
-- `crates/engine/src/variants.rs` (`TableVariant::from_profile_key`), wire
-- Wildcard Commander events to their exact table profiles, and add 5-6p Kingdoms
-- + 6p Emperor pod-splitting in `app.assign_event_pods`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Seed `emperor` (6p 3v3, RoI 1) and `kingdoms` (5-6p hidden roles) profiles
-- ---------------------------------------------------------------------------
INSERT INTO app.table_profile_revision (
  key, revision_ref, rules_ref, entry_unit, sides_per_match,
  min_seats_per_match, max_seats_per_match, is_asymmetric_roles,
  allows_multi_round, requires_scheme_pool, supports_planechase,
  supports_roi, engine_supported
) VALUES
  ('emperor',  'v1', 'rules:emperor-v1',  'team_3',     2,    6, 6, true, true, false, true, true, true),
  ('kingdoms', 'v1', 'rules:kingdoms-v1', 'asymmetric', NULL, 5, 6, true, true, false, true, true, true)
ON CONFLICT (key, revision_ref) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 2. Route Wildcard Commander events to their exact table_profile_revision & flags
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trg_apply_wildcard_event_flags() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_profile_id uuid;
BEGIN
  IF NEW.origin = 'system_scheduled' AND NEW.schedule_occurrence_key IS NOT NULL THEN
    IF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-planechase-%' THEN
      NEW.planechase_enabled := true;
    END IF;

    IF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-2hg-%' THEN
      NEW.is_two_headed_giant := true;
      SELECT id INTO v_profile_id
      FROM app.table_profile_revision
      WHERE key = 'two_headed_giant' AND engine_supported
      ORDER BY revision_ref DESC LIMIT 1;
      IF v_profile_id IS NOT NULL THEN
        NEW.table_profile_revision_id := v_profile_id;
      END IF;
    ELSIF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-emperor-%' THEN
      SELECT id INTO v_profile_id
      FROM app.table_profile_revision
      WHERE key = 'emperor' AND engine_supported
      ORDER BY revision_ref DESC LIMIT 1;
      IF v_profile_id IS NOT NULL THEN
        NEW.table_profile_revision_id := v_profile_id;
      END IF;
      NEW.range_of_influence := coalesce(NEW.range_of_influence, 1);
    ELSIF NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-kingdoms-%'
       OR NEW.schedule_occurrence_key LIKE 'wildcard:wildcard-planechase-kingdoms%' THEN
      SELECT id INTO v_profile_id
      FROM app.table_profile_revision
      WHERE key = 'kingdoms' AND engine_supported
      ORDER BY revision_ref DESC LIMIT 1;
      IF v_profile_id IS NOT NULL THEN
        NEW.table_profile_revision_id := v_profile_id;
      END IF;
    END IF;
  END IF;
  RETURN NEW;
END $$;

-- ---------------------------------------------------------------------------
-- 3. Support `emperor` (strict 6p pods) & `kingdoms` (5-6p pods) in assign_event_pods
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.assign_event_pods(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_profile_key text;
  v_strict_multiple integer := 1;
  v_active_ids uuid[];
  v_count integer;
  v_excess integer := 0;
  v_drop_id uuid;
  v_drop_hold uuid;
  v_dropped_count integer := 0;
  v_pod_sizes integer[] := ARRAY[]::integer[];
  v_pod_count integer;
  v_rem integer;
  v_fours integer;
  v_threes integer;
  v_sixes integer;
  v_fives integer;
  v_base integer;
  v_extra integer;
  v_cursor integer := 1;
  v_pod_idx smallint := 0;
  v_sz integer;
  i integer;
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
  ELSIF v_profile_key IN ('emperor', 'emperor_6p') THEN
    v_strict_multiple := 6;
  END IF;

  SELECT array_agg(ep.id ORDER BY random())
  INTO v_active_ids
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id AND NOT ep.dropped;

  v_count := coalesce(cardinality(v_active_ids), 0);

  -- Compute excess odd players to randomly trim & refund for strict-multiple or 5-6p Kingdoms.
  IF v_strict_multiple > 1 AND v_count >= ev.min_seats THEN
    v_excess := mod(v_count, v_strict_multiple);
  ELSIF v_profile_key = 'kingdoms' AND v_count IN (7, 8, 9) THEN
    -- 7, 8, 9 cannot partition cleanly into 5s and 6s -> trim to a clean 6-player pod.
    v_excess := v_count - 6;
  END IF;

  IF v_excess > 0 AND (v_count - v_excess) >= ev.min_seats THEN
    FOR i IN 1..v_excess LOOP
      v_drop_id := v_active_ids[v_count - i + 1];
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

    v_active_ids := v_active_ids[1:(v_count - v_excess)];
    v_count := cardinality(v_active_ids);
  END IF;

  IF v_count < ev.min_seats OR (v_strict_multiple > 1 AND mod(v_count, v_strict_multiple) <> 0) THEN
    RETURN jsonb_build_object(
      'status', 'insufficient_players',
      'remaining', v_count,
      'dropped', v_dropped_count
    );
  END IF;

  -- Compute balanced pod sizes.
  IF v_profile_key IN ('emperor', 'emperor_6p') THEN
    v_pod_count := v_count / 6;
    FOR i IN 1..v_pod_count LOOP
      v_pod_sizes := array_append(v_pod_sizes, 6);
    END LOOP;
  ELSIF v_profile_key = 'kingdoms' THEN
    -- Partition into 5- and 6-player pods (preferring 5-player pods, bumping to 6 for remainder).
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
  ELSIF ev.card_source IN ('booster_draft', 'cube_draft') AND v_count >= 12 THEN
    v_pod_count := greatest(2, round(v_count::numeric / 8.0)::integer);
    v_base := v_count / v_pod_count;
    v_extra := mod(v_count, v_pod_count);
    FOR i IN 1..v_pod_count LOOP
      v_pod_sizes := array_append(v_pod_sizes, v_base + CASE WHEN i <= v_extra THEN 1 ELSE 0 END);
    END LOOP;
  ELSE
    v_pod_sizes := ARRAY[v_count];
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

  RETURN jsonb_build_object(
    'status', 'assigned',
    'remaining', v_count,
    'dropped', v_dropped_count,
    'podCount', cardinality(v_pod_sizes),
    'podSizes', to_jsonb(v_pod_sizes)
  );
END $$;

REVOKE ALL ON FUNCTION app.assign_event_pods(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
