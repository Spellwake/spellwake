-- Match the existing player_report.reason constraint before deduplication.
-- Replace only the guard so the evidence logic and service-only grants stay intact.
DO $migration$
DECLARE
  definition text := replace(pg_get_functiondef(
    'app.submit_player_report(uuid,uuid,text,text,text,uuid,uuid,uuid,uuid[])'::regprocedure
  ), chr(13), '');
  old_guard constant text := $old$IF p_reason NOT IN (
    'harassment', 'abusive_language', 'hate_speech', 'spam_or_scam',
    'preventing_game_start', 'repeated_countdown_stop', 'lobby_disruption', 'other_misconduct'
  ) THEN$old$;
  new_guard constant text := $new$IF p_reason IS NULL OR p_reason NOT IN (
    'harassment', 'abusive_language', 'threats', 'discrimination', 'spam',
    'inappropriate_messages', 'preventing_game_start', 'repeated_countdown_stop',
    'lobby_disruption', 'other_misconduct'
  ) THEN$new$;
BEGIN
  IF strpos(definition, old_guard) > 0 THEN
    EXECUTE replace(definition, old_guard, new_guard);
  ELSIF strpos(definition, new_guard) = 0 THEN
    RAISE EXCEPTION 'Unexpected reason validation in app.submit_player_report';
  END IF;
END
$migration$;
