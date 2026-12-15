BEGIN;

-- Seed the six core ordinary paper formats alongside the previously seeded
-- extended and computed paper formats (Zero-Alchemy: never alchemy/historic/timeless/brawl).
INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES
  ('standard', 'Standard', 1, 0),
  ('pioneer', 'Pioneer', 1, 0),
  ('modern', 'Modern', 1, 0),
  ('legacy', 'Legacy', 1, 0),
  ('vintage', 'Vintage', 1, 0),
  ('commander', 'Commander', 1, 0)
ON CONFLICT (key) DO NOTHING;

COMMIT;
