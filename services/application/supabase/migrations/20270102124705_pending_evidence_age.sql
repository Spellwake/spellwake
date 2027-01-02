BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE INDEX provider_pending_webhook_age ON app.provider_event (provider, received_at, id)
  WHERE raw_deleted_at IS NULL AND capture->>'kind' = 'webhook';

COMMIT;
