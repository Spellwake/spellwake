-- Keep existing cosmetic IDs, ownership and rarity when replacing the art prints.
WITH prints(slug, cents) AS (
  VALUES
    ('windswept-castle', 499),
    ('dragon-and-tiger', 349),
    ('twilight-in-the-wilderness', 349),
    ('rocky-wooded-landscape', 299),
    ('landscape-with-castle-and-shepherds', 299),
    ('landscape-with-a-windmill', 299),
    ('water-lily-pond', 349),
    ('branch-hill-pond', 299),
    ('under-the-wave-off-kanagawa', 349),
    ('marine', 299),
    ('boats-at-berck-sur-mer', 299),
    ('mount-vesuvius-at-midnight', 349),
    ('burning-of-houses-of-parliament', 349),
    ('rocky-mountains-landers-peak', 349),
    ('northeaster', 349),
    ('tiger-in-bamboo', 299),
    ('barks-fleeing-before-the-storm', 299),
    ('cliff-walk-at-pourville', 299),
    ('the-poets-garden', 299),
    ('poppy-field-giverny', 299),
    ('the-petite-creuse-river', 299)
)
UPDATE app.cosmetic AS cosmetic
SET price_cents = prints.cents,
    preview_url = '/playmats/' || prints.slug || '.webp'
FROM prints
WHERE cosmetic.kind = 'playmat'
  AND cosmetic.asset_ref = 'playmat:art:' || prints.slug;
