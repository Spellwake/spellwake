-- Guarantee that the 3 core free starter cosmetics referenced by
-- SPELLWAKE_FREE_BACK_ID / SPELLWAKE_FREE_SLEEVE_ID / SPELLWAKE_FREE_DICE_ID
-- exist on any fresh database initialized solely from migrations (dev or prod),
-- without requiring a separate local pilot bootstrap script.
BEGIN;

INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description
)
VALUES
  (
    '00000000-0000-4000-8000-000000000001',
    'back',
    'preview-back-classic',
    'active',
    true,
    'Spellwake Midnight Back',
    'Spellwake Midnight Back',
    'Flat smooth cardstock back using the official Spellwake intertwined flame emblem and matching midnight-navy palette.'
  ),
  (
    '00000000-0000-4000-8000-000000000002',
    'sleeve',
    'preview-sleeve-classic',
    'active',
    true,
    'Spellwake Midnight Matte',
    'Spellwake Midnight Matte',
    'Clean midnight-navy pebbled matte sleeve with the official Spellwake emblem and pinched heat-welded edges.'
  ),
  (
    '00000000-0000-4000-8000-000000000003',
    'dice',
    'default-dice-classic-charcoal',
    'active',
    true,
    'Classic Charcoal Full Set',
    'Classic Charcoal Full Set',
    'Matte charcoal tabletop resin polyhedral dice set (d2 Coin + d4–d20) with warm gold numerals.'
  )
ON CONFLICT (id) DO NOTHING;

-- Grant all active free cosmetics to any existing non-deleted accounts.
INSERT INTO app.cosmetic_grant (account_id, cosmetic_id, source_kind, state)
SELECT a.id, c.id, 'free', 'active'
FROM app.account a
CROSS JOIN app.cosmetic c
WHERE a.state <> 'deleted'
  AND c.is_free = true
  AND c.state = 'active'
ON CONFLICT DO NOTHING;

COMMIT;
