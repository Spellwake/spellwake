BEGIN;

-- Seed canonical global Limited ranked formats (Draft & Sealed) so League
-- Ranking and Standings resolve real app.format UUIDs instead of synthetic
-- client placeholders.
INSERT INTO app.format (key, name)
VALUES
  ('draft', 'Draft'),
  ('sealed', 'Sealed')
ON CONFLICT (key) DO UPDATE SET
  name = EXCLUDED.name;

-- Allow authenticated players to read public Draft and Sealed formats in the
-- format catalog while keeping private Cube formats gated as before.
DROP POLICY IF EXISTS format_catalogue_read ON app.format;
CREATE POLICY format_catalogue_read ON app.format
  FOR SELECT TO authenticated
  USING (
    (SELECT app.current_account_id()) IS NOT NULL
    AND (key <> 'cube' OR app.private_limited_format_visible(id))
    AND app.private_pilot_format_visible(id)
  );

COMMIT;
