-- Anti-forfeit-bot rapid Turn-0/1 concede queue cooldown for Collection Play matchmaking.
-- Protects ladder and casual Collection Play queues from forfeit macros without penalizing
-- honest players who take an occasional bad mulligan (0-2 early losses in 10 minutes = 0s).
-- Escalation within a rolling 10-minute window:
--   3 rapid Turn-0/1 losses -> 2-minute cooldown
--   4 rapid Turn-0/1 losses -> 5-minute cooldown
--   5+ rapid Turn-0/1 losses -> 15-minute cooldown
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
  JOIN app.game_result r ON r.game_id = g.id
  WHERE p.account_id = p_actor
    AND p.own_turns <= 1
    AND p.completed_at >= now_ts - interval '10 minutes'
    AND m.mode = 'collection'
    AND m.queue_claim_receipt_id IS NOT NULL
    AND r.outcome = 'win'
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

CREATE OR REPLACE FUNCTION app.enqueue_matchmaking_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_mode text,
  p_competitive boolean,
  p_alternatives jsonb
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  player app.account;
  cooldown_remaining integer := 0;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  -- Enforce anti-forfeit-bot cooldown only for fresh Collection Play queue intents
  -- (never interfering with idempotent replays of already-accepted receipts).
  IF p_mode = 'collection' AND NOT EXISTS (
    SELECT 1 FROM app.command_receipt
    WHERE principal_key = 'human:' || player.id::text
      AND scope = 'queue_intent_v1'
      AND request_ref = p_request::text
  ) THEN
    cooldown_remaining := app.rapid_concede_cooldown_seconds(player.id);
    IF cooldown_remaining > 0 THEN
      RETURN jsonb_build_object(
        'status', 'fail',
        'data', jsonb_build_object(
          'cooldown',
          format(
            'too many rapid early concessions; wait %s seconds before queuing Collection Play again',
            cooldown_remaining
          )
        )
      );
    END IF;
  END IF;

  RETURN app.enqueue_matchmaking_intent(player.id, p_mode, p_competitive, p_alternatives, p_request);
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN invalid_parameter_value THEN
    IF SQLERRM = 'queue intent exceeds command envelope' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('intent', 'invalid envelope'));
    END IF;
    RAISE;
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

REVOKE ALL ON FUNCTION app.rapid_concede_cooldown_seconds(uuid),
  app.enqueue_matchmaking_command(uuid, uuid, uuid, text, boolean, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.enqueue_matchmaking_command(uuid, uuid, uuid, text, boolean, jsonb)
  TO service_role;

COMMIT;
