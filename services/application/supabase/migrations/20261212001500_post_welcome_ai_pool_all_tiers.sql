-- Passive Welcome-Milestone tiering:
-- - Collection Play during Welcome Milestones strictly draws starter decks (<= Bracket 2 in Commander).
-- - Once outside Welcome Milestones (or in Open Play without an explicit tier), AI draws across
--   all eligible active decks in the format (both competitive and starter).
BEGIN;

DO $tiers$
DECLARE
  src text := replace(pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure), chr(13), '');
  old_guard text := $g$  IF play_mode = 'collection' THEN
    IF welcome_active THEN
      req_tier := 'starter';
    ELSIF req_tier IS NULL AND fmt_key <> 'commander' THEN
      req_tier := 'competitive';
    END IF;
  END IF;$g$;
  new_guard text := $g$  IF play_mode = 'collection' AND welcome_active THEN
    req_tier := 'starter';
  END IF;$g$;
  old_order text := $o$    CASE WHEN req_tier IS NOT NULL THEN 0
      WHEN pool.tier = 'competitive' THEN 0
      ELSE 1
    END,$o$;
BEGIN
  IF position(old_guard IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown AI pool Collection tier guard in select_ai_pool_deck';
  END IF;
  IF position(old_order IN src) = 0 THEN
    RAISE EXCEPTION 'Unknown AI pool tier ORDER BY clause in select_ai_pool_deck';
  END IF;
  src := replace(src, old_guard, new_guard);
  src := replace(src, old_order, '');
  EXECUTE src;
END $tiers$;

COMMIT;
