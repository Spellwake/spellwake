BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
CREATE INDEX event_participant_viewer ON app.event_participant(account_id,event_id)
  WHERE account_id IS NOT NULL;
COMMIT;
