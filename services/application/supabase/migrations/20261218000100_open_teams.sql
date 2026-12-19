-- Single-game tables use seat-level team references. Fixed-size Giant formats
-- keep their separate entry, shared turn and pooled life rules.
CREATE OR REPLACE FUNCTION app.seed_commander_teams() RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  INSERT INTO app.table_profile_revision (
    id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
    admission_qualification_ref, entry_unit, sides_per_match,
    min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
    supports_planechase, supports_roi, engine_supported
  )
  SELECT team.id, team.key, team.revision, base.rules_ref, 2, 6,
    base.admission_qualification_ref, 'solo', NULL, 2, 6, false, false, true, false, true
  FROM (
    SELECT rules_ref, admission_qualification_ref FROM app.table_profile_revision
    WHERE key = 'commander_ffa' AND revision_ref <> 'commander-ranked-bo1-v1'
      AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
    ORDER BY (id = '22222222-2222-4222-8222-222222222201') DESC, id LIMIT 1
  ) base CROSS JOIN (VALUES
    ('22222222-2222-4222-8222-222222222206'::uuid, 'teams', 'commander-teams-v1'),
    ('22222222-2222-4222-8222-222222222207'::uuid, 'alternating_teams', 'commander-alternating-teams-v1')
  ) team(id,key,revision)
  ON CONFLICT (id) DO NOTHING;
$$;
REVOKE ALL ON FUNCTION app.seed_commander_teams() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.seed_commander_teams() TO service_role;
CREATE OR REPLACE FUNCTION app.after_commander_profile() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  PERFORM app.seed_commander_variants();
  PERFORM app.seed_commander_archenemy();
  PERFORM app.seed_commander_teams();
  RETURN NEW;
END $$;
SELECT app.seed_commander_teams();

ALTER TABLE app.room DROP CONSTRAINT room_event_variant_check,
  ADD CONSTRAINT room_event_variant_check CHECK (
    event_variant IN ('emperor', 'kingdoms', 'archenemy', 'teams', 'alternating_teams')
  );

DO $migration$
DECLARE
  command regprocedure;
  src text;
  needle text;
BEGIN
  FOREACH command IN ARRAY ARRAY[
    'app.capture_event_variants()'::regprocedure,
    'app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure
  ] LOOP
    src := pg_get_functiondef(command);
    needle := $old$IN ('emperor', 'kingdoms', 'archenemy')$old$;
    IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected variant handling in %', command; END IF;
    EXECUTE replace(src, needle, $new$IN ('emperor', 'kingdoms', 'archenemy', 'teams', 'alternating_teams')$new$);
  END LOOP;
  src := pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure);
  needle := $old$NOT IN ('emperor','archenemy')$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected Commander team policy'; END IF;
  EXECUTE replace(src, needle, $new$NOT IN ('emperor','archenemy','teams','alternating_teams')$new$);

  src := pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure);
  needle := $old$IF v_profile.key = 'archenemy' THEN$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected host assignment'; END IF;
  EXECUTE replace(src, needle, $new$IF v_profile.key IN ('teams','alternating_teams') THEN
    v_host_team_ref := coalesce(v_host_team_ref, 'team_a');
    IF v_host_team_ref !~ '^team_[a-f]$' THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','Invalid team'));
    END IF;
  END IF;
  $new$ || needle);

  FOREACH command IN ARRAY ARRAY[
    'app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure,
    'app.join_event_lobby(uuid,text,uuid,smallint,uuid,text,jsonb)'::regprocedure
  ] LOOP
    src := pg_get_functiondef(command);
    needle := $old$IF prof.key = 'archenemy' THEN$old$;
    IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected seat assignment in %', command; END IF;
    EXECUTE replace(src, needle, $new$IF prof.key IN ('teams','alternating_teams') THEN
      IF clean_team IS NULL THEN
        SELECT t INTO clean_team FROM unnest(ARRAY['team_a','team_b']) t
        LEFT JOIN app.event_participant p ON p.event_id = ev.id AND p.team_ref = t AND NOT p.dropped
        GROUP BY t ORDER BY count(p.id), t LIMIT 1;
      ELSIF clean_team !~ '^team_[a-f]$' THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','Invalid team'));
      END IF;
    END IF;
    $new$ || needle);
  END LOOP;

  src := pg_get_functiondef('app.switch_event_team(uuid,text,uuid)'::regprocedure);
  needle := $old$UPDATE app.event_participant SET team_ref = clean_team,$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected side switch'; END IF;
  EXECUTE replace(src, needle, $new$IF EXISTS (SELECT FROM app.table_profile_revision
    WHERE id = ev.table_profile_revision_id AND key IN ('teams','alternating_teams'))
    AND (clean_team !~ '^team_[a-f]$' OR part.dropped) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('team','Invalid seat or team'));
  END IF;
  $new$ || needle);

  -- A ready lobby may be rearranged before launch. Recheck the complete
  -- lineup on the server, including bot seats and gaps in team letters.
  src := pg_get_functiondef('app.lobby_readiness_issue(app.event,uuid,boolean)'::regprocedure);
  needle := $old$IF NOT app.lobby_deck_checks_apply(ev) THEN$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected readiness check'; END IF;
  EXECUTE replace(src, needle, $new$IF EXISTS (SELECT FROM app.table_profile_revision
    WHERE id=ev.table_profile_revision_id AND key IN ('teams','alternating_teams')) THEN
    IF (SELECT count(DISTINCT team_ref) FROM app.event_participant
        WHERE event_id=ev.id AND NOT dropped) < 2 THEN
      RETURN 'Assign players to at least two teams.';
    END IF;
    IF EXISTS (SELECT FROM app.table_profile_revision WHERE id=ev.table_profile_revision_id
        AND key='alternating_teams') AND (SELECT min(n) <> max(n) FROM (
          SELECT count(*) n FROM app.event_participant
          WHERE event_id=ev.id AND NOT dropped GROUP BY team_ref
        ) sizes) THEN
      RETURN 'Alternating Teams needs equal team sizes.';
    END IF;
  END IF;
  $new$ || needle);

  -- Use committed randomness to choose a team uniformly, even with unequal
  -- sizes. CR 808.4 starts at its center (left of center for even sizes).
  src := pg_get_functiondef('app.ensure_native_opening_selection(uuid)'::regprocedure);
  needle := $old$INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds, choice_expires_at)$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected opening selection'; END IF;
  EXECUTE replace(src, needle, $new$IF EXISTS (SELECT FROM app.room WHERE id=m.room_id AND event_variant='teams') THEN
    DECLARE
      sides text[];
      face_index integer;
      n integer;
    BEGIN
      SELECT array_agg(DISTINCT team_ref ORDER BY team_ref) INTO sides FROM app.match_seat WHERE match_id=m.id;
      n := cardinality(sides);
      IF n NOT BETWEEN 2 AND 6 THEN RAISE EXCEPTION 'Invalid team count'; END IF;
      LOOP
        face_index := app.derive_committed_opening_d20(g.id, seed_row.master_seed_hex, round_idx, 0) - 1;
        round_idx := round_idx + 1;
        EXIT WHEN face_index < 20 - (20 % n);
      END LOOP;
      INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds, first_id)
      SELECT p_game, chooser, rolls, rounds, id FROM (
        SELECT id, row_number() OVER (ORDER BY seat_index) AS pos, count(*) OVER () AS size
        FROM app.match_seat WHERE match_id = m.id AND team_ref = sides[1 + (face_index % n)]
      ) side WHERE pos = 1 + size / 2
      RETURNING * INTO STRICT choice;
      RETURN choice;
    END;
  END IF;
  $new$ || needle);
END $migration$;
