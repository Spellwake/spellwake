-- 1. Include seatCount and profileKey in app.start_event(uuid) single_match payloads
--    so SingleAdmission::select can choose exact 1v1, FFA (3-6 seats), and 2HG profiles.
-- 2. Seed the Commander Two-Headed Giant (2HG) table_profile_revision bound to the
--    local Commander admission qualification ref.

INSERT INTO app.table_profile_revision (
  id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
  admission_qualification_ref, matchmaking_config, entry_unit, sides_per_match,
  min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
  requires_scheme_pool, supports_planechase, supports_roi, engine_supported
)
SELECT
  '22222222-2222-4222-8222-222222222202'::uuid,
  'two_headed_giant',
  'commander-2hg-v1',
  rules_ref,
  4,
  4,
  admission_qualification_ref,
  NULL,
  'team_2',
  2,
  4,
  4,
  false,
  true,
  false,
  true,
  false,
  true
FROM app.table_profile_revision
WHERE id = '22222222-2222-4222-8222-222222222201'::uuid
ON CONFLICT (id) DO NOTHING;

DO $$
DECLARE
  src text;
  old_ai text := '''playMode'', ev.play_mode,';
  new_ai text := E'''playMode'', ev.play_mode,\n        ''seatCount'', (SELECT count(*)::integer FROM app.event_participant WHERE event_id = ev.id AND NOT dropped),\n        ''profileKey'', (SELECT key FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id),';
BEGIN
  src := replace(pg_get_functiondef('app.start_event(uuid)'::regprocedure), chr(13), '');
  IF position('''profileKey''' in src) = 0 THEN
    IF position(old_ai in src) = 0 THEN
      RAISE EXCEPTION 'expected playMode entry in app.start_event';
    END IF;
    src := replace(src, old_ai, new_ai);
    EXECUTE src;
  END IF;
END $$;
