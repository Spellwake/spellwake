BEGIN;
SET LOCAL lock_timeout = '3s';

-- When an admission manifest pins `legalityRevisionId` to a populated global
-- Constructed revision that predates or omits a rotating format's own legality
-- rows (such as Crucible), fall back to the latest effective legality revision
-- that actually defines card_legality rows for that format.
--
-- Crucially:
-- 1. `app.match.legality_revision_id` stays pinned to `p_legality` so native
--    `AdmissionManifest::reserved_format` and `verify_reserved_format` match.
-- 2. Empty/unimported legality revisions (zero rows across ALL formats) still
--    fail closed so `admission_integrity` missing_legality/banned gates remain
--    strict.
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

DO $patch_accept$
DECLARE
  src text := replace(
    pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
  decl_anchor text := '  vintage_format_id uuid;';
  decl_added text := E'  vintage_format_id uuid;\n  effective_legality_revision_id uuid;';
  resolve_anchor text := '  PERFORM id FROM app.legality_revision WHERE id = source_match.legality_revision_id FOR SHARE;';
  resolve_added text := E'  PERFORM id FROM app.legality_revision WHERE id = source_match.legality_revision_id FOR SHARE;\n  effective_legality_revision_id := source_match.legality_revision_id;\n  IF NOT EXISTS (\n    SELECT 1 FROM app.card_legality cl\n    WHERE cl.legality_revision_id = effective_legality_revision_id\n      AND cl.format_id = source_match.format_id\n  ) AND EXISTS (\n    SELECT 1 FROM app.card_legality cl\n    WHERE cl.legality_revision_id = effective_legality_revision_id\n  ) THEN\n    SELECT COALESCE((\n      SELECT lr.id\n      FROM app.legality_revision lr\n      WHERE lr.effective_at <= statement_timestamp()\n        AND EXISTS (\n          SELECT 1 FROM app.card_legality cl\n          WHERE cl.legality_revision_id = lr.id\n            AND cl.format_id = source_match.format_id\n        )\n      ORDER BY lr.effective_at DESC, lr.id DESC\n      LIMIT 1\n    ), effective_legality_revision_id)\n    INTO effective_legality_revision_id;\n  END IF;';
BEGIN
  IF position('effective_legality_revision_id' IN src) = 0 THEN
    IF cardinality(string_to_array(src, decl_anchor)) <> 2 THEN
      RAISE EXCEPTION 'Unknown accept_match_decks declaration anchor';
    END IF;
    IF cardinality(string_to_array(src, resolve_anchor)) <> 2 THEN
      RAISE EXCEPTION 'Unknown accept_match_decks legality anchor';
    END IF;
    src := replace(src, decl_anchor, decl_added);
    src := replace(src, resolve_anchor, resolve_added);
    src := replace(
      src,
      'AND l_exact.legality_revision_id = source_match.legality_revision_id',
      'AND l_exact.legality_revision_id = effective_legality_revision_id'
    );
    src := replace(
      src,
      'AND l_vintage.legality_revision_id = source_match.legality_revision_id',
      'AND l_vintage.legality_revision_id = effective_legality_revision_id'
    );
    src := replace(
      src,
      'AND p.legality_revision_id = source_match.legality_revision_id',
      'AND p.legality_revision_id = effective_legality_revision_id'
    );
    EXECUTE src;
  END IF;
END
$patch_accept$;

COMMIT;
