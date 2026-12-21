-- Run against the local database immediately after restoring the catalogue.
BEGIN;
DO $$
DECLARE
  current_qualification text;
  before_profiles jsonb;
BEGIN
  ASSERT NOT has_function_privilege('anon', 'app.seed_commander_profiles()', 'EXECUTE');
  ASSERT NOT has_function_privilege('authenticated', 'app.seed_commander_profiles()', 'EXECUTE');
  ASSERT has_function_privilege('service_role', 'app.seed_commander_profiles()', 'EXECUTE');

  SELECT admission_qualification_ref INTO STRICT current_qualification
  FROM app.table_profile_revision WHERE id = '22222222-2222-4222-8222-222222222201';
  ASSERT NOT EXISTS (
    SELECT FROM (VALUES
      ('free_for_all', 6), ('emperor', 6), ('kingdoms', 6), ('two_headed_giant', 4),
      ('three_headed_giant', 6), ('archenemy', 4), ('teams', 6), ('alternating_teams', 6)
    ) AS required(key, capacity)
    WHERE NOT EXISTS (
      SELECT FROM app.table_profile_revision AS profile
      WHERE profile.key = required.key AND profile.engine_supported
        AND profile.seat_capacity = required.capacity
        AND profile.admission_qualification_ref = current_qualification
    )
  ), 'Missing qualified Commander variant after restore';

  SELECT jsonb_agg(p ORDER BY id) INTO before_profiles FROM app.table_profile_revision p;
  PERFORM app.seed_commander_profiles();
  PERFORM app.seed_commander_profiles();
  ASSERT before_profiles = (SELECT jsonb_agg(p ORDER BY id) FROM app.table_profile_revision p),
    'Reapplying the profile seed changed an existing profile';
END $$;
ROLLBACK;
