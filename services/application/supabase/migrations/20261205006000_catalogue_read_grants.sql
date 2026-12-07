-- Restore SELECT grants for authenticated on RLS-protected catalogue tables
-- so SECURITY INVOKER RPCs (read_my_cards, read_my_printings, read_my_sets,
-- read_my_catalogue) can read visible catalogue rows under their existing RLS
-- policies (catalogue_card_read, catalogue_printing_read, catalogue_set_read).

GRANT SELECT ON app.card_definition, app.printing, app.card_set TO authenticated;
