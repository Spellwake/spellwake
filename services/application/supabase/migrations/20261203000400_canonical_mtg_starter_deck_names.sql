-- Canonical Wizards of the Coast (MTG) color-wheel ordering for Foundations starter deck names
-- (e.g. "UB Foundations", "GW Foundations", "RW Foundations", "GU Foundations").
BEGIN;

CREATE OR REPLACE FUNCTION app.canonical_mtg_color_pair_code(
  p_color_a text,
  p_color_b text
) RETURNS text
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  a text := lower(btrim(coalesce(p_color_a, '')));
  b text := lower(btrim(coalesce(p_color_b, '')));
  s1 text := CASE a WHEN 'white' THEN 'W' WHEN 'blue' THEN 'U' WHEN 'black' THEN 'B' WHEN 'red' THEN 'R' WHEN 'green' THEN 'G' ELSE '' END;
  s2 text := CASE b WHEN 'white' THEN 'W' WHEN 'blue' THEN 'U' WHEN 'black' THEN 'B' WHEN 'red' THEN 'R' WHEN 'green' THEN 'G' ELSE '' END;
  pair text;
BEGIN
  IF s1 = '' OR s2 = '' OR s1 = s2 THEN
    RETURN s1 || s2;
  END IF;
  -- Normalize to WUBRG index order first so lookup is symmetric.
  IF strpos('WUBRG', s1) > strpos('WUBRG', s2) THEN
    pair := s2 || s1;
  ELSE
    pair := s1 || s2;
  END IF;

  -- Official WotC shortest clockwise wheel arc (GW, RW, GU flip from raw WUBRG index).
  RETURN CASE pair
    WHEN 'WG' THEN 'GW'
    WHEN 'WR' THEN 'RW'
    WHEN 'UG' THEN 'GU'
    ELSE pair
  END;
END $$;

DO $patch_starter_name$
DECLARE
  fn_def text;
BEGIN
  SELECT pg_get_functiondef('app.claim_starter_welcome_decks(text[])'::regprocedure)
  INTO fn_def;

  IF fn_def IS NOT NULL AND strpos(fn_def, 'pretty1 || '' & '' || pretty2 || '' Foundations''') > 0 THEN
    fn_def := replace(
      fn_def,
      'deck_name := pretty1 || '' & '' || pretty2 || '' Foundations'';',
      'deck_name := app.canonical_mtg_color_pair_code(c1, c2) || '' Foundations'';'
    );
    EXECUTE fn_def;
  END IF;
END $patch_starter_name$;

COMMIT;
