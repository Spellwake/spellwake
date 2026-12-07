-- Seed the second canonical Free Default Dice Set (Classic Cream Full Set)
-- and grant all active free cosmetics to existing non-deleted accounts.
BEGIN;

INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description
)
VALUES (
  '00000000-0000-4000-8000-000000000015',
  'dice',
  'default-dice-classic-cream',
  'active',
  true,
  'Classic Cream Full Set',
  'Classic Cream Full Set',
  'Warm ivory tabletop resin polyhedral dice set (d2 Coin + d4–d20) with rich espresso-ink numerals.'
)
ON CONFLICT (id) DO UPDATE SET
  kind = EXCLUDED.kind,
  asset_ref = EXCLUDED.asset_ref,
  state = EXCLUDED.state,
  is_free = EXCLUDED.is_free,
  display_name = EXCLUDED.display_name,
  name = EXCLUDED.name,
  description = EXCLUDED.description;

-- Grant every active free cosmetic to every existing non-deleted account.
INSERT INTO app.cosmetic_grant (account_id, cosmetic_id, source_kind, state)
SELECT a.id, c.id, 'free', 'active'
FROM app.account a
CROSS JOIN app.cosmetic c
WHERE a.state <> 'deleted'
  AND c.is_free = true
  AND c.state = 'active'
ON CONFLICT DO NOTHING;

COMMIT;
