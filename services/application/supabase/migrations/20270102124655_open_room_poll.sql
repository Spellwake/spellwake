BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Start discovery with live rooms even when old bindings still desire a runner.
CREATE INDEX room_nonclosed_poll ON app.room (id) WHERE state <> 'closed';

COMMIT;
