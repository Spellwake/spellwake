-- Keep the lobby profile separate from the pinned four-seat Commander release.
CREATE OR REPLACE FUNCTION app.seed_commander_archenemy() RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  INSERT INTO app.table_profile_revision (
    id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
    admission_qualification_ref, entry_unit, sides_per_match,
    min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
    requires_scheme_pool, supports_planechase, supports_roi, engine_supported
  )
  SELECT '22222222-2222-4222-8222-222222222204'::uuid, 'archenemy', 'commander-archenemy-v1',
    rules_ref, 4, 4, admission_qualification_ref, 'asymmetric', 2,
    4, 4, true, false, true, true, false, true
  FROM app.table_profile_revision
  WHERE key = 'commander_ffa' AND revision_ref <> 'commander-ranked-bo1-v1'
    AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
  ORDER BY (id = '22222222-2222-4222-8222-222222222201') DESC, id
  LIMIT 1
  ON CONFLICT (id) DO NOTHING;
$$;
REVOKE ALL ON FUNCTION app.seed_commander_archenemy() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.seed_commander_archenemy() TO service_role;
CREATE OR REPLACE FUNCTION app.after_commander_profile() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  PERFORM app.seed_commander_variants();
  PERFORM app.seed_commander_archenemy();
  RETURN NEW;
END $$;
SELECT app.seed_commander_archenemy();

ALTER TABLE app.room DROP CONSTRAINT room_event_variant_check,
  ADD CONSTRAINT room_event_variant_check CHECK (event_variant IN ('emperor', 'kingdoms', 'archenemy'));

-- All callers hold the event lock. Assign the first unclaimed villain seat,
-- then fill the allies. A requested seat must still be available.
CREATE OR REPLACE FUNCTION app.available_archenemy_side(
  event_key uuid, requested text, moving uuid
) RETURNS text LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT side FROM (VALUES ('archenemy', 1), ('allies', 3)) sides(side, capacity)
  WHERE (requested IS NULL OR requested = side)
    AND (SELECT count(*) FROM app.event_participant p
         WHERE p.event_id = event_key AND NOT p.dropped AND p.team_ref = side
           AND p.id IS DISTINCT FROM moving) < capacity
  ORDER BY capacity LIMIT 1
$$;
REVOKE ALL ON FUNCTION app.available_archenemy_side(uuid,text,uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.available_archenemy_side(uuid,text,uuid) TO service_role;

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
    needle := $old$IN ('emperor', 'kingdoms')$old$;
    IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected variant handling in %', command; END IF;
    EXECUTE replace(src, needle, $new$IN ('emperor', 'kingdoms', 'archenemy')$new$);
  END LOOP;
  src := pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure);
  needle := $old$p_terms->'profile'->>'key' IS DISTINCT FROM 'emperor'$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected Commander team policy'; END IF;
  EXECUTE replace(src, needle, $new$coalesce(p_terms->'profile'->>'key','') NOT IN ('emperor','archenemy')$new$);

  src := pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure);
  needle := $old$IF v_profile.key = 'kingdoms' THEN$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected host assignment'; END IF;
  EXECUTE replace(src, needle, $new$IF v_profile.key = 'archenemy' THEN
    IF v_target_seats <> 4 OR v_host_team_ref NOT IN ('archenemy','allies') THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','invalid Archenemy table'));
    END IF;
    v_host_team_ref := coalesce(v_host_team_ref, 'archenemy');
  END IF;
  $new$ || needle);

  FOREACH command IN ARRAY ARRAY[
    'app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure,
    'app.join_event_lobby(uuid,text,uuid,smallint,uuid,text,jsonb)'::regprocedure
  ] LOOP
    src := pg_get_functiondef(command);
    needle := $old$IF prof.key = 'kingdoms' THEN$old$;
    IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected seat assignment in %', command; END IF;
    EXECUTE replace(src, needle, $new$IF prof.key = 'archenemy' THEN
      clean_team := app.available_archenemy_side(ev.id, clean_team, NULL);
      IF clean_team IS NULL THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','Archenemy side unavailable'));
      END IF;
    END IF;
    $new$ || needle);
  END LOOP;

  src := pg_get_functiondef('app.switch_event_team(uuid,text,uuid)'::regprocedure);
  needle := $old$UPDATE app.event_participant SET team_ref = clean_team,$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected side switch'; END IF;
  EXECUTE replace(src, needle, $new$IF EXISTS (SELECT FROM app.table_profile_revision
    WHERE id = ev.table_profile_revision_id AND key = 'archenemy')
    AND app.available_archenemy_side(ev.id,clean_team,part.id) IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('team','Archenemy side unavailable'));
  END IF;
  $new$ || needle);
END $migration$;
