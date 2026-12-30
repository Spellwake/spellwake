-- An AI seat must explicitly choose to keep its deck. A failed swap must
-- roll back the candidate revision and leave the decision pending.
BEGIN;
SET LOCAL lock_timeout = '3s';
DO $fix$
DECLARE
  src text := pg_get_functiondef(
    'app.submit_native_ai_between_game_reply(uuid,numeric,boolean,jsonb,jsonb,jsonb,uuid)'::regprocedure
  );
  old_mismatch constant text := $old$    ) THEN
      v_chosen_rev_id := v_seat.source_revision_id;
    END IF;$old$;
  new_mismatch constant text := $new$    ) THEN
      RAISE EXCEPTION USING ERRCODE = 'PT409', MESSAGE = 'AI sideboard printing pool changed';
    END IF;$new$;
BEGIN
  IF position(new_mismatch IN src) > 0 AND position('OR p_keep_deck IS NULL' IN src) > 0 THEN
    RETURN;
  END IF;
  IF cardinality(string_to_array(src, old_mismatch)) <> 2
     OR position('p_keep_deck boolean DEFAULT true' IN src) = 0
     OR position('IF p_decision_id IS NULL OR p_expected IS NULL THEN' IN src) = 0
     OR position('IF coalesce(p_keep_deck, true) THEN' IN src) = 0 THEN
    RAISE EXCEPTION 'Unexpected AI sideboard function';
  END IF;
  src := replace(src, 'p_keep_deck boolean DEFAULT true', 'p_keep_deck boolean DEFAULT NULL::boolean');
  src := replace(src, 'IF p_decision_id IS NULL OR p_expected IS NULL THEN',
                      'IF p_decision_id IS NULL OR p_expected IS NULL OR p_keep_deck IS NULL THEN');
  src := replace(src, 'IF coalesce(p_keep_deck, true) THEN', 'IF p_keep_deck THEN');
  src := replace(src, ' (fallback to original if mismatched)', '');
  EXECUTE replace(src, old_mismatch, new_mismatch);
END
$fix$;
COMMIT;
