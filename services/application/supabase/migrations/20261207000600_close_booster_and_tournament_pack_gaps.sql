-- Close booster & tournament_pack collation gaps:
-- 1. Deactivate 8 synthetic booster SKUs for precon-only sets that never had booster packs in MTGJSON.
-- 2. Allow `tournament_pack` (Alpha/Beta/Unlimited/Revised/etc. Starter Decks & Tournament Packs)
--    to use their exact MTGJSON `booster_config_json` + `sealed_product_sheet` collation in `app.open_pack`.

UPDATE app.sealed_product
SET active = false
WHERE sku_key IN (
  -- 10 synthetic booster packs for precon/reprint-only sets that never had boosters in MTGJSON
  'ath-anthologies-booster-pack',
  'btd-beatdown-box-set-booster-pack',
  'e01-archenemy-nicol-bolas-draft-booster',
  'gk1-grn-guild-kit-draft-booster',
  'gk2-rna-guild-kit-draft-booster',
  'gs1-global-series-jiang-yanggu-mu-yanling-draft-booster',
  'itp-introductory-two-player-set-booster-pack',
  'slx-universes-within-draft-booster',
  'tsb-time-spiral-timeshifted-draft-booster',
  'und-unsanctioned-draft-booster',
  -- 10 matching synthetic booster boxes that never existed in real Magic / MTGJSON
  'ath-anthologies-booster-box',
  'btd-beatdown-box-set-booster-box',
  'e01-archenemy-nicol-bolas-booster-box',
  'gk1-grn-guild-kit-booster-box',
  'gk2-rna-guild-kit-booster-box',
  'gs1-global-series-jiang-yanggu-mu-yanling-booster-box',
  'itp-introductory-two-player-set-booster-box',
  'slx-universes-within-booster-box',
  'tsb-time-spiral-timeshifted-booster-box',
  'und-unsanctioned-booster-box',
  -- 3 synthetic bundles that Wizards never printed
  'cmm-bundle',
  'inr-bundle',
  'j25-bundle',
  -- 14 products with no resolvable MTGJSON collation or fixed card list
  's00-starter-2000-advanced-booster-pack',
  'm12-2012-core-set-booster-battle-pack',
  'm13-2013-core-set-booster-battle-pack',
  'm14-2014-core-set-booster-battle-pack',
  'dpa-duels-of-the-planeswalkers-2013-pc-steam-promo-pack',
  'dpa-duels-of-the-planeswalkers-2013-ps3-promo-pack',
  'dpa-duels-of-the-planeswalkers-2013-xbox-promo-pack',
  'dpa-duels-of-the-planeswalkers-2014-android-promo-pack',
  'dpa-duels-of-the-planeswalkers-2014-ipad-promo-pack',
  'dpa-duels-of-the-planeswalkers-2014-ps3-promo-pack',
  'dpa-duels-of-the-planeswalkers-2014-steam-promo-pack',
  'dpa-duels-of-the-planeswalkers-2014-xbox-promo-pack',
  'dpa-duels-of-the-planeswalkers-2015-promo-pack',
  'dpa-duels-of-the-planeswalkers-2015-xbox-promo-pack'
);

-- Update app.open_pack so tournament_pack prefers its MTGJSON collation when synced.
DO $$
DECLARE
  fn_def text;
  updated_def text;
BEGIN
  SELECT pg_get_functiondef('app.open_pack(uuid, uuid, uuid)'::regprocedure) INTO fn_def;

  updated_def := replace(
    fn_def,
    E'      AND NOT is_tournament_pack\n      AND container_pack_count = 1',
    E'      AND container_pack_count = 1'
  );

  updated_def := replace(
    updated_def,
    E'  ELSIF def.kind = ''sealed_product'' AND is_tournament_pack THEN',
    E'  ELSIF def.kind = ''sealed_product'' AND is_tournament_pack AND collation_sp_id IS NULL THEN'
  );

  IF updated_def <> fn_def THEN
    EXECUTE updated_def;
  END IF;
END $$;
