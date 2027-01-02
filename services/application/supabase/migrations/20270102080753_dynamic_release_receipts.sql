BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- An upload lease is never proof of registration. Only the registration
-- transaction can replace it with a completion record, after validating all
-- cards. No lease transaction takes a refresh lock or locks a release row.
CREATE TABLE app.dynamic_release_boot (
  release_id uuid PRIMARY KEY,
  uploader uuid,
  expires_at timestamptz,
  parent uuid,
  pin text UNIQUE,
  legality uuid,
  commander_format uuid,
  program_count integer CHECK (program_count BETWEEN 1 AND 50000),
  admission_digest bytea CHECK (octet_length(admission_digest)=32),
  pending boolean NOT NULL DEFAULT false,
  -- Only a new, staged Commander dictionary can be promoted without
  -- rollback intent. Existing v110 dictionaries were already active.
  first_promotion boolean NOT NULL DEFAULT false,
  predecessor uuid,
  CHECK ((pin IS NULL) = (program_count IS NULL)),
  CHECK ((pin IS NULL) = (admission_digest IS NULL)),
  CHECK ((uploader IS NULL) = (expires_at IS NULL)),
  CHECK ((parent IS NULL) = (pin IS NULL))
);
ALTER TABLE app.dynamic_release_boot ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.dynamic_release_boot FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.dynamic_release_boot FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- The existing release_dictionary_freeze trigger locks qualified_release rows in
-- UUID order and release_program_history forbids updates and deletes. Run after
-- the former so the completion check sees any publisher we waited for.
CREATE FUNCTION app.guard_completed_programs() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $fn$
BEGIN
  IF EXISTS (SELECT FROM (SELECT DISTINCT release_id FROM new_rows) n
      JOIN app.dynamic_release_boot b USING(release_id) WHERE b.pin IS NOT NULL)
  THEN RAISE EXCEPTION 'Completed release programs are immutable'; END IF;
  RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION app.guard_completed_programs() FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

COMMIT;
