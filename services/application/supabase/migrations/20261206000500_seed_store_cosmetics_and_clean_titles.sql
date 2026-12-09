-- Seed all 50 approved paid store cosmetics (1 card back, 36 sleeves, 11 full dice sets,
-- and 2 featured playmats) and clean parenthetical suffixes from museum playmat titles.
BEGIN;

-- 1. Clean parenthetical suffixes from museum playmat titles.
UPDATE app.cosmetic
SET
  name = 'Under the Wave off Kanagawa',
  display_name = 'Under the Wave off Kanagawa'
WHERE id = 'e0000003-0001-4000-8000-000000000041';

UPDATE app.cosmetic
SET
  name = 'Poppy Field',
  display_name = 'Poppy Field'
WHERE id = 'e0000003-0001-4000-8000-000000000052';

-- 2. Seed all 50 paid store cosmetics (idempotent upsert).
INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity
)
VALUES
  -- Promoted Store Card Back ($1.99)
  ('e0000005-0001-4000-8000-000000000001', 'back', 'store-back-spellwake-gilded-obsidian', 'active', false, 'Spellwake Gilded Obsidian Back', 'Spellwake Gilded Obsidian Back', 'Flat obsidian cardstock back with the official Spellwake emblem and chamfered double 24k gold frame that dynamically sparkles in 3D.', 199, 'rare'),

  -- 24 Classic Solid Color Sleeves ($0.49 each)
  ('e0000005-0001-4000-8000-000000000002', 'sleeve', 'store-solid-blood-red-matte', 'active', false, 'Blood Red Matte', 'Blood Red Matte', 'Classic Blood Red tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000003', 'sleeve', 'store-solid-blood-red-gloss', 'active', false, 'Blood Red Gloss', 'Blood Red Gloss', 'Classic Blood Red tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000004', 'sleeve', 'store-solid-royal-sapphire-matte', 'active', false, 'Royal Sapphire Matte', 'Royal Sapphire Matte', 'Classic Royal Sapphire tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000005', 'sleeve', 'store-solid-royal-sapphire-gloss', 'active', false, 'Royal Sapphire Gloss', 'Royal Sapphire Gloss', 'Classic Royal Sapphire tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000006', 'sleeve', 'store-solid-forest-emerald-matte', 'active', false, 'Forest Emerald Matte', 'Forest Emerald Matte', 'Classic Forest Emerald tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000007', 'sleeve', 'store-solid-forest-emerald-gloss', 'active', false, 'Forest Emerald Gloss', 'Forest Emerald Gloss', 'Classic Forest Emerald tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000008', 'sleeve', 'store-solid-ivory-pearl-matte', 'active', false, 'Ivory Pearl Matte', 'Ivory Pearl Matte', 'Classic Ivory Pearl tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000009', 'sleeve', 'store-solid-ivory-pearl-gloss', 'active', false, 'Ivory Pearl Gloss', 'Ivory Pearl Gloss', 'Classic Ivory Pearl tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000010', 'sleeve', 'store-solid-imperial-gold-matte', 'active', false, 'Imperial Gold Matte', 'Imperial Gold Matte', 'Classic Imperial Gold tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000011', 'sleeve', 'store-solid-imperial-gold-gloss', 'active', false, 'Imperial Gold Gloss', 'Imperial Gold Gloss', 'Classic Imperial Gold tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000012', 'sleeve', 'store-solid-amethyst-violet-matte', 'active', false, 'Amethyst Violet Matte', 'Amethyst Violet Matte', 'Classic Amethyst Violet tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000013', 'sleeve', 'store-solid-amethyst-violet-gloss', 'active', false, 'Amethyst Violet Gloss', 'Amethyst Violet Gloss', 'Classic Amethyst Violet tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000014', 'sleeve', 'store-solid-burnt-ember-matte', 'active', false, 'Burnt Ember Matte', 'Burnt Ember Matte', 'Classic Burnt Ember tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000015', 'sleeve', 'store-solid-burnt-ember-gloss', 'active', false, 'Burnt Ember Gloss', 'Burnt Ember Gloss', 'Classic Burnt Ember tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000016', 'sleeve', 'store-solid-teal-abyss-matte', 'active', false, 'Teal Abyss Matte', 'Teal Abyss Matte', 'Classic Teal Abyss tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000017', 'sleeve', 'store-solid-teal-abyss-gloss', 'active', false, 'Teal Abyss Gloss', 'Teal Abyss Gloss', 'Classic Teal Abyss tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000018', 'sleeve', 'store-solid-rose-quartz-matte', 'active', false, 'Rose Quartz Matte', 'Rose Quartz Matte', 'Classic Rose Quartz tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000019', 'sleeve', 'store-solid-rose-quartz-gloss', 'active', false, 'Rose Quartz Gloss', 'Rose Quartz Gloss', 'Classic Rose Quartz tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000020', 'sleeve', 'store-solid-slate-steel-matte', 'active', false, 'Slate Steel Matte', 'Slate Steel Matte', 'Classic Slate Steel tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000021', 'sleeve', 'store-solid-slate-steel-gloss', 'active', false, 'Slate Steel Gloss', 'Slate Steel Gloss', 'Classic Slate Steel tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000022', 'sleeve', 'store-solid-deep-burgundy-matte', 'active', false, 'Deep Burgundy Matte', 'Deep Burgundy Matte', 'Classic Deep Burgundy tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000023', 'sleeve', 'store-solid-deep-burgundy-gloss', 'active', false, 'Deep Burgundy Gloss', 'Deep Burgundy Gloss', 'Classic Deep Burgundy tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000024', 'sleeve', 'store-solid-sage-moss-matte', 'active', false, 'Sage Moss Matte', 'Sage Moss Matte', 'Classic Sage Moss tournament pebbled matte sleeve with pinched heat-welded seams.', 49, 'common'),
  ('e0000005-0001-4000-8000-000000000025', 'sleeve', 'store-solid-sage-moss-gloss', 'active', false, 'Sage Moss Gloss', 'Sage Moss Gloss', 'Classic Sage Moss tournament smooth high-gloss sleeve with pinched heat-welded seams.', 49, 'common'),

  -- 6 Specialty Store Sleeves ($1.49 - $3.49)
  ('e0000005-0001-4000-8000-000000000026', 'sleeve', 'store-sleeve-blood-ruby-mirror-gloss', 'active', false, 'Blood Ruby Mirror Gloss', 'Blood Ruby Mirror Gloss', 'Deep faceted liquid pigeon-blood ruby lacquer with wet mirror clearcoat, internal gemstone fire, and rose hairline glints.', 149, 'uncommon'),
  ('e0000005-0001-4000-8000-000000000027', 'sleeve', 'store-sleeve-emerald-dual-matte', 'active', false, 'Emerald Shadow Dual Matte', 'Emerald Shadow Dual Matte', 'Forest-emerald pebbled matte outer shell with debossed botanical relief, velvet sheen, and a pitch-black Dual Matte inner liner.', 199, 'uncommon'),
  ('e0000005-0001-4000-8000-000000000028', 'sleeve', 'store-sleeve-brushed-gunmetal-brass', 'active', false, 'Brushed Gunmetal & Brass', 'Brushed Gunmetal & Brass', 'Horizontally brushed anodized gunmetal alloy with anisotropic shimmer and sparkling burnished brass frame and corner rivets.', 249, 'rare'),
  ('e0000005-0001-4000-8000-000000000029', 'sleeve', 'store-sleeve-prismatic-holo-film', 'active', false, 'Prismatic Holo Film', 'Prismatic Holo Film', 'Symmetrical silver-etched astrolabe on dark obsidian with live Airy rainbow diffraction and silver micro-glints.', 299, 'rare'),
  ('e0000005-0001-4000-8000-000000000030', 'sleeve', 'store-sleeve-gilded-foil-stamped', 'active', false, 'Gilded Foil-Stamped Obsidian', 'Gilded Foil-Stamped Obsidian', 'Velvet-obsidian pebbled matte sleeve hot-stamped with sparkling 24k gold sanctuary arch and celestial compass rose.', 349, 'rare'),
  ('e0000005-0001-4000-8000-000000000031', 'sleeve', 'store-sleeve-clear-rigid-toploader', 'active', false, 'Clear Rigid Toploader', 'Clear Rigid Toploader', 'Seamless beveled crystal-clear polycarbonate rigid 3D toploader with all four outer corners smoothly radiused and an open flat top slot.', 349, 'rare'),

  -- 6 Premium Collector Store Sleeves ($3.99 - $4.99)
  ('e0000005-0001-4000-8000-000000000032', 'sleeve', 'store-sleeve-celestial-astrolabe', 'active', false, 'Celestial Astrolabe', 'Celestial Astrolabe', 'Velvet midnight-obsidian matte collector sleeve hot-stamped with a 24k gold celestial astrolabe and live metallic micro-glints.', 399, 'mythic'),
  ('e0000005-0001-4000-8000-000000000033', 'sleeve', 'store-sleeve-blood-ruby-lacquer', 'active', false, 'Blood Ruby Art-Deco Lacquer', 'Blood Ruby Art-Deco Lacquer', 'Faceted pigeon-blood ruby piano-lacquer collector sleeve with wet mirror clearcoat, internal gemstone fire, and Art-Deco rose-gold filigree.', 399, 'mythic'),
  ('e0000005-0001-4000-8000-000000000034', 'sleeve', 'store-sleeve-obsidian-kintsugi', 'active', false, 'Obsidian Kintsugi', 'Obsidian Kintsugi', 'Matte volcanic basalt ceramic collector sleeve fractured with molten 24k gold kintsugi seams and satin lacquer glaze.', 449, 'mythic'),
  ('e0000005-0001-4000-8000-000000000035', 'sleeve', 'store-sleeve-cathedral-stained', 'active', false, 'Cathedral Stained Glass', 'Cathedral Stained Glass', 'Leaded gothic rose-window stained glass collector sleeve with deep relief caming and live iridescent thin-film glaze.', 449, 'mythic'),
  ('e0000005-0001-4000-8000-000000000036', 'sleeve', 'store-sleeve-verdant-sanctuary', 'active', false, 'Verdant Sanctuary', 'Verdant Sanctuary', 'Forest-emerald pebbled matte botanical sanctuary collector sleeve accented with burnished bronze filigree and velvet sheen.', 399, 'mythic'),
  ('e0000005-0001-4000-8000-000000000037', 'sleeve', 'store-sleeve-opaline-nacre', 'active', false, 'Opaline Mother-of-Pearl', 'Opaline Mother-of-Pearl', 'Iridescent mother-of-pearl nacre inlay collector sleeve framed in brushed platinum with live shifting pearlescent diffraction.', 499, 'mythic'),

  -- 11 Paid Store Full Dice Sets ($1.99 - $4.99)
  ('e0000005-0001-4000-8000-000000000038', 'dice', 'store-dice-molten-ember-obsidian', 'active', false, 'Molten Ember Obsidian (Full Set)', 'Molten Ember Obsidian (Full Set)', 'Volcanic obsidian stone dice veined with incandescent magma seams and glowing ember numerals, plus matching d2 Coin.', 199, 'uncommon'),
  ('e0000005-0001-4000-8000-000000000039', 'dice', 'store-dice-white-marble', 'active', false, 'White Marble Full Set', 'White Marble Full Set', 'Polished Carrara white marble dice with gold-veined veining and 24k gold-leaf numerals, plus matching d2 Coin.', 249, 'uncommon'),
  ('e0000005-0001-4000-8000-000000000040', 'dice', 'store-dice-dark-onyx', 'active', false, 'Dark Onyx Full Set', 'Dark Onyx Full Set', 'Mirror-polished black onyx gemstone dice with crisp sterling-silver numerals and matching d2 Coin.', 249, 'uncommon'),
  ('e0000005-0001-4000-8000-000000000041', 'dice', 'store-dice-astral-brass-enamel', 'active', false, 'Astral Brass Enamel (Full Set)', 'Astral Brass Enamel (Full Set)', 'Midnight-navy cloisonne enamel inlaid in antique brass frames with golden celestial numerals, plus matching d2 Coin.', 249, 'rare'),
  ('e0000005-0001-4000-8000-000000000042', 'dice', 'store-dice-labradorite-relic', 'active', false, 'Labradorite Relic (Full Set)', 'Labradorite Relic (Full Set)', 'Polished labradorite gemstone dice with iridescent blue-gold labradorescence shimmer, plus matching d2 Coin.', 299, 'rare'),
  ('e0000005-0001-4000-8000-000000000043', 'dice', 'store-dice-opalite-moonstone-store', 'active', false, 'Opalite Moonstone (Full Set)', 'Opalite Moonstone (Full Set)', 'Luminous milky opalite moonstone dice with warm peach-blue opalescent glow and silver numerals, plus matching d2 Coin.', 299, 'rare'),
  ('e0000005-0001-4000-8000-000000000044', 'dice', 'store-dice-dichroic-prism-crystal', 'active', false, 'Dichroic Prism Crystal (Full Set)', 'Dichroic Prism Crystal (Full Set)', 'Optical crystal dice with live rainbow thin-film dichroic refraction and mirror-silver numerals, plus matching d2 Coin.', 349, 'rare'),
  ('e0000005-0001-4000-8000-000000000045', 'dice', 'store-dice-aurora-nebula-resin', 'active', false, 'Aurora Nebula Resin (Full Set)', 'Aurora Nebula Resin (Full Set)', 'Deep cosmic translucent resin dice swirling with emerald-violet aurora wisps and starlight flecks, plus matching d2 Coin.', 349, 'rare'),
  ('e0000005-0001-4000-8000-000000000046', 'dice', 'store-dice-living-flame-glass', 'active', false, 'Living Flame Glass (Full Set)', 'Living Flame Glass (Full Set)', 'Hand-blown smoked borosilicate dice housing a suspended animated ember core, plus matching d2 Coin.', 499, 'mythic'),
  ('e0000005-0001-4000-8000-000000000047', 'dice', 'store-dice-hollow-filigree-cage-ruby', 'active', false, 'Hollow Filigree Cage (Full Set)', 'Hollow Filigree Cage (Full Set)', 'Intricate cast antique-brass hollow filigree cage dice cradling a faceted ruby core, plus matching d2 Coin.', 499, 'mythic'),
  ('e0000005-0001-4000-8000-000000000048', 'dice', 'store-dice-chrono-astrolabe-cage', 'active', false, 'Chrono-Astrolabe Cage (Full Set)', 'Chrono-Astrolabe Cage (Full Set)', 'Hollow gilt-platinum astrolabe cage dice with suspended sapphire clockwork core, plus matching d2 Coin.', 499, 'mythic'),

  -- 2 Featured Store Playmats ($2.99 - $3.99)
  ('e0000003-0001-4000-8000-000000000059', 'playmat', 'store-playmat-moonlit-atelier-playmat', 'active', false, 'Moonlit Atelier', 'Moonlit Atelier', 'Silver-moonlit navy atelier playmat with fine celestial filigree border and stitched edge.', 299, 'rare'),
  ('e0000003-0001-4000-8000-000000000060', 'playmat', 'store-playmat-obsidian-gold-filigree-mat', 'active', false, 'Obsidian Gold Filigree', 'Obsidian Gold Filigree', 'Deep obsidian collector playmat inlaid with luminous 24k gold sanctuary filigree and gold-trimmed edge.', 399, 'mythic')
ON CONFLICT (id) DO UPDATE SET
  kind = EXCLUDED.kind,
  asset_ref = EXCLUDED.asset_ref,
  state = EXCLUDED.state,
  is_free = EXCLUDED.is_free,
  display_name = EXCLUDED.display_name,
  name = EXCLUDED.name,
  description = EXCLUDED.description,
  price_cents = EXCLUDED.price_cents,
  rarity = EXCLUDED.rarity;

COMMIT;
