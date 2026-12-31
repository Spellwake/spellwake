BEGIN;
SET LOCAL lock_timeout = '3s';

-- When an admission manifest pins `legalityRevisionId` to a global Constructed
-- revision that predates or omits a rotating format's own legality rows (such
-- as Crucible), fall back to the latest effective legality revision that
-- actually defines card_legality rows for that format, while keeping exact
-- `p_legality` / `req_legality` pinning for every format covered by that
-- revision.
DO $patch$
DECLARE
  src text := replace(
    pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure),
    chr(13),
    ''
  );
  old_block text := E'  IF req_legality IS NOT NULL THEN\n    resolved_legality := req_legality;\n  ELSE';
  new_block text := E'  IF req_legality IS NOT NULL AND EXISTS (\n    SELECT 1 FROM app.card_legality cl\n    WHERE cl.legality_revision_id = req_legality AND cl.format_id = effective_format_id\n  ) THEN\n    resolved_legality := req_legality;\n  ELSE';
BEGIN
  IF position('cl.legality_revision_id = req_legality AND cl.format_id = effective_format_id' IN src) = 0 THEN
    IF cardinality(string_to_array(src, old_block)) <> 2 THEN
      RAISE EXCEPTION 'Unknown select_ai_pool_deck legality resolution block';
    END IF;
    EXECUTE replace(src, old_block, new_block);
  END IF;
END
$patch$;

DO $patch_start$
DECLARE
  src text := replace(
    pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
  old_val text := 'lobby.format_id, lobby.profile_id, p_legality, lobby.mode, lobby.competitive, lobby.structure,';
  new_val text := 'lobby.format_id, lobby.profile_id, CASE WHEN EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.format_id = lobby.format_id AND cl.legality_revision_id = p_legality) THEN p_legality ELSE COALESCE((SELECT lr.id FROM app.legality_revision lr WHERE lr.effective_at <= statement_timestamp() AND EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id AND cl.format_id = lobby.format_id) ORDER BY lr.effective_at DESC, lr.id DESC LIMIT 1), p_legality) END, lobby.mode, lobby.competitive, lobby.structure,';
BEGIN
  IF position('cl.format_id = lobby.format_id AND cl.legality_revision_id = p_legality' IN src) = 0 THEN
    IF cardinality(string_to_array(src, old_val)) <> 2 THEN
      RAISE EXCEPTION 'Unknown start_room_match match insert legality block';
    END IF;
    EXECUTE replace(src, old_val, new_val);
  END IF;
END
$patch_start$;

COMMIT;
