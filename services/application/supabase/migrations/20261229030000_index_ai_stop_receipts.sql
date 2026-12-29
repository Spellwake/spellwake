-- Binding discovery checks both outstanding stops and historical acknowledgments.
-- The request key starts with (principal_key, scope) and otherwise scans every
-- stop for every binding. Keep the normal stop order within each binding.
CREATE INDEX IF NOT EXISTS ai_stop_receipts_by_binding
  ON app.command_receipt (target_ref, scope, id)
  WHERE principal_key = 'ai-runtime' AND state = 'accepted'
    AND scope IN ('ai_stop_request_v1', 'ai_stop_ack_v1');
