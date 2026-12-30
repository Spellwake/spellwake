BEGIN;
-- New tables must use the host's current library. Existing tables and decks
-- still resolve the immutable revision they were created with.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure);
  old_check text := $old$WHERE id=(p_params->>'cardPoolId')::uuid AND (rules->>'baseFormatId')::uuid=v_format_id$old$;
BEGIN
  IF position(old_check IN src)=0 THEN RAISE EXCEPTION 'Missing lobby format check'; END IF;
  EXECUTE replace(src,old_check,$new$AS pool
      WHERE pool.id=(p_params->>'cardPoolId')::uuid AND NOT pool.archived
        AND (pool.rules->>'baseFormatId')::uuid=v_format_id
        AND (pool.owner_id=actor OR EXISTS (
          SELECT FROM app.saved_card_pool link
          WHERE link.revision_id=pool.id AND link.account_id=actor
        ))$new$);
END $migration$;
COMMIT;
