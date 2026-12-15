-- Align `app.is_excluded_non_product_set` with `crates/contracts/catalogue-policy.v1.json`:
-- - Keeps `sunf` (Unfinity Sticker Sheets, physically opened in `unf` Draft Boosters)
-- - Keeps the 12 sealed collector/gold-border sets (`30a`, `ced`, `cei`, `ptc`, `wc97`-`wc04`)
-- - Keeps the 5 official Un-sets (`ugl`, `unh`, `ust`, `und`, `unf`) and Mystery Booster playtest (`mb2`, `cmb1`, `cmb2`)
-- - Excludes all 20 oversized/trophy memorabilia sets (`o90p`, `ovnt`, `olgc`, `oc13`-`oc21`, `oafr`, etc.)
-- - Excludes `in_game_only` sets (tokens, Planechase, Archenemy, PvE Challenge Decks) from collectible
--   site reads while keeping them supported in the parser, rules engine, and battlefield renderer.

CREATE OR REPLACE FUNCTION app.is_excluded_non_product_set(
  p_set_code text,
  p_set_name text
) RETURNS boolean
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
  SELECT
    lower(coalesce(p_set_code, '')) = ANY (ARRAY[
      -- Excluded non-product / internal / convention / Vanguard sets
      'da1', 'h17', 'hho', 'ounk', 'pcel',
      'ph17', 'ph18', 'ph19', 'ph20', 'ph21', 'ph22', 'ph23',
      'phel', 'phtr', 'pmic', 'ppc1', 'pssc', 'ptg', 'punk', 'pvan',
      'thp1', 'thp2', 'thp3', 'unk',
      -- Excluded oversized display & 1-of-1 championship trophy memorabilia sets
      'o90p', 'oafc', 'oafr', 'oc13', 'oc14', 'oc15', 'oc16', 'oc17',
      'oc18', 'oc19', 'oc20', 'oc21', 'ocm1', 'ocmd', 'olep', 'olgc',
      'omic', 'ovnt', 'ovoc', 'pcmd',
      -- In-game-only hosted game-mode supplements (Planechase, Archenemy, PvE Challenge Decks)
      'oarc', 'oe01', 'ohop', 'opc2', 'opca', 'tbth', 'tdag', 'tfth'
    ])
    OR coalesce(p_set_name, '') ILIKE '% Tokens'
    OR coalesce(p_set_name, '') ILIKE 'League Tokens%'
    OR coalesce(p_set_name, '') ILIKE '% Minigames'
    OR coalesce(p_set_name, '') ILIKE '% Art Series'
    OR coalesce(p_set_name, '') ILIKE '% Front Cards'
    OR coalesce(p_set_name, '') ILIKE '% Substitute Cards'
    OR coalesce(p_set_name, '') ILIKE '% Substitue Cards';
$$;

GRANT EXECUTE ON FUNCTION app.is_excluded_non_product_set(text, text)
  TO authenticated, service_role;
