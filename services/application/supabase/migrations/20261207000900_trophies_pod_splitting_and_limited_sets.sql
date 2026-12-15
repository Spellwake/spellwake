-- 1. Background Trophy Support across ALL system_scheduled events (Swiss, Commander, Draft, Sealed)
-- 2. Automatic Pod Splitting & Strict-Multiple Odd-Player Refund (`app.assign_event_pods`)
--    - Commander (`multiplayer_pods`): balanced 4s & 3s (9 -> 3+3+3, 10 -> 4+3+3, 11 -> 4+4+3, 12 -> 4+4+4)
--    - Booster Draft: balanced 6-10 player pods when N >= 12 (round(N / 8.0) pods)
--    - Strict-multiple formats (2HG = multiple of 2, future Emperor = multiple of 6):
--      randomly drop & refund odd player(s) out before debiting entry holds, rather than canceling the whole room.
-- 3. Concrete Set Codes stamped on every scheduled Limited occurrence (Keeper Draft, Flashback Draft, Sealed Challenge).

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Expand app.event_trophy event_kind check to cover Commander & unified scheduled events
-- ---------------------------------------------------------------------------
ALTER TABLE app.event_trophy
  DROP CONSTRAINT IF EXISTS event_trophy_event_kind_check;

ALTER TABLE app.event_trophy
  ADD CONSTRAINT event_trophy_event_kind_check
  CHECK (event_kind = ANY (ARRAY[
    'limited_league'::text,
    'limited_pod'::text,
    'weekly_swiss'::text,
    'commander_pod'::text,
    'scheduled_event'::text
  ]));

-- ---------------------------------------------------------------------------
-- 2. Award trophies in complete_event_payouts for all system_scheduled events
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.award_unified_event_trophies(p_event_id uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  fmt_key text;
  v_trophy_kind text;
  v_trophy_title text;
  v_rec record;
  v_wins integer;
  v_losses integer;
  v_record_label text;
  v_awarded integer := 0;
  v_added integer := 0;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND OR ev.origin <> 'system_scheduled' THEN
    RETURN 0;
  END IF;

  SELECT f.key INTO fmt_key FROM app.format f WHERE f.id = ev.format_id;
  v_trophy_title := left(coalesce(NULLIF(btrim(ev.trophy_title), ''), ev.title || ' Champion'), 128);
  v_trophy_kind := CASE
    WHEN ev.tournament_structure = 'multiplayer_pods' THEN 'commander_pod'
    WHEN ev.card_source IN ('booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed') THEN 'limited_pod'
    ELSE 'weekly_swiss'
  END;

  FOR v_rec IN
    SELECT ep.account_id, ep.final_rank, ep.match_points, ep.matches_played
    FROM app.event_participant ep
    WHERE ep.event_id = p_event_id
      AND ep.controller_kind = 'human'
      AND ep.account_id IS NOT NULL
      AND NOT ep.dropped
      AND (
        ep.final_rank = 1
        OR (
          ev.total_rounds >= 1
          AND ep.matches_played >= ev.total_rounds
          AND ep.match_points >= ev.total_rounds * 3
        )
      )
    ORDER BY ep.final_rank ASC NULLS LAST, ep.match_points DESC
  LOOP
    v_wins := v_rec.match_points / 3;
    v_losses := greatest(0, v_rec.matches_played - v_wins);
    IF ev.tournament_structure = 'multiplayer_pods' AND v_rec.matches_played <= 1 THEN
      v_record_label := '1st';
    ELSE
      v_record_label := format('%s-%s', v_wins, v_losses);
    END IF;

    INSERT INTO app.event_trophy (
      account_id, event_kind, source_event_id, format_key, title, record_label
    ) VALUES (
      v_rec.account_id,
      v_trophy_kind,
      p_event_id,
      left(coalesce(fmt_key, ev.card_source, 'event'), 64),
      v_trophy_title,
      v_record_label
    )
    ON CONFLICT (account_id, event_kind, source_event_id) DO NOTHING;

    GET DIAGNOSTICS v_added = ROW_COUNT;
    v_awarded := v_awarded + v_added;
  END LOOP;

  RETURN v_awarded;
END $$;

REVOKE ALL ON FUNCTION app.award_unified_event_trophies(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Hook trophy awarding automatically via AFTER UPDATE trigger when a system_scheduled event completes.
CREATE OR REPLACE FUNCTION app.trg_award_trophies_on_event_complete() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.state = 'completed'
     AND OLD.state IS DISTINCT FROM 'completed'
     AND NEW.origin = 'system_scheduled' THEN
    PERFORM app.award_unified_event_trophies(NEW.id);
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS event_award_trophies_on_complete ON app.event;
CREATE TRIGGER event_award_trophies_on_complete
  AFTER UPDATE OF state ON app.event
  FOR EACH ROW
  EXECUTE FUNCTION app.trg_award_trophies_on_event_complete();

-- ---------------------------------------------------------------------------
-- 3. Automatic Pod Splitting & Odd-Player Refund (`app.assign_event_pods`)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.assign_event_pods(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_profile_key text;
  v_strict_multiple integer := 1;
  v_active_ids uuid[];
  v_count integer;
  v_excess integer;
  v_drop_id uuid;
  v_drop_hold uuid;
  v_dropped_count integer := 0;
  v_pod_sizes integer[] := ARRAY[]::integer[];
  v_pod_count integer;
  v_rem integer;
  v_fours integer;
  v_threes integer;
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
  ELSIF v_profile_key = 'emperor_6p' THEN
    v_strict_multiple := 6;
  END IF;

  -- Gather active participants in randomized order for fair seating & odd-player trim.
  SELECT array_agg(ep.id ORDER BY random())
  INTO v_active_ids
  FROM app.event_participant ep
  WHERE ep.event_id = p_event_id AND NOT ep.dropped;

  v_count := coalesce(cardinality(v_active_ids), 0);

  -- Trim excess odd player(s) out for strict-multiple formats (e.g. 9 players in 2HG -> refund 1, launch 8).
  IF v_strict_multiple > 1 AND v_count >= ev.min_seats THEN
    v_excess := mod(v_count, v_strict_multiple);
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
  END IF;

  IF v_count < ev.min_seats OR (v_strict_multiple > 1 AND mod(v_count, v_strict_multiple) <> 0) THEN
    RETURN jsonb_build_object(
      'status', 'insufficient_players',
      'remaining', v_count,
      'dropped', v_dropped_count
    );
  END IF;

  -- Compute balanced pod sizes.
  IF v_profile_key = 'emperor_6p' THEN
    v_pod_count := v_count / 6;
    FOR i IN 1..v_pod_count LOOP
      v_pod_sizes := array_append(v_pod_sizes, 6);
    END LOOP;
  ELSIF ev.tournament_structure = 'multiplayer_pods' THEN
    -- Prefer pods of 4, filling remainder with 3-player pods (9 -> 3+3+3, 10 -> 4+3+3, 11 -> 4+4+3, 12 -> 4+4+4).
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
        -- v_rem = 1 and v_count >= 9 (e.g. 9 -> 3+3+3, 13 -> 4+3+3+3)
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
    -- Keep draft pods in the 6-10 player sweet spot (12 -> 6+6, 16 -> 8+8, 17 -> 9+8, 20 -> 7+7+6).
    v_pod_count := greatest(2, round(v_count::numeric / 8.0)::integer);
    v_base := v_count / v_pod_count;
    v_extra := mod(v_count, v_pod_count);
    FOR i IN 1..v_pod_count LOOP
      v_pod_sizes := array_append(v_pod_sizes, v_base + CASE WHEN i <= v_extra THEN 1 ELSE 0 END);
    END LOOP;
  ELSE
    -- 1v1 Swiss, Sealed, or single-pod Draft (<= 11 players): single room pod_index = 0.
    v_pod_sizes := ARRAY[v_count];
  END IF;

  -- Write pod_index onto participants.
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

-- ---------------------------------------------------------------------------
-- 4. Stamp concrete set_code on Limited occurrences in materialize_collection_calendar_horizon
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  slot_row app.collection_event_schedule;
  rel_row app.automated_release_schedule;
  week_idx integer;
  rot_len integer;
  rot_pos integer;
  eff_format text;
  eff_title text;
  eff_set_code text;
  play_sets text[] := ARRAY['TDM', 'EOE', 'DSK', 'BLB', 'FDN', 'OTJ'];
  flashback_sets text[] := ARRAY['MH2', 'ISD', 'KTK', 'DOM', 'RAV', 'TSP', 'LRW', '2X2'];
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;

    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule WHERE enabled AND weekday = iso_dow
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      eff_set_code := NULL;

      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;

      -- Always stamp a concrete set_code on Limited slots so players know what set they are drafting/opening.
      IF slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge') THEN
        eff_set_code := play_sets[mod(abs(week_idx), cardinality(play_sets)) + 1];
      ELSIF slot_row.event_kind = 'spotlight_flashback_draft' THEN
        eff_set_code := flashback_sets[mod(abs(week_idx), cardinality(flashback_sets)) + 1];
      END IF;

      event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key,
        schedule_id,
        event_kind,
        title,
        format_key,
        set_code,
        starts_at,
        flight_label,
        commander_bracket,
        entry_coins,
        burn_coins,
        house_bonus_coins,
        house_bonus_max_players,
        required_product_kind,
        required_product_qty,
        min_players,
        max_players,
        trophy_title
      ) VALUES (
        slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD'),
        slot_row.id,
        slot_row.event_kind,
        left(eff_title, 160),
        eff_format,
        eff_set_code,
        event_ts,
        slot_row.flight_label,
        slot_row.commander_bracket,
        slot_row.entry_coins,
        slot_row.burn_coins,
        slot_row.house_bonus_coins,
        slot_row.house_bonus_max_players,
        slot_row.required_product_kind,
        slot_row.required_product_qty,
        slot_row.min_players,
        slot_row.max_players,
        slot_row.trophy_title
      ) ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
    END LOOP;

    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase = 'spoiler_phantom_preview'
         AND target_date < (rel_row.global_release_date - 8)
         AND iso_dow IN (4, 6) THEN
        event_ts := (target_date::timestamp + interval '19 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'phantom-preview:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'phantom_preview_constructed',
          safe_set_name || ' Phantom Preview Constructed',
          'future',
          rel_row.set_code,
          event_ts,
          'Spoiler Preview',
          NULL,
          400,
          0,
          150,
          64,
          NULL,
          0,
          8,
          64,
          upper(rel_row.set_code) || ' Preview Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;
      END IF;

      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 8) AND (rel_row.global_release_date - 5) THEN
        event_ts := (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_sealed',
          safe_set_name || ' Pre-Prerelease Sealed',
          'sealed',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          0,
          250,
          64,
          'prerelease_pack',
          1,
          8,
          64,
          upper(rel_row.set_code) || ' Prerelease Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        event_ts := (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_draft',
          safe_set_name || ' Pre-Prerelease Draft',
          'draft',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          0,
          200,
          64,
          'play_booster',
          3,
          8,
          64,
          upper(rel_row.set_code) || ' Pre-Prerelease Draft Trophy'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        IF iso_dow IN (5, 6) THEN
          event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
          INSERT INTO app.collection_scheduled_occurrence (
            idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
            flight_label, commander_bracket, entry_coins, burn_coins,
            house_bonus_coins, house_bonus_max_players,
            required_product_kind, required_product_qty, min_players, max_players, trophy_title
          ) VALUES (
            'prerelease-2hg:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
            NULL,
            'quarterly_prerelease_two_headed_giant',
            safe_set_name || ' Pre-Prerelease 2HG',
            'sealed',
            rel_row.set_code,
            event_ts,
            'Prerelease 2HG',
            NULL,
            600,
            0,
            250,
            32,
            'prerelease_pack',
            1,
            4,
            32,
            upper(rel_row.set_code) || ' 2HG Prerelease Champion'
          ) ON CONFLICT (idempotency_key) DO NOTHING;
          GET DIAGNOSTICS row_added = ROW_COUNT;
          inserted_count := inserted_count + row_added;
        END IF;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

-- Backfill concrete set_code on all existing Limited occurrences that had NULL set_code.
UPDATE app.collection_scheduled_occurrence
SET set_code = CASE
  WHEN event_kind IN ('friday_night_draft', 'sealed_challenge') THEN
    (ARRAY['TDM', 'EOE', 'DSK', 'BLB', 'FDN', 'OTJ'])[
      mod(abs((((starts_at AT TIME ZONE 'UTC')::date - date '1970-01-05') / 7)::integer), 6) + 1
    ]
  WHEN event_kind = 'spotlight_flashback_draft' THEN
    (ARRAY['MH2', 'ISD', 'KTK', 'DOM', 'RAV', 'TSP', 'LRW', '2X2'])[
      mod(abs((((starts_at AT TIME ZONE 'UTC')::date - date '1970-01-05') / 7)::integer), 8) + 1
    ]
  ELSE set_code
END
WHERE set_code IS NULL
  AND event_kind IN ('friday_night_draft', 'sealed_challenge', 'spotlight_flashback_draft');

-- ---------------------------------------------------------------------------
-- 5. Hook app.assign_event_pods automatically when unified events transition lobby -> active
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.trg_assign_pods_on_event_start() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF OLD.state = 'lobby' AND NEW.state IN ('drafting', 'deckbuilding', 'running') THEN
    PERFORM app.assign_event_pods(NEW.id);
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS event_assign_pods_on_start ON app.event;
CREATE TRIGGER event_assign_pods_on_start
  BEFORE UPDATE OF state ON app.event
  FOR EACH ROW
  EXECUTE FUNCTION app.trg_assign_pods_on_event_start();

COMMIT;
