BEGIN;

-- Inlining duplicates the correlated legality probe for both arms of the
-- inventory filter, per deck. Resolve it once per format before the join.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.ai_pool_bracket_rules()'::regprocedure);
  marker text := 'latest_revs AS (';
BEGIN
  IF cardinality(string_to_array(src, marker)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected AI pool inventory revision query';
  END IF;
  EXECUTE replace(src, marker, 'latest_revs AS MATERIALIZED (');
END $migration$;

-- The same sync also reconciles existing decks. Normalize each deck entry
-- and each published combo once, instead of scanning and normalizing the
-- entire manifest for every deck. Match both names within the same deck.
DO $migration$
DECLARE
  src text := replace(pg_get_functiondef('app.reconcile_ai_system_pool_legality(uuid)'::regprocedure), chr(13), '');
  first_pos integer := strpos(src, 'WITH deck_cards AS (');
  last_pos integer := strpos(src, 'UPDATE app.ai_system_pool_entry e' || chr(10) || '  SET game_changer_count');
BEGIN
  IF first_pos = 0 OR last_pos <= first_pos THEN
    RAISE EXCEPTION 'Unexpected AI pool bracket reconciliation query';
  END IF;
  EXECUTE overlay(src PLACING $query$WITH deck_cards AS MATERIALIZED (
    SELECT e.deck_id, de.quantity, c.is_game_changer,
      app.normalize_card_lookup_name(c.name) AS full_norm,
      app.normalize_card_lookup_name(split_part(c.name, ' // ', 1)) AS front_norm
    FROM app.ai_system_pool_entry e
    JOIN app.deck d ON d.id = e.deck_id
    JOIN app.deck_entry de ON de.revision_id = d.current_revision_id
    JOIN app.card_definition c ON c.id = de.definition_id
    WHERE e.active AND e.commander_bracket IS NOT NULL
  ),
  deck_names AS MATERIALIZED (
    SELECT deck_id, full_norm AS name FROM deck_cards
    UNION ALL
    SELECT deck_id, front_norm FROM deck_cards WHERE front_norm <> full_norm
  ),
  combos AS MATERIALIZED (
    SELECT app.normalize_card_lookup_name(coalesce(combo->>'cardA', '')) AS a,
           app.normalize_card_lookup_name(coalesce(combo->>'cardB', '')) AS b
    FROM jsonb_array_elements(combos_json) combo
  ),
  combo_decks AS (
    SELECT DISTINCT a.deck_id
    FROM combos c
    JOIN deck_names a ON a.name = c.a
    JOIN deck_names b ON b.deck_id = a.deck_id AND b.name = c.b
  ),
  deck_counts AS (
    SELECT deck_id,
      coalesce(sum(quantity) FILTER (WHERE is_game_changer), 0)::int AS new_gc,
      coalesce(sum(quantity) FILTER (WHERE full_norm = ANY(fast_mana_list) OR front_norm = ANY(fast_mana_list)), 0) AS fm_count,
      coalesce(sum(quantity) FILTER (WHERE full_norm = ANY(mld_list) OR front_norm = ANY(mld_list)), 0) AS mld_count,
      coalesce(sum(quantity) FILTER (WHERE full_norm = ANY(extra_turn_list) OR front_norm = ANY(extra_turn_list)), 0) AS et_count
    FROM deck_cards
    GROUP BY deck_id
  ),
  deck_floors AS (
    SELECT dc.deck_id, dc.new_gc,
      CASE
        WHEN dc.new_gc >= 7 OR dc.fm_count >= 4 OR dc.mld_count > 0 THEN 5
        WHEN dc.new_gc >= 4 OR dc.fm_count >= 1 OR dc.et_count >= 2 OR cd.deck_id IS NOT NULL THEN 4
        WHEN dc.new_gc >= 1 THEN 3
        ELSE 1
      END AS required_floor
    FROM deck_counts dc
    LEFT JOIN combo_decks cd ON cd.deck_id = dc.deck_id
  )
  $query$ FROM first_pos FOR last_pos - first_pos);
END $migration$;

COMMIT;
