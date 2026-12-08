-- Register Tiny Leaders Reborn (`tlr`) as a supported official paper format
-- (Scryfall legality key: `tlr`; 50-card singleton commander format, MV <= 3).
BEGIN;

INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES ('tlr', 'Tiny Leaders Reborn', 1, 0)
ON CONFLICT (key) DO NOTHING;

COMMIT;
