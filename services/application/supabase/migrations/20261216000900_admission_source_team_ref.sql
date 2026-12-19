-- Include teamRef on each seat in app.read_native_admission_source(uuid) so
-- team-based variants (Two-Headed Giant, Three-Headed Giant, Emperor) open cleanly
-- instead of failing root validation with empty seat_teams.

DO $$
DECLARE
  src text;
  old_snip text := '''controllerKind'', s.controller_kind, ''sponsorId'', s.sponsor_id,';
  new_snip text := '''controllerKind'', s.controller_kind, ''sponsorId'', s.sponsor_id, ''teamRef'', s.team_ref,';
BEGIN
  src := replace(pg_get_functiondef('app.read_native_admission_source(uuid)'::regprocedure), chr(13), '');
  IF position('''teamRef''' in src) = 0 THEN
    IF position(old_snip in src) = 0 THEN
      RAISE EXCEPTION 'expected controllerKind/sponsorId snippet in app.read_native_admission_source';
    END IF;
    src := replace(src, old_snip, new_snip);
    EXECUTE src;
  END IF;
END $$;
