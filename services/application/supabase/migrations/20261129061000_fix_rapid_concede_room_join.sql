-- Fix app.rapid_concede_cooldown_seconds to resolve queue_claim_receipt_id on app.room
-- (via m.room_id) rather than on app.match, which has no queue_claim_receipt_id column.
BEGIN;

CREATE OR REPLACE FUNCTION app.rapid_concede_cooldown_seconds(p_actor uuid) RETURNS integer
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  rapid_count integer := 0;
  latest_loss timestamptz;
  cooldown_secs integer := 0;
  elapsed_secs double precision;
BEGIN
  IF p_actor IS NULL THEN
    RETURN 0;
  END IF;

  SELECT count(*), max(p.completed_at)
  INTO rapid_count, latest_loss
  FROM app.game_participation p
  JOIN app.game g ON g.id = p.game_id
  JOIN app.match m ON m.id = g.match_id
  JOIN app.room rm ON rm.id = m.room_id
  JOIN app.game_result r ON r.game_id = g.id
  WHERE p.account_id = p_actor
    AND p.own_turns <= 1
    AND p.completed_at >= now_ts - interval '10 minutes'
    AND m.mode = 'collection'
    AND rm.queue_claim_receipt_id IS NOT NULL
    AND r.outcome = 'win'
    AND r.winner_seat_ids IS NOT NULL
    AND NOT (p.match_seat_id = ANY(r.winner_seat_ids));

  IF rapid_count < 3 OR latest_loss IS NULL THEN
    RETURN 0;
  END IF;

  cooldown_secs := CASE
    WHEN rapid_count >= 5 THEN 900
    WHEN rapid_count = 4 THEN 300
    ELSE 120
  END;

  elapsed_secs := extract(epoch FROM (now_ts - latest_loss));
  IF elapsed_secs >= cooldown_secs THEN
    RETURN 0;
  END IF;

  RETURN greatest(1, ceil(cooldown_secs - elapsed_secs)::integer);
END $$;

REVOKE ALL ON FUNCTION app.rapid_concede_cooldown_seconds(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
