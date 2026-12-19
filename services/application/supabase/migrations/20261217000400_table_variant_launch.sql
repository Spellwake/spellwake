-- Preserve table options across lobby -> qualified room -> native reservation.
-- Commander variants share the same card legality and release qualification as
-- the accepted Commander profile, with their own seat counts and team policy.
-- The release can be installed either before or after schema migrations.
CREATE OR REPLACE FUNCTION app.seed_commander_variants() RETURNS void
LANGUAGE sql SET search_path = '' AS $$
INSERT INTO app.table_profile_revision (
  id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
  admission_qualification_ref, entry_unit, sides_per_match,
  min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
  requires_scheme_pool, supports_planechase, supports_roi, engine_supported
)
SELECT v.id, v.key, 'commander-' || v.key || '-v1', base.rules_ref, v.minimum, 6,
  base.admission_qualification_ref, v.entry_unit, v.sides, v.minimum, 6,
  true, true, false, true, true, true
FROM (
  SELECT rules_ref, admission_qualification_ref
  FROM app.table_profile_revision
  WHERE key = 'commander_ffa' AND revision_ref <> 'commander-ranked-bo1-v1'
    AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
  ORDER BY (id = '22222222-2222-4222-8222-222222222201') DESC, id
  LIMIT 1
) base CROSS JOIN (VALUES
  ('22222222-2222-4222-8222-222222222203'::uuid, 'emperor', 6, 'team_3', 2),
  ('22222222-2222-4222-8222-222222222205'::uuid, 'kingdoms', 5, 'asymmetric', NULL)
) v(id, key, minimum, entry_unit, sides)
ON CONFLICT (id) DO NOTHING;
$$;
REVOKE ALL ON FUNCTION app.seed_commander_variants() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.seed_commander_variants() TO service_role;
CREATE OR REPLACE FUNCTION app.after_commander_profile() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  PERFORM app.seed_commander_variants();
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.after_commander_profile() FROM PUBLIC, anon, authenticated;
CREATE TRIGGER seed_commander_variants AFTER INSERT ON app.table_profile_revision
FOR EACH ROW WHEN (NEW.key = 'commander_ffa' AND NEW.admission_qualification_ref IS NOT NULL)
EXECUTE FUNCTION app.after_commander_profile();
SELECT app.seed_commander_variants();

ALTER TABLE app.event_participant ADD COLUMN IF NOT EXISTS is_emperor boolean NOT NULL DEFAULT false;
GRANT SELECT (is_emperor) ON app.event_participant TO authenticated;
ALTER TABLE app.room ADD COLUMN IF NOT EXISTS event_variant text
  CHECK (event_variant IN ('emperor', 'kingdoms'));
ALTER TABLE app.room ADD COLUMN IF NOT EXISTS emperor_seats integer[] NOT NULL DEFAULT '{}';

-- Freeze selections on the room, including host choices made before readiness.
-- Constructed manifests pin an exact format, seat count and bot mix. Keep that
-- profile ID for deck validation while carrying the event's gameplay variant.
CREATE OR REPLACE FUNCTION app.capture_event_variants() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
DECLARE
  ev app.event;
  variant text;
  backing_key text;
BEGIN
  SELECT * INTO ev FROM app.event
  WHERE id = coalesce(NEW.launch_event_id, NEW.scheduled_event_id, NEW.tournament_event_id);
  IF NOT FOUND THEN RETURN NEW; END IF;
  NEW.planechase_enabled := ev.planechase_enabled;
  NEW.range_of_influence := ev.range_of_influence;
  SELECT key INTO variant FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;
  IF variant IN ('emperor', 'kingdoms') THEN
    SELECT key INTO STRICT backing_key FROM app.table_profile_revision WHERE id = NEW.profile_id;
    IF backing_key NOT IN (variant, 'free_for_all') OR NEW.competitive THEN
      RAISE EXCEPTION 'Incompatible variant admission' USING ERRCODE = '23514';
    END IF;
    NEW.event_variant := variant;
    IF variant = 'emperor' AND NEW.launch_event_id IS NOT NULL THEN
      NEW.emperor_seats := ARRAY(SELECT seat_index FROM app.event_participant
        WHERE event_id = ev.id AND NOT dropped AND is_emperor ORDER BY seat_index);
    END IF;
  END IF;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.capture_event_variants() FROM PUBLIC, anon, authenticated;
DROP TRIGGER IF EXISTS capture_event_variants ON app.room;
CREATE TRIGGER capture_event_variants BEFORE INSERT ON app.room
FOR EACH ROW WHEN (coalesce(NEW.launch_event_id, NEW.scheduled_event_id, NEW.tournament_event_id) IS NOT NULL)
EXECUTE FUNCTION app.capture_event_variants();

-- Preserve the current RPC definitions, including deck checks and grants.
DO $migration$
DECLARE
  src text;
  needle text;
BEGIN
  src := pg_get_functiondef('app.read_native_room_source(uuid,numeric,uuid,uuid)'::regprocedure);
  needle := $old$'countdownAt', to_char(lobby.countdown_at$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected room source'; END IF;
  src := replace(src, needle, $new$'planechaseEnabled', lobby.planechase_enabled,
      'rangeOfInfluence', lobby.range_of_influence,
      'countdownAt', to_char(lobby.countdown_at$new$);
  src := replace(src, $old$'key', profile.key,$old$, $new$'key', coalesce(lobby.event_variant, profile.key),$new$);
  EXECUTE src;

  src := pg_get_functiondef('app.read_native_admission_source(uuid)'::regprocedure);
  needle := $old$'structure', m.structure, 'admissionQualificationRef'$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected reservation source'; END IF;
  src := replace(src, 'DECLARE', 'DECLARE variant_room app.room;');
  src := replace(src, 'SELECT * INTO profile FROM app.table_profile_revision',
    'SELECT * INTO STRICT variant_room FROM app.room WHERE id = m.room_id;
  SELECT * INTO profile FROM app.table_profile_revision');
  IF strpos(src, 'INTO STRICT variant_room') = 0 THEN RAISE EXCEPTION 'Missing reservation room'; END IF;
  src := replace(src, needle, $new$'planechaseEnabled', variant_room.planechase_enabled,
    'rangeOfInfluence', variant_room.range_of_influence,
    'structure', m.structure, 'admissionQualificationRef'$new$);
  src := replace(src, $old$'key', profile.key,$old$, $new$'key', coalesce(variant_room.event_variant, profile.key),$new$);
  src := replace(src, $old$'teamRef', s.team_ref,$old$, $new$'teamRef', s.team_ref,
        'isEmperor', s.seat_index = ANY(variant_room.emperor_seats),$new$);
  EXECUTE src;

  src := pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure);
  needle := $old$WHERE s->>'teamRef' IS NOT NULL OR ($old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected Commander team policy'; END IF;
  src := replace(src, needle, $new$WHERE (s->>'teamRef' IS NOT NULL AND p_terms->'profile'->>'key' IS DISTINCT FROM 'emperor') OR ($new$);
  EXECUTE src;

  src := pg_get_functiondef('app.provision_event_pairing_room(uuid,uuid,smallint,uuid,uuid,uuid,text)'::regprocedure);
  needle := 'SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;';
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected pairing profile'; END IF;
  src := replace(src, needle, $new$IF v_format_key = 'commander' AND EXISTS (
    SELECT FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id AND key IN ('emperor', 'kingdoms')
  ) THEN
    SELECT t.id INTO v_profile_id FROM app.table_profile_revision t
    JOIN app.table_profile_revision chosen ON chosen.id = ev.table_profile_revision_id AND chosen.key = t.key
    WHERE t.revision_ref = 'commander-' || t.key || '-v1' AND v_seat_count BETWEEN t.minimum_seats AND t.seat_capacity;
  END IF;
  $new$ || needle);
  EXECUTE src;
END $migration$;

-- The event row is locked by each lobby command. Bound team membership before
-- it can invalidate a saved lineup, and fill a vacant slot for unassigned bots.
DO $migration$
DECLARE
  src text;
  needle text;
BEGIN
  src := pg_get_functiondef('app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure);
  needle := $old$IF prof.entry_unit IN ('team_2', 'team_3') THEN$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected bot team check'; END IF;
  src := replace(src, needle, $new$IF prof.key = 'kingdoms' THEN clean_team := NULL; END IF;
  IF prof.key = 'emperor' AND ev.origin = 'player' THEN
    IF clean_team IS NULL THEN
      SELECT t INTO clean_team FROM unnest(ARRAY['team_a','team_b']) t
      LEFT JOIN app.event_participant p ON p.event_id = ev.id AND p.team_ref = t AND NOT p.dropped
      GROUP BY t HAVING count(p.id) < 3 ORDER BY count(p.id), t LIMIT 1;
    ELSIF clean_team NOT IN ('team_a','team_b') THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','invalid Emperor team'));
    END IF;
  END IF;
  $new$ || needle);
  EXECUTE src;

  src := pg_get_functiondef('app.join_event_lobby(uuid,text,uuid,smallint,uuid,text,jsonb)'::regprocedure);
  needle := $old$IF prof.entry_unit IN ('team_2', 'team_3') THEN$old$;
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected join team check'; END IF;
  src := replace(src, needle, $new$IF prof.key = 'kingdoms' THEN clean_team := NULL; END IF;
  IF prof.key = 'emperor' AND ev.origin = 'player' AND clean_team NOT IN ('team_a','team_b') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','invalid Emperor team'));
  END IF;
  $new$ || needle);
  EXECUTE src;

  src := pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure);
  needle := 'v_is_2hg := (v_profile.entry_unit = ''team_2'');';
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected host team assignment'; END IF;
  src := replace(src, needle, needle || $new$
  IF v_profile.key = 'kingdoms' THEN v_host_team_ref := NULL; END IF;
  IF v_profile.key = 'emperor' AND v_host_team_ref NOT IN ('team_a','team_b') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('teamRef','invalid Emperor team'));
  END IF;$new$);
  EXECUTE src;

  src := pg_get_functiondef('app.switch_event_team(uuid,text,uuid)'::regprocedure);
  needle := 'UPDATE app.event_participant SET team_ref = clean_team WHERE id = part.id;';
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected team assignment'; END IF;
  src := replace(src, needle, $new$IF EXISTS (SELECT FROM app.table_profile_revision
    WHERE id = ev.table_profile_revision_id AND key = 'kingdoms') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('team','Kingdoms uses hidden roles'));
  END IF;
  IF ev.origin = 'player' AND EXISTS (SELECT FROM app.table_profile_revision
    WHERE id = ev.table_profile_revision_id AND key = 'emperor') AND
    (clean_team NOT IN ('team_a','team_b') OR (SELECT count(*) FROM app.event_participant
      WHERE event_id = ev.id AND NOT dropped AND team_ref = clean_team AND id <> part.id) >= 3) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('team','select a team with an open seat'));
  END IF;
  UPDATE app.event_participant SET team_ref = clean_team,
    is_emperor = is_emperor AND team_ref IS NOT DISTINCT FROM clean_team WHERE id = part.id;$new$);
  EXECUTE src;

  src := pg_get_functiondef('app.provision_event_backing_room(uuid,uuid,uuid,uuid)'::regprocedure);
  needle := 'lobby.host_id IS DISTINCT FROM ev.host_account_id OR lobby.profile_id <> profile';
  IF strpos(src, needle) = 0 THEN RAISE EXCEPTION 'Unexpected room retry check'; END IF;
  src := replace(src, needle, needle || $new$
     OR lobby.planechase_enabled IS DISTINCT FROM ev.planechase_enabled
     OR lobby.range_of_influence IS DISTINCT FROM ev.range_of_influence
     OR (lobby.event_variant = 'emperor' AND lobby.emperor_seats <> ARRAY(
       SELECT seat_index::integer FROM app.event_participant
       WHERE event_id = ev.id AND NOT dropped AND is_emperor ORDER BY seat_index))$new$);
  EXECUTE src;
END $migration$;
