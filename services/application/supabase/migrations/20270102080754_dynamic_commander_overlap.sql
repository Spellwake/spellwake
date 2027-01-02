BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Take the access-exclusive lock in its own transaction. A v110 writer
-- reads this table before acquiring a write lock on release_card_program.
-- Existing rows need no backfill. Each subsequent promotion gets a new epoch.
ALTER TABLE app.dynamic_commander_input
  ADD COLUMN IF NOT EXISTS admitted_until timestamptz,
  ADD COLUMN IF NOT EXISTS activation_epoch uuid;

COMMIT;
