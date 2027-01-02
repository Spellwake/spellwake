BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE INDEX event_host_directory ON app.event(host_account_id,state,created_at DESC);
CREATE INDEX event_public_directory ON app.event(state,(host_account_id IS NULL) DESC,created_at DESC,id) WHERE visibility='open';
COMMIT;
