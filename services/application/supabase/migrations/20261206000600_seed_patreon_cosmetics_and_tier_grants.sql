-- Seed all 20 canonical Patreon exclusive cosmetics (5 tiers x sleeve, back, dice, playmat),
-- wire cumulative app.tier_cosmetic mappings automatically for every app.supporter_tier by rank,
-- and backfill grants for all existing paid Patreon memberships.
BEGIN;

-- 1. Seed all 20 Patreon Exclusive cosmetics (is_free = false, price_cents = NULL so never sold in store).
INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity
)
VALUES
  -- Tier I: Initiate (rank 1)
  (
    'e0000006-0001-4000-8000-000000000001',
    'sleeve',
    'patreon-01-initiate-sleeve',
    'active',
    false,
    'Initiate Compass Matte Sleeve',
    'Initiate Compass Matte Sleeve',
    'Dusk-indigo micro-pebbled matte sleeve with parchment interior lip and debossed compass crest. Patreon Tier I exclusive.',
    NULL,
    'uncommon'
  ),
  (
    'e0000006-0001-4000-8000-000000000002',
    'back',
    'patreon-01-initiate-back',
    'active',
    false,
    'Initiate Grimoire Card Back',
    'Initiate Grimoire Card Back',
    'Blind-tooled dusk leatherette card back with brass astrolabe rules and glowing amber spark. Patreon Tier I exclusive.',
    NULL,
    'uncommon'
  ),
  (
    'e0000006-0001-4000-8000-000000000003',
    'dice',
    'patreon-01-initiate-dice',
    'active',
    false,
    'Initiate First Spark Dice (Full Set)',
    'Initiate First Spark Dice (Full Set)',
    'Smoked slate-stone beveled dice with V-carved antique-brass numerals and amber spark 20, plus matching d2 Coin. Patreon Tier I exclusive.',
    NULL,
    'uncommon'
  ),
  (
    'e0000006-0001-4000-8000-000000000004',
    'playmat',
    'patreon-01-initiate-playmat',
    'active',
    false,
    'Initiate Apprentice Playmat',
    'Initiate Apprentice Playmat',
    'Stitched dusk-indigo neoprene playmat with compass cartography and antique-brass overlock. Patreon Tier I exclusive.',
    NULL,
    'uncommon'
  ),

  -- Tier II: Adept (rank 2)
  (
    'e0000006-0001-4000-8000-000000000005',
    'sleeve',
    'patreon-02-adept-sleeve',
    'active',
    false,
    'Adept Moonlit Rune Sleeve',
    'Adept Moonlit Rune Sleeve',
    'Twilight-teal dual-matte sleeve with brushed-silver collar and etched silver rune circles. Patreon Tier II exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000006',
    'back',
    'patreon-02-adept-back',
    'active',
    false,
    'Adept Moonstone Grimoire Back',
    'Adept Moonstone Grimoire Back',
    'Silver-edged rune-grimoire card back with lunation arcs and adularescent Moonstone cabochon. Patreon Tier II exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000007',
    'dice',
    'patreon-02-adept-dice',
    'active',
    false,
    'Adept Moonstone Rune Dice (Full Set)',
    'Adept Moonstone Rune Dice (Full Set)',
    'Translucent twilight-teal Moonstone dice with ice-blue adularescent schiller and sterling inlay, plus matching d2 Coin. Patreon Tier II exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000008',
    'playmat',
    'patreon-02-adept-playmat',
    'active',
    false,
    'Adept Lunar Astrolabe Playmat',
    'Adept Lunar Astrolabe Playmat',
    'Sterling-silver whipstitched twilight-teal neoprene playmat with 24 geometric runes. Patreon Tier II exclusive.',
    NULL,
    'rare'
  ),

  -- Tier III: Mage (rank 3)
  (
    'e0000006-0001-4000-8000-000000000009',
    'sleeve',
    'patreon-03-mage-sleeve',
    'active',
    false,
    'Mage Stormglass Foil Sleeve',
    'Mage Stormglass Foil Sleeve',
    'Midnight-cobalt satin-gloss sleeve with selective antique-brass and cyan-violet lightning foil. Patreon Tier III exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000010',
    'back',
    'patreon-03-mage-back',
    'active',
    false,
    'Mage Arcane Tome Card Back',
    'Mage Arcane Tome Card Back',
    'Indigo-obsidian bookbinding card back with inlaid brass clasps and stormglass diffraction oval. Patreon Tier III exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000011',
    'dice',
    'patreon-03-mage-dice',
    'active',
    false,
    'Mage Stormglass Living-Core Dice (Full Set)',
    'Mage Stormglass Living-Core Dice (Full Set)',
    'Borosilicate sapphire resin dice refracting a bottled spell-flame orb and starlight flakes, plus matching d2 Coin. Patreon Tier III exclusive.',
    NULL,
    'rare'
  ),
  (
    'e0000006-0001-4000-8000-000000000012',
    'playmat',
    'patreon-03-mage-playmat',
    'active',
    false,
    'Mage Spellweaver Playmat',
    'Mage Spellweaver Playmat',
    'Antique-gold overlock stitched stormglass neoprene playmat with woven metallic spell circles. Patreon Tier III exclusive.',
    NULL,
    'rare'
  ),

  -- Tier IV: Archmage (rank 4)
  (
    'e0000006-0001-4000-8000-000000000013',
    'sleeve',
    'patreon-04-archmage-sleeve',
    'active',
    false,
    'Archmage Astral Astrolabe Sleeve',
    'Archmage Astral Astrolabe Sleeve',
    'Obsidian-amethyst velvet-matte sleeve with prismatic foil-stamped planetary orbits and star glints. Patreon Tier IV exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000014',
    'back',
    'patreon-04-archmage-back',
    'active',
    false,
    'Archmage Astral Vault Card Back',
    'Archmage Astral Vault Card Back',
    'Royal obsidian-amethyst card back with brushed platinum frame and iridescent 8-point star compass. Patreon Tier IV exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000015',
    'dice',
    'patreon-04-archmage-dice',
    'active',
    false,
    'Archmage Astrolabe Cage Dice (Full Set)',
    'Archmage Astrolabe Cage Dice (Full Set)',
    'Hollow platinum and champagne-gold cages housing 3 counter-rotating astrolabe rings and amethyst core, plus matching d2 Coin. Patreon Tier IV exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000016',
    'playmat',
    'patreon-04-archmage-playmat',
    'active',
    false,
    'Archmage Celestial Star-Chart Playmat',
    'Archmage Celestial Star-Chart Playmat',
    'Double-stitched champagne-gold neoprene playmat with metallic platinum and gold star meridians. Patreon Tier IV exclusive.',
    NULL,
    'mythic'
  ),

  -- Tier V: Benefactor (rank 5)
  (
    'e0000006-0001-4000-8000-000000000017',
    'sleeve',
    'patreon-05-benefactor-sleeve',
    'active',
    false,
    'Benefactor Eternal Forge Sleeve',
    'Benefactor Eternal Forge Sleeve',
    'Crushed burgundy-obsidian velvet sleeve with embossed 24k gold sovereign crown and sunburst. Patreon Tier V exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000018',
    'back',
    'patreon-05-benefactor-back',
    'active',
    false,
    'Benefactor Royal Heirloom Back',
    'Benefactor Royal Heirloom Back',
    'Gilt-beveled heirloom card back with twin sovereign crowns, ruby corner studs, and ruby diamond. Patreon Tier V exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000019',
    'dice',
    'patreon-05-benefactor-dice',
    'active',
    false,
    'Benefactor 24k Ruby Relic Dice (Full Set)',
    'Benefactor 24k Ruby Relic Dice (Full Set)',
    'Cast 24k gold and obsidian hollow relic cages cradling faceted pigeon-blood ruby and ember heart, plus matching d2 Coin. Patreon Tier V exclusive.',
    NULL,
    'mythic'
  ),
  (
    'e0000006-0001-4000-8000-000000000020',
    'playmat',
    'patreon-05-benefactor-playmat',
    'active',
    false,
    'Benefactor Sovereign Velvet Playmat',
    'Benefactor Sovereign Velvet Playmat',
    'Braided 24k gold stitched burgundy-obsidian velvet neoprene playmat with sovereign crown watermark. Patreon Tier V exclusive.',
    NULL,
    'mythic'
  )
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

-- 2. Map every Patreon tier cumulatively by rank (rank >= required_rank unlocks all cosmetics up to that tier).
-- Triggered automatically whenever a supporter_tier is inserted or its rank changes so newly configured
-- production Patreon tiers immediately inherit their full cosmetic entitlements.
CREATE OR REPLACE FUNCTION app.sync_patreon_tier_cosmetics(p_tier_id uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_rank bigint;
BEGIN
  SELECT rank INTO v_rank FROM app.supporter_tier WHERE id = p_tier_id;
  IF v_rank IS NULL OR v_rank < 1 THEN
    RETURN;
  END IF;

  INSERT INTO app.tier_cosmetic (tier_id, cosmetic_id)
  SELECT p_tier_id, m.cosmetic_id
  FROM (
    VALUES
      -- Tier I (Initiate, rank >= 1)
      (1, 'e0000006-0001-4000-8000-000000000001'::uuid),
      (1, 'e0000006-0001-4000-8000-000000000002'::uuid),
      (1, 'e0000006-0001-4000-8000-000000000003'::uuid),
      (1, 'e0000006-0001-4000-8000-000000000004'::uuid),
      -- Tier II (Adept, rank >= 2)
      (2, 'e0000006-0001-4000-8000-000000000005'::uuid),
      (2, 'e0000006-0001-4000-8000-000000000006'::uuid),
      (2, 'e0000006-0001-4000-8000-000000000007'::uuid),
      (2, 'e0000006-0001-4000-8000-000000000008'::uuid),
      -- Tier III (Mage, rank >= 3)
      (3, 'e0000006-0001-4000-8000-000000000009'::uuid),
      (3, 'e0000006-0001-4000-8000-000000000010'::uuid),
      (3, 'e0000006-0001-4000-8000-000000000011'::uuid),
      (3, 'e0000006-0001-4000-8000-000000000012'::uuid),
      -- Tier IV (Archmage, rank >= 4)
      (4, 'e0000006-0001-4000-8000-000000000013'::uuid),
      (4, 'e0000006-0001-4000-8000-000000000014'::uuid),
      (4, 'e0000006-0001-4000-8000-000000000015'::uuid),
      (4, 'e0000006-0001-4000-8000-000000000016'::uuid),
      -- Tier V (Benefactor, rank >= 5)
      (5, 'e0000006-0001-4000-8000-000000000017'::uuid),
      (5, 'e0000006-0001-4000-8000-000000000018'::uuid),
      (5, 'e0000006-0001-4000-8000-000000000019'::uuid),
      (5, 'e0000006-0001-4000-8000-000000000020'::uuid)
  ) AS m(min_rank, cosmetic_id)
  JOIN app.cosmetic c ON c.id = m.cosmetic_id AND c.state = 'active'
  WHERE v_rank >= m.min_rank
  ON CONFLICT (tier_id, cosmetic_id) DO NOTHING;
END $$;

REVOKE ALL ON FUNCTION app.sync_patreon_tier_cosmetics(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sync_patreon_tier_cosmetics(uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.tg_sync_patreon_tier_cosmetics() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM app.sync_patreon_tier_cosmetics(NEW.id);
  RETURN NULL;
END $$;

DROP TRIGGER IF EXISTS sync_supporter_tier_cosmetics ON app.supporter_tier;
CREATE TRIGGER sync_supporter_tier_cosmetics
  AFTER INSERT OR UPDATE OF rank ON app.supporter_tier
  FOR EACH ROW EXECUTE FUNCTION app.tg_sync_patreon_tier_cosmetics();

-- Sync all currently configured supporter tiers right away.
SELECT app.sync_patreon_tier_cosmetics(id) FROM app.supporter_tier;

-- 3. Backfill app.cosmetic_grant for every existing paid Patreon payment whose account is active.
INSERT INTO app.cosmetic_grant (account_id, cosmetic_id, source_kind, patreon_payment_id, state)
SELECT
  m.account_id,
  tc.cosmetic_id,
  'patreon_payment',
  p.id,
  'active'
FROM app.patreon_payment p
JOIN app.patreon_membership m ON m.id = p.membership_id
JOIN app.account a ON a.id = m.account_id AND a.state <> 'deleted'
JOIN app.tier_cosmetic tc ON tc.tier_id = p.tier_id
WHERE p.state = 'paid'
ON CONFLICT DO NOTHING;

COMMIT;
