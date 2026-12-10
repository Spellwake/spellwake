BEGIN;

-- A host can fund more than one seat in the same event. Identify each hold
-- by its event and ledger operation, as join_event_lobby already does.
DO $$
DECLARE
  target record;
  source text;
  revised text;
BEGIN
  FOR target IN
    SELECT * FROM (VALUES
      ('app.create_event_lobby(jsonb)'::regprocedure, 'v_event_id', 2),
      ('app.add_event_ai_bot_seat(uuid,text,text,uuid)'::regprocedure, 'p_event_id', 1)
    ) AS writers(signature, event_variable, occurrences)
  LOOP
    source := pg_get_functiondef(target.signature);
    IF regexp_count(source, format('''event_entry'', %s::text, ''held'', v_hold_op', target.event_variable)) <> target.occurrences THEN
      RAISE EXCEPTION 'Unexpected event hold writer in %', target.signature;
    END IF;
    revised := replace(source,
      format('''event_entry'', %s::text, ''held'', v_hold_op', target.event_variable),
      format('''event_entry'', %s::text || '':'' || v_hold_op::text, ''held'', v_hold_op', target.event_variable));
    EXECUTE revised;
  END LOOP;
END $$;

COMMIT;
