-- Release usernames once an account is retired (`state = 'deleted'`), while
-- keeping case-insensitive uniqueness across all active and deletion-pending
-- accounts and preserving retired account rows for immutable ledger history.

ALTER TABLE app.account DROP CONSTRAINT IF EXISTS account_username_key;
DROP INDEX IF EXISTS app.account_normalized_username;

CREATE UNIQUE INDEX IF NOT EXISTS account_username_key
  ON app.account (username)
  WHERE state <> 'deleted';

CREATE UNIQUE INDEX IF NOT EXISTS account_normalized_username
  ON app.account (lower(username))
  WHERE state <> 'deleted';
