-- Before dedicated welcome lists existed, some competitive Crucible seeds
-- were marked starter. An older API worker can still replay those lists.
-- Only deliberately tagged Crucible seeds may enter the welcome pool.
DO $welcome_ai$
DECLARE
  src text := pg_get_functiondef('app.import_ai_pool_deck_v2(jsonb,uuid,uuid)'::regprocedure);
  anchor text := $match$ELSIF explicit_tier IN ('starter', 'competitive') THEN$match$;
BEGIN
  IF strpos(src, anchor) = 0 OR strpos(src, 'INTO archetype_tags_') NOT BETWEEN 1 AND strpos(src, anchor) THEN
    RAISE EXCEPTION 'Unexpected AI import tier resolution';
  END IF;
  EXECUTE replace(src, anchor, $rule$ELSIF fmt = 'crucible' AND provider = 'curated_seed'
      AND NOT ('welcome' = ANY(archetype_tags_)) THEN
    resolved_tier := 'competitive';
  $rule$ || anchor);
END
$welcome_ai$;

UPDATE app.ai_system_pool_entry
SET tier = 'competitive'
WHERE format_key = 'crucible' AND source_provider = 'curated_seed'
  AND tier = 'starter' AND NOT ('welcome' = ANY(archetype_tags));
