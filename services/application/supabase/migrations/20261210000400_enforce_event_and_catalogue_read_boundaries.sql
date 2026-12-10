BEGIN;

ALTER TABLE app.event_lent_deck FORCE ROW LEVEL SECURITY;
ALTER TABLE app.event_chat_message FORCE ROW LEVEL SECURITY;

-- Caller-facing catalogue functions need the published fields and their search
-- predicates. Source receipt identifiers belong to the ingestion service.
REVOKE SELECT ON app.card_set, app.card_definition FROM authenticated;
GRANT SELECT (id, name, code, set_type, released_at, key_art_url, icon_svg_url, card_count)
  ON app.card_set TO authenticated;
GRANT SELECT (id, oracle_ref, name, is_game_changer, ub_only_oracle, type_line,
  mana_value, colors, color_identity, oracle_tags, edhrec_rank, stage2_playable, mana_cost)
  ON app.card_definition TO authenticated;

COMMIT;
