-- Run after loading the inaugural curated pool and publishing its legality.
-- Request competitive opponents even during welcome to verify the tier override.
BEGIN;
DO $tiers$
DECLARE
  welcome boolean;
  query jsonb;
  answer jsonb;
  seen uuid[];
  expected integer;
BEGIN
  FOREACH welcome IN ARRAY ARRAY[true, false] LOOP
    seen := ARRAY[]::uuid[];
    expected := CASE WHEN welcome THEN 6 ELSE 12 END;
    query := jsonb_build_object(
      'formatKey', 'crucible', 'playMode', 'collection',
      'tier', 'competitive', 'welcomeMilestonesActive', welcome
    );
    FOR i IN 1..expected LOOP
      answer := app.select_ai_pool_deck(query || jsonb_build_object('excludeDeckIds', seen));
      IF answer->>'found' IS DISTINCT FROM 'true'
         OR answer->>'tier' IS DISTINCT FROM (CASE WHEN welcome THEN 'starter' ELSE 'competitive' END)
         OR (answer->>'deckId')::uuid = ANY(seen) THEN
        RAISE EXCEPTION 'Unexpected AI selection % with welcome %: %', i, welcome, answer;
      END IF;
      seen := array_append(seen, (answer->>'deckId')::uuid);
    END LOOP;
    -- Exclusions are soft preferences. A repeat must stay in the welcome tier.
    IF welcome THEN
      answer := app.select_ai_pool_deck(query || jsonb_build_object('excludeDeckIds', seen));
      IF answer->>'tier' IS DISTINCT FROM 'starter' THEN
        RAISE EXCEPTION 'Welcome fallback escaped the starter pool: %', answer;
      END IF;
    END IF;
    RAISE NOTICE 'Selected % different decks with welcome %', cardinality(seen), welcome;
  END LOOP;
END
$tiers$;
ROLLBACK;
