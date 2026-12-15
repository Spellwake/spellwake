-- Composite index so per-format legality_revision existence probes (used by
-- app.ai_pool_bracket_rules, app.import_ai_pool_deck_v2, and legality reconciliation)
-- use an O(log N) index lookup instead of scanning hundreds of thousands of rows per format
-- once multiple Scryfall legality revisions accumulate.
CREATE INDEX IF NOT EXISTS card_legality_rev_format_idx
  ON app.card_legality (legality_revision_id, format_id);
