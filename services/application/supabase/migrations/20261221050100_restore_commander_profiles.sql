-- A profile can arrive after migration, or from pg_restore with triggers disabled.
-- Both paths need the same immutable, qualified set of Commander variants.
CREATE OR REPLACE FUNCTION app.seed_commander_profiles() RETURNS void
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  PERFORM app.seed_commander_variants();
  PERFORM app.seed_commander_archenemy();
  PERFORM app.seed_commander_teams();

  INSERT INTO app.table_profile_revision (
    id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
    admission_qualification_ref, entry_unit, sides_per_match,
    min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
    requires_scheme_pool, supports_planechase, supports_roi, engine_supported
  )
  SELECT '22222222-2222-4222-8222-222222222202'::uuid,
    'two_headed_giant', 'commander-2hg-v1', rules_ref, 4, 4,
    admission_qualification_ref, 'team_2', 2, 4, 4,
    false, true, false, true, false, true
  FROM app.table_profile_revision
  WHERE id = '22222222-2222-4222-8222-222222222201'::uuid AND key = 'commander_ffa'
    AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
  ON CONFLICT (id) DO NOTHING;
END $$;

REVOKE ALL ON FUNCTION app.seed_commander_profiles() FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.seed_commander_profiles() TO service_role;

CREATE OR REPLACE FUNCTION app.after_commander_profile() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  PERFORM app.seed_commander_profiles();
  RETURN NEW;
END $$;

SELECT app.seed_commander_profiles();
