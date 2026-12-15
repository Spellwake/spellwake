-- Universal Authentic Historical Block Pack Mix Support, Prerelease Kit Default
-- for Sealed, Crucible Active Set Registry, and Prime-Time Crucible Limited Schedule:
--
-- 1. `app.limited_block_recipe`: canonical WotC historical Draft (3-pack order) and
--    Sealed (6-pack recipe) mixes for every non-standalone block set (Mirage through
--    Rivals of Ixalan). Standalone large/core/modern sets automatically resolve to
--    3x Set (Draft) / 6x Set (Sealed).
-- 2. `app.crucible_active_set`: authoritative active Crucible set list kept in sync
--    automatically by `app.publish_crucible_legality`.
-- 3. Universal resolvers:
--    - `app.resolve_limited_booster_product`: playable 14-16 card Draft/Play boosters only
--      (excludes 6-card packs, fat pack land packs, and Showdown boosters).
--    - `app.resolve_sealed_prerelease_kit`: defaults Sealed events to a real 6-pack
--      Prerelease Kit whenever the set has one, falling back to 6 authentic block boosters.
--    - `app.resolve_authentic_limited_pack_mix`, `app.format_pack_mix_label`,
--      `app.build_event_pack_mix_json`, and block-aware `app.phantom_kit_boosters`.
-- 4. Schedule update (Crucible gets prime Friday/Saturday Limited slots, Standard gets
--    secondary slots; 3 Crucible + 3 Standard Drafts on Friday [2 Keeper + 1 Phantom each],
--    and 2 dedicated Saturday Keeper Sealed slots [Crucible 12 PM ET + Standard 7 PM ET]).
-- 5. Multi-pack Keeper entry support in `app.join_event_lobby` (`p_owned_pack_mix`),
--    authentic block-mix dealing in `app.deal_scheduled_phantom` (covering Mystery Draft,
--    Mystery Prerelease, Crucible Phantom Draft, and Standard Phantom Draft), and
--    calendar projection updates in `app.read_collection_event_calendar`.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Canonical Historical Block Mix Registry (`app.limited_block_recipe`)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.limited_block_recipe (
  set_code text PRIMARY KEY CHECK (set_code ~ '^[A-Z0-9]{2,8}$'),
  block_name text NOT NULL CHECK (length(btrim(block_name)) BETWEEN 1 AND 80),
  draft_pack_codes text[] NOT NULL CHECK (cardinality(draft_pack_codes) = 3),
  sealed_pack_codes text[] NOT NULL CHECK (cardinality(sealed_pack_codes) = 6)
);

ALTER TABLE app.limited_block_recipe ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.limited_block_recipe FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.limited_block_recipe
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.limited_block_recipe TO authenticated, service_role;

DROP POLICY IF EXISTS authenticated_limited_block_recipe_read ON app.limited_block_recipe;
CREATE POLICY authenticated_limited_block_recipe_read ON app.limited_block_recipe
  FOR SELECT TO authenticated
  USING (true);

INSERT INTO app.limited_block_recipe (set_code, block_name, draft_pack_codes, sealed_pack_codes) VALUES
  -- Classic 3-set blocks (pre-2011: oldest-first pack order in Draft; 3+3 or 2+2+2 in 6-pack Sealed)
  ('VIS', 'Mirage Block',            ARRAY['MIR','MIR','VIS'], ARRAY['VIS','VIS','VIS','MIR','MIR','MIR']),
  ('WTH', 'Mirage Block',            ARRAY['MIR','VIS','WTH'], ARRAY['WTH','WTH','VIS','VIS','MIR','MIR']),
  ('STH', 'Tempest Block',           ARRAY['TMP','TMP','STH'], ARRAY['STH','STH','STH','TMP','TMP','TMP']),
  ('EXO', 'Tempest Block',           ARRAY['TMP','STH','EXO'], ARRAY['EXO','EXO','STH','STH','TMP','TMP']),
  ('ULG', 'Urza Block',              ARRAY['USG','USG','ULG'], ARRAY['ULG','ULG','ULG','USG','USG','USG']),
  ('UDS', 'Urza Block',              ARRAY['USG','ULG','UDS'], ARRAY['UDS','UDS','ULG','ULG','USG','USG']),
  ('NEM', 'Masques Block',           ARRAY['MMQ','MMQ','NEM'], ARRAY['NEM','NEM','NEM','MMQ','MMQ','MMQ']),
  ('PCY', 'Masques Block',           ARRAY['MMQ','NEM','PCY'], ARRAY['PCY','PCY','NEM','NEM','MMQ','MMQ']),
  ('PLS', 'Invasion Block',          ARRAY['INV','INV','PLS'], ARRAY['PLS','PLS','PLS','INV','INV','INV']),
  ('APC', 'Invasion Block',          ARRAY['INV','PLS','APC'], ARRAY['APC','APC','PLS','PLS','INV','INV']),
  ('TOR', 'Odyssey Block',           ARRAY['ODY','ODY','TOR'], ARRAY['TOR','TOR','TOR','ODY','ODY','ODY']),
  ('JUD', 'Odyssey Block',           ARRAY['ODY','TOR','JUD'], ARRAY['JUD','JUD','TOR','TOR','ODY','ODY']),
  ('LGN', 'Onslaught Block',         ARRAY['ONS','ONS','LGN'], ARRAY['LGN','LGN','LGN','ONS','ONS','ONS']),
  ('SCG', 'Onslaught Block',         ARRAY['ONS','LGN','SCG'], ARRAY['SCG','SCG','LGN','LGN','ONS','ONS']),
  ('DST', 'Mirrodin Block',          ARRAY['MRD','MRD','DST'], ARRAY['DST','DST','DST','MRD','MRD','MRD']),
  ('5DN', 'Mirrodin Block',          ARRAY['MRD','DST','5DN'], ARRAY['5DN','5DN','DST','DST','MRD','MRD']),
  ('BOK', 'Kamigawa Block',          ARRAY['CHK','CHK','BOK'], ARRAY['BOK','BOK','BOK','CHK','CHK','CHK']),
  ('SOK', 'Kamigawa Block',          ARRAY['CHK','BOK','SOK'], ARRAY['SOK','SOK','BOK','BOK','CHK','CHK']),
  ('GPT', 'Ravnica Block',           ARRAY['RAV','RAV','GPT'], ARRAY['GPT','GPT','GPT','RAV','RAV','RAV']),
  ('DIS', 'Ravnica Block',           ARRAY['RAV','GPT','DIS'], ARRAY['DIS','DIS','GPT','GPT','RAV','RAV']),
  ('PLC', 'Time Spiral Block',       ARRAY['TSP','TSP','PLC'], ARRAY['PLC','PLC','PLC','TSP','TSP','TSP']),
  ('FUT', 'Time Spiral Block',       ARRAY['TSP','PLC','FUT'], ARRAY['FUT','FUT','PLC','PLC','TSP','TSP']),
  ('MOR', 'Lorwyn Block',            ARRAY['LRW','LRW','MOR'], ARRAY['MOR','MOR','MOR','LRW','LRW','LRW']),
  ('EVE', 'Shadowmoor Block',        ARRAY['SHM','SHM','EVE'], ARRAY['EVE','EVE','EVE','SHM','SHM','SHM']),
  ('CON', 'Alara Block',             ARRAY['ALA','ALA','CON'], ARRAY['CON','CON','CON','ALA','ALA','ALA']),
  ('ARB', 'Alara Block',             ARRAY['ALA','CON','ARB'], ARRAY['ARB','ARB','CON','CON','ALA','ALA']),
  ('WWK', 'Zendikar Block',          ARRAY['ZEN','ZEN','WWK'], ARRAY['WWK','WWK','WWK','ZEN','ZEN','ZEN']),
  -- Modern 3-set blocks (2011-2015: newest-first pack order in Draft)
  ('MBS', 'Scars of Mirrodin Block', ARRAY['MBS','SOM','SOM'], ARRAY['MBS','MBS','MBS','SOM','SOM','SOM']),
  ('NPH', 'Scars of Mirrodin Block', ARRAY['NPH','MBS','SOM'], ARRAY['NPH','NPH','MBS','MBS','SOM','SOM']),
  ('DKA', 'Innistrad Block',         ARRAY['DKA','ISD','ISD'], ARRAY['DKA','DKA','DKA','ISD','ISD','ISD']),
  ('DGM', 'Return to Ravnica Block', ARRAY['DGM','GTC','RTR'], ARRAY['DGM','DGM','GTC','GTC','RTR','RTR']),
  ('BNG', 'Theros Block',            ARRAY['BNG','THS','THS'], ARRAY['BNG','BNG','BNG','THS','THS','THS']),
  ('JOU', 'Theros Block',            ARRAY['JOU','BNG','THS'], ARRAY['JOU','JOU','BNG','BNG','THS','THS']),
  ('FRF', 'Khans of Tarkir Block',   ARRAY['FRF','KTK','KTK'], ARRAY['FRF','FRF','FRF','KTK','KTK','KTK']),
  ('DTK', 'Khans of Tarkir Block',   ARRAY['DTK','DTK','FRF'], ARRAY['DTK','DTK','DTK','DTK','FRF','FRF']),
  -- Two-set block paradigm (2015-2018: 2x Small + 1x Large Draft, 4x Small + 2x Large Sealed)
  ('OGW', 'Battle for Zendikar Block', ARRAY['OGW','OGW','BFZ'], ARRAY['OGW','OGW','OGW','OGW','BFZ','BFZ']),
  ('EMN', 'Shadows over Innistrad Block', ARRAY['EMN','EMN','SOI'], ARRAY['EMN','EMN','EMN','EMN','SOI','SOI']),
  ('AER', 'Kaladesh Block',          ARRAY['AER','AER','KLD'], ARRAY['AER','AER','AER','AER','KLD','KLD']),
  ('HOU', 'Amonkhet Block',          ARRAY['HOU','HOU','AKH'], ARRAY['HOU','HOU','HOU','HOU','AKH','AKH']),
  ('RIX', 'Ixalan Block',            ARRAY['RIX','RIX','XLN'], ARRAY['RIX','RIX','RIX','RIX','XLN','XLN'])
ON CONFLICT (set_code) DO UPDATE SET
  block_name = EXCLUDED.block_name,
  draft_pack_codes = EXCLUDED.draft_pack_codes,
  sealed_pack_codes = EXCLUDED.sealed_pack_codes;

-- ---------------------------------------------------------------------------
-- 2. Authoritative Active Crucible Set Pool (`app.crucible_active_set`)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS app.crucible_active_set (
  set_code text PRIMARY KEY CHECK (set_code ~ '^[A-Z0-9]{2,8}$'),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.crucible_active_set ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.crucible_active_set FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.crucible_active_set
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.crucible_active_set TO authenticated, service_role;

DROP POLICY IF EXISTS authenticated_crucible_active_set_read ON app.crucible_active_set;
CREATE POLICY authenticated_crucible_active_set_read ON app.crucible_active_set
  FOR SELECT TO authenticated
  USING (true);

INSERT INTO app.crucible_active_set (set_code)
VALUES ('THS'), ('BNG'), ('JOU'), ('LRW'), ('MOR'), ('SHM'), ('EVE'), ('M12')
ON CONFLICT (set_code) DO NOTHING;

-- Keep `app.crucible_active_set` automatically synchronized on every Crucible rotation.
DO $patch_publish_crucible_legality$
DECLARE
  src text := replace(
    pg_get_functiondef('app.publish_crucible_legality(text,text[],text[])'::regprocedure),
    chr(13),
    ''
  );
  marker text := '  -- Publish fresh Crucible legality for the active set pool and banlist.';
BEGIN
  IF position('crucible_active_set' IN src) = 0 THEN
    IF position(marker IN src) = 0 THEN
      RAISE EXCEPTION 'Unexpected app.publish_crucible_legality body';
    END IF;
    src := replace(
      src,
      marker,
      $sync$  IF cardinality(v_upper_sets) > 0 THEN
    DELETE FROM app.crucible_active_set WHERE NOT (set_code = ANY(v_upper_sets));
    INSERT INTO app.crucible_active_set (set_code, updated_at)
    SELECT code, statement_timestamp()
    FROM unnest(v_upper_sets) AS code
    WHERE code ~ '^[A-Z0-9]{2,8}$'
    ON CONFLICT (set_code) DO UPDATE SET updated_at = EXCLUDED.updated_at;
  END IF;

  -- Publish fresh Crucible legality for the active set pool and banlist.$sync$
    );
    EXECUTE src;
  END IF;
END $patch_publish_crucible_legality$;

-- ---------------------------------------------------------------------------
-- 3. Universal Playable Booster, Prerelease Kit & Authentic Block-Mix Resolvers
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.resolve_limited_booster_product(
  p_set_code text,
  p_preferred_kind text DEFAULT NULL
) RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT sp.id
  FROM app.sealed_product sp
  WHERE sp.active
    AND NOT sp.is_container
    AND upper(sp.set_code) = upper(btrim(coalesce(p_set_code, '')))
    AND sp.product_line IN ('play_booster', 'draft_booster')
    AND sp.card_count BETWEEN 14 AND 16
    AND sp.booster_config_json->>'boosterKey' IN ('play', 'draft', 'default')
    AND jsonb_array_length(coalesce(sp.booster_config_json->'variants', '[]'::jsonb)) > 0
    AND EXISTS (SELECT 1 FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id = sp.id)
  ORDER BY
    CASE
      WHEN p_preferred_kind IS NOT NULL AND sp.product_line = p_preferred_kind THEN 0
      WHEN sp.product_line = 'play_booster' THEN 1
      ELSE 2
    END ASC,
    sp.sku_key ASC
  LIMIT 1;
$$;

REVOKE ALL ON FUNCTION app.resolve_limited_booster_product(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.resolve_authentic_limited_pack_mix(
  p_set_code text,
  p_mode text DEFAULT 'draft'
) RETURNS text[]
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_code text := upper(btrim(coalesce(p_set_code, '')));
  v_mode text := lower(btrim(coalesce(p_mode, 'draft')));
  v_count integer := CASE WHEN v_mode = 'sealed' THEN 6 ELSE 3 END;
  v_recipe app.limited_block_recipe;
  v_candidate text[];
  v_member text;
BEGIN
  IF v_code = '' OR v_code IN ('CHAOS', 'MYSTERY') THEN
    RETURN NULL;
  END IF;

  SELECT * INTO v_recipe
  FROM app.limited_block_recipe
  WHERE set_code = v_code;

  IF FOUND THEN
    v_candidate := CASE
      WHEN v_mode = 'sealed' THEN v_recipe.sealed_pack_codes
      ELSE v_recipe.draft_pack_codes
    END;

    -- Use the authentic block mix whenever every companion set in the block has a playable booster.
    FOR v_member IN SELECT DISTINCT c FROM unnest(v_candidate) AS c LOOP
      IF app.resolve_limited_booster_product(v_member) IS NULL THEN
        RETURN array_fill(v_code, ARRAY[v_count]);
      END IF;
    END LOOP;

    RETURN v_candidate;
  END IF;

  RETURN array_fill(v_code, ARRAY[v_count]);
END $$;

REVOKE ALL ON FUNCTION app.resolve_authentic_limited_pack_mix(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.format_pack_mix_label(
  p_pack_codes text[]
) RETURNS text
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  v_distinct integer;
  v_label text;
BEGIN
  IF p_pack_codes IS NULL OR cardinality(p_pack_codes) = 0 THEN
    RETURN NULL;
  END IF;

  SELECT count(DISTINCT upper(btrim(c)))::integer INTO v_distinct
  FROM unnest(p_pack_codes) AS c
  WHERE btrim(coalesce(c, '')) <> '';

  IF coalesce(v_distinct, 0) <= 1 THEN
    RETURN NULL;
  END IF;

  WITH ordered AS (
    SELECT upper(btrim(c)) AS code, ord
    FROM unnest(p_pack_codes) WITH ORDINALITY AS t(c, ord)
    WHERE btrim(coalesce(c, '')) <> ''
  ),
  grouped AS (
    SELECT code, count(*)::integer AS qty, min(ord) AS first_ord
    FROM ordered
    GROUP BY code
  )
  SELECT string_agg(
    CASE WHEN qty > 1 THEN qty::text || '× ' || code ELSE code END,
    ' / ' ORDER BY first_ord ASC
  )
  INTO v_label
  FROM grouped;

  RETURN v_label;
END $$;

REVOKE ALL ON FUNCTION app.format_pack_mix_label(text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.build_event_pack_mix_json(
  p_pack_codes text[],
  p_target_seats integer DEFAULT 1
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_seats integer := greatest(1, coalesce(p_target_seats, 1));
  v_result jsonb;
BEGIN
  IF p_pack_codes IS NULL OR cardinality(p_pack_codes) = 0 THEN
    RETURN '[]'::jsonb;
  END IF;

  WITH ordered AS (
    SELECT upper(btrim(c)) AS code, ord::integer AS pack_pos
    FROM unnest(p_pack_codes) WITH ORDINALITY AS t(c, ord)
    WHERE btrim(coalesce(c, '')) <> ''
  ),
  grouped AS (
    SELECT
      code,
      count(*)::integer AS per_player_qty,
      min(pack_pos) AS first_ord,
      array_agg(pack_pos ORDER BY pack_pos ASC) AS pack_order
    FROM ordered
    GROUP BY code
  ),
  resolved AS (
    SELECT
      g.code,
      g.per_player_qty,
      g.first_ord,
      g.pack_order,
      app.resolve_limited_booster_product(g.code) AS sp_id
    FROM grouped g
  )
  SELECT coalesce(jsonb_agg(
    jsonb_build_object(
      'sealedProductId', sp.id,
      'setCode', upper(sp.set_code),
      'setName', coalesce(cs.name, upper(sp.set_code)),
      'title', sp.title,
      'perPlayerQuantity', r.per_player_qty,
      'quantity', r.per_player_qty * v_seats,
      'productLine', sp.product_line,
      'physicalModelKind', sp.physical_model_kind,
      'packOrder', to_jsonb(r.pack_order)
    ) ORDER BY r.first_ord ASC
  ), '[]'::jsonb)
  INTO v_result
  FROM resolved r
  JOIN app.sealed_product sp ON sp.id = r.sp_id
  LEFT JOIN app.card_set cs ON cs.id = sp.set_id;

  RETURN coalesce(v_result, '[]'::jsonb);
END $$;

REVOKE ALL ON FUNCTION app.build_event_pack_mix_json(text[], integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Upgrade `app.phantom_kit_boosters` so unauthored Prerelease Kits use the set's
-- authentic historical Sealed block mix (e.g. BNG -> 3x BNG + 3x THS, JOU -> 2/2/2,
-- HOU -> 4x HOU + 2x AKH) while preserving any faction-specific seeded pack in slot 1.
CREATE OR REPLACE FUNCTION app.phantom_kit_boosters(kit app.sealed_product) RETURNS uuid[]
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE
  packs uuid[];
  regular uuid;
  seeded uuid;
  mix_codes text[];
  pack_count integer := greatest(1, coalesce(kit.pack_count, 6));
  i integer;
  pack_sp uuid;
BEGIN
  IF kit.authored_contents_json IS NOT NULL THEN
    SELECT array_agg(child.id ORDER BY g.ord, copy) INTO packs
    FROM jsonb_array_elements(kit.authored_contents_json->'sealedGrants') WITH ORDINALITY g(line, ord)
    CROSS JOIN LATERAL generate_series(1, greatest(1, (g.line->>'quantity')::integer)) copy
    LEFT JOIN app.sealed_product child ON child.sku_key = g.line->>'skuKey'
      AND child.active AND NOT child.is_container
      AND jsonb_array_length(coalesce(child.booster_config_json->'variants', '[]'::jsonb)) > 0
      AND EXISTS (SELECT 1 FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id = child.id);
    IF array_position(packs, NULL) IS NOT NULL THEN RETURN NULL; END IF;
    RETURN packs;
  END IF;

  regular := app.resolve_limited_booster_product(kit.set_code);
  IF regular IS NULL THEN
    RETURN NULL;
  END IF;

  mix_codes := app.resolve_authentic_limited_pack_mix(kit.set_code, 'sealed');
  packs := ARRAY[]::uuid[];

  IF mix_codes IS NOT NULL AND cardinality(mix_codes) > 0 THEN
    FOR i IN 1..pack_count LOOP
      pack_sp := coalesce(
        app.resolve_limited_booster_product(mix_codes[least(i, cardinality(mix_codes))]),
        regular
      );
      packs := array_append(packs, pack_sp);
    END LOOP;
  ELSE
    packs := array_fill(regular, ARRAY[pack_count]);
  END IF;

  -- Named kits may have one faction-specific seeded booster in place of pack 1.
  SELECT sp.id INTO seeded
  FROM app.sealed_product sp
  WHERE sp.set_id = kit.set_id
    AND sp.active
    AND NOT sp.is_container
    AND sp.booster_config_json->>'boosterKey' LIKE 'prerelease-%'
    AND right(kit.sku_key, length(sp.booster_config_json->>'boosterKey') - length('prerelease'))
        = substr(sp.booster_config_json->>'boosterKey', length('prerelease') + 1)
    AND jsonb_array_length(coalesce(sp.booster_config_json->'variants', '[]'::jsonb)) > 0
    AND EXISTS (SELECT 1 FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id = sp.id)
  ORDER BY sp.sku_key ASC
  LIMIT 1;

  IF seeded IS NOT NULL AND cardinality(packs) >= 1 THEN
    packs[1] := seeded;
  END IF;

  RETURN packs;
END $$;

REVOKE ALL ON FUNCTION app.phantom_kit_boosters(app.sealed_product)
  FROM PUBLIC, anon, authenticated;

-- Resolve an authentic individual 6-pack Prerelease Kit for Sealed events when the set has one.
CREATE OR REPLACE FUNCTION app.resolve_sealed_prerelease_kit(
  p_set_code text,
  p_seed text DEFAULT NULL
) RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT kit.id
  FROM app.sealed_product kit
  WHERE upper(kit.set_code) = upper(btrim(coalesce(p_set_code, '')))
    AND kit.active
    AND kit.is_container
    AND kit.product_line = 'prerelease_pack'
    AND kit.title ILIKE '%prerelease%'
    AND kit.title NOT ILIKE '%set of %'
    AND coalesce(kit.pack_count, 0) >= 6
    AND coalesce(cardinality(app.phantom_kit_boosters(kit)), 0) >= 6
  ORDER BY md5(coalesce(p_seed, '') || ':' || kit.sku_key) ASC, kit.sku_key ASC
  LIMIT 1;
$$;

REVOKE ALL ON FUNCTION app.resolve_sealed_prerelease_kit(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 4. Per-Slot Set Pool Mode + Crucible Pool Picker + Prime Crucible Schedule
-- ---------------------------------------------------------------------------
ALTER TABLE app.collection_event_schedule
  ADD COLUMN IF NOT EXISTS set_code_mode text NOT NULL DEFAULT 'none';

ALTER TABLE app.collection_event_schedule
  DROP CONSTRAINT IF EXISTS collection_event_schedule_set_code_mode_check;
ALTER TABLE app.collection_event_schedule
  ADD CONSTRAINT collection_event_schedule_set_code_mode_check
  CHECK (set_code_mode IN ('none', 'current_play', 'crucible', 'flashback_draft', 'historical', 'weird', 'chaos', 'mystery'));

ALTER TABLE app.collection_wildcard_pool
  DROP CONSTRAINT IF EXISTS collection_wildcard_pool_set_code_mode_check;
ALTER TABLE app.collection_wildcard_pool
  ADD CONSTRAINT collection_wildcard_pool_set_code_mode_check
  CHECK (set_code_mode IN ('none', 'chaos', 'mystery', 'current_play', 'crucible', 'flashback_draft', 'historical', 'weird'));

-- Backfill existing schedule slots before applying the updated Friday/Saturday lineup.
UPDATE app.collection_event_schedule
SET set_code_mode = CASE
  WHEN event_kind IN ('friday_night_draft', 'sealed_challenge') THEN 'current_play'
  WHEN event_kind = 'spotlight_flashback_draft' THEN 'flashback_draft'
  ELSE 'none'
END
WHERE set_code_mode = 'none';

-- Friday Drafts (6 slots = 3 Crucible Prime + 3 Standard Secondary; 2 Keeper + 1 Phantom each)
-- Saturday Sealed (2 slots = Crucible Prime 12 PM ET + Standard Secondary 7 PM ET)
INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  set_code_mode, commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players,
  trophy_title, enabled, anchor_tz, anchor_weekday, anchor_hour
) VALUES
  -- FRIDAY (Crucible gets prime slots: APAC Prime, Europe Prime, Americas Prime)
  (
    'fri-draft-apac', 4, 9, 'APAC Prime', 'friday_night_draft',
    'Crucible Keeper Draft', 'draft', 'crucible', NULL, NULL, NULL,
    600, 0, 200, 64, NULL, 3, 6, 64,
    'Crucible Keeper Draft 3-0 Trophy', true, 'Australia/Sydney', 4, 19
  ),
  (
    'fri-draft-eu-early', 4, 17, 'Europe Early', 'friday_night_draft',
    'Standard Keeper Draft', 'draft', 'current_play', NULL, NULL, NULL,
    600, 0, 200, 64, 'play_booster', 3, 6, 64,
    'Standard Keeper Draft 3-0 Trophy', true, 'Europe/Berlin', 4, 18
  ),
  (
    'fri-phantom-draft-eu', 4, 18, 'Europe Prime', 'friday_night_draft',
    'Crucible Phantom Draft', 'draft', 'crucible', NULL, NULL, NULL,
    600, 0, 200, 64, NULL, 0, 6, 64,
    'Crucible Phantom Draft 3-0 Trophy', true, 'Europe/Berlin', 4, 19
  ),
  (
    'fri-draft-na', 5, 1, 'Americas Prime', 'friday_night_draft',
    'Crucible Keeper Draft', 'draft', 'crucible', NULL, NULL, NULL,
    600, 0, 200, 64, NULL, 3, 6, 64,
    'Crucible Keeper Draft 3-0 Trophy', true, 'America/New_York', 4, 20
  ),
  (
    'fri-phantom-draft-late', 5, 3, 'Americas Late', 'friday_night_draft',
    'Standard Phantom Draft', 'draft', 'current_play', NULL, NULL, NULL,
    600, 0, 200, 64, NULL, 0, 6, 64,
    'Standard Phantom Draft 3-0 Trophy', true, 'America/New_York', 4, 22
  ),
  (
    'fri-draft-west', 5, 4, 'West Coast Night', 'friday_night_draft',
    'Standard Keeper Draft', 'draft', 'current_play', NULL, NULL, NULL,
    600, 0, 200, 64, 'play_booster', 3, 6, 64,
    'Standard Keeper Draft 3-0 Trophy', true, 'America/New_York', 4, 23
  ),
  -- SATURDAY SEALED (Crucible gets flagship 12 PM ET slot; Standard gets Americas Prime 7 PM ET)
  (
    'sat-sealed-challenge', 5, 17, 'Weekend Prime', 'sealed_challenge',
    'Crucible Keeper Sealed', 'sealed', 'crucible', NULL, NULL, NULL,
    600, 0, 250, 64, NULL, 6, 4, 64,
    'Crucible Keeper Sealed Champion', true, 'America/New_York', 5, 12
  ),
  (
    'sat-standard-sealed', 6, 0, 'Americas Prime', 'sealed_challenge',
    'Standard Keeper Sealed', 'sealed', 'current_play', NULL, NULL, NULL,
    600, 0, 250, 64, NULL, 6, 4, 64,
    'Standard Keeper Sealed Champion', true, 'America/New_York', 5, 19
  )
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  flight_label = EXCLUDED.flight_label,
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  set_code_mode = EXCLUDED.set_code_mode,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  house_bonus_coins = EXCLUDED.house_bonus_coins,
  house_bonus_max_players = EXCLUDED.house_bonus_max_players,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled,
  anchor_tz = EXCLUDED.anchor_tz,
  anchor_weekday = EXCLUDED.anchor_weekday,
  anchor_hour = EXCLUDED.anchor_hour;

-- Upgrade `app.pick_weekly_limited_set` with `'crucible'` pool mode and playable-booster guard.
CREATE OR REPLACE FUNCTION app.pick_weekly_limited_set(
  p_pool_mode text,
  p_week_idx integer,
  p_as_of date,
  p_slot_key text,
  p_excluded_sets text[] DEFAULT ARRAY[]::text[]
) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  picked_code text;
  v_excluded text[] := coalesce(p_excluded_sets, ARRAY[]::text[]);
  v_slot_seed text := coalesce(nullif(btrim(p_slot_key), ''), 'default');
BEGIN
  IF p_pool_mode = 'mystery' THEN
    RETURN 'MYSTERY';
  ELSIF p_pool_mode = 'chaos' THEN
    RETURN 'CHAOS';
  ELSIF p_pool_mode = 'crucible' THEN
    SELECT cas.set_code INTO picked_code
    FROM app.crucible_active_set cas
    WHERE app.resolve_limited_booster_product(cas.set_code) IS NOT NULL
    ORDER BY
      (cas.set_code = ANY(v_excluded)) ASC,
      md5('pool-crucible:' || p_week_idx::text || ':' || v_slot_seed || ':' || cas.set_code) ASC
    LIMIT 1;
    IF picked_code IS NULL THEN
      -- Fallback for tiny test fixtures without full sealed_product_sheet collation rows
      SELECT cas.set_code INTO picked_code
      FROM app.crucible_active_set cas
      ORDER BY
        (cas.set_code = ANY(v_excluded)) ASC,
        md5('pool-crucible:' || p_week_idx::text || ':' || v_slot_seed || ':' || cas.set_code) ASC
      LIMIT 1;
    END IF;
    RETURN coalesce(picked_code, 'THS');
  ELSIF p_pool_mode = 'current_play' THEN
    WITH recent_ten AS (
      SELECT upper(cs.code) AS code
      FROM app.card_set cs
      WHERE cs.set_type = 'expansion'
        AND cs.released_at IS NOT NULL
        AND (
          (cs.released_at - interval '8 days')::date <= p_as_of
          OR EXISTS (
            SELECT 1 FROM app.automated_release_schedule r
            WHERE upper(r.set_code) = upper(cs.code)
              AND (r.global_release_date - 8) <= p_as_of
          )
        )
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          WHERE upper(sp.set_code) = upper(cs.code)
            AND sp.active = true
            AND NOT sp.is_container
            AND sp.product_line = 'play_booster'
        )
      ORDER BY cs.released_at DESC
      LIMIT 10
    )
    SELECT code INTO picked_code
    FROM recent_ten
    ORDER BY
      (code = ANY(v_excluded)) ASC,
      md5('pool-play:' || p_week_idx::text || ':' || v_slot_seed || ':' || code)
    LIMIT 1;
    RETURN coalesce(picked_code, 'FDN');
  ELSIF p_pool_mode = 'flashback_draft' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core', 'masters')
      AND cs.released_at IS NOT NULL
      AND cs.released_at < (p_as_of - interval '3 years')
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-flashback:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'KTK');
  ELSIF p_pool_mode = 'historical' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core')
      AND cs.released_at IS NOT NULL
      AND cs.released_at <= date '2005-12-31'
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line = 'draft_booster'
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-historical:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'RAV');
  ELSIF p_pool_mode = 'weird' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE (
      cs.set_type = 'funny'
      OR upper(cs.code) IN ('CNS', 'CN2', 'BBD', 'MB1', 'MB2', 'MBC', 'JMP', 'J22', 'J25', 'LEA', 'LEB', '2ED')
    )
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY
      (upper(cs.code) = ANY(v_excluded)) ASC,
      md5('pool-weird:' || p_week_idx::text || ':' || v_slot_seed || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'UNF');
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.pick_weekly_limited_set(text, integer, date, text, text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5. Calendar Materializer: Per-Slot Pool Mode, Authentic Block Mixes &
--    Prerelease Kit Default for Sealed Events
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'America/New_York')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  week_start_date date;
  week_end_date date;
  week_used_sets text[];
  slot_row app.collection_event_schedule;
  rel_row app.automated_release_schedule;
  takeover_rel app.automated_release_schedule;
  is_release_takeover boolean;
  week_idx integer;
  rot_len integer;
  rot_pos integer;
  eff_format text;
  eff_title text;
  eff_set_code text;
  eff_pool_mode text;
  eff_product_kind text;
  eff_product_qty smallint;
  eff_pack_mix text[];
  eff_kit_id uuid;
  eff_booster_id uuid;
  slot_idempotency_key text;
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
  wc_days integer[];
  wc_day_pos integer;
  wc_row app.collection_wildcard_pool;
  wc_hours integer[];
  wc_hour integer;
  wc_set_code text;
  wc_product_kind text;
  wc_product_qty smallint;
  wc_pack_mix text[];
  wc_idempotency_key text;
  wc_ts timestamptz;
  spoiled_pct integer;
  prev_sets text[];
  prev_set_1 text;
  prev_set_2 text;
  sp_pack_mix text[];
  sp_label text;
  sp_should_run boolean;
  sp_hour integer;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;
    week_start_date := target_date - iso_dow;
    week_end_date := week_start_date + 6;

    SELECT * INTO takeover_rel
    FROM app.automated_release_schedule r
    WHERE r.phase = 'pre_prerelease_live'
      AND target_date = (r.global_release_date - 8)
    ORDER BY r.global_release_date ASC
    LIMIT 1;
    is_release_takeover := FOUND;

    IF is_release_takeover THEN
      DELETE FROM app.collection_scheduled_occurrence o
      WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date = target_date
        AND o.state = 'scheduled'
        AND o.event_kind NOT IN (
          'quarterly_prerelease_sealed',
          'quarterly_prerelease_draft',
          'quarterly_prerelease_two_headed_giant'
        );

      safe_set_name := left(takeover_rel.set_name, 120);

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES
        (
          'release-takeover-sealed-apac:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '19 hours') AT TIME ZONE 'Australia/Sydney',
          'Release Day · APAC', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-sealed-eu:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '19 hours') AT TIME ZONE 'Europe/Berlin',
          'Release Day · Europe', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-draft-mid:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          (target_date::timestamp + interval '16 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        ),
        (
          'release-takeover-sealed-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed', safe_set_name || ' Prerelease Sealed', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '20 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Americas', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 8, 64,
          upper(takeover_rel.set_code) || ' Release Champion'
        ),
        (
          'release-takeover-2hg-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_two_headed_giant', safe_set_name || ' 2HG Prerelease', 'sealed', takeover_rel.set_code,
          (target_date::timestamp + interval '21 hours') AT TIME ZONE 'America/New_York',
          'Release Day · 2HG', NULL, 600, 0, 250, 32, 'prerelease_pack', 1, 4, 32,
          upper(takeover_rel.set_code) || ' 2HG Release Champion'
        ),
        (
          'release-takeover-draft-na:' || lower(takeover_rel.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_draft', safe_set_name || ' Launch Keeper Draft', 'draft', takeover_rel.set_code,
          (target_date::timestamp + interval '22 hours') AT TIME ZONE 'America/New_York',
          'Release Day · Late Draft', NULL, 600, 0, 200, 64, 'play_booster', 3, 8, 64,
          upper(takeover_rel.set_code) || ' Launch Draft Trophy'
        )
      ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
      CONTINUE;
    END IF;

    -- Regular Weekly Core Slots (DST-aware via anchor_tz / anchor_weekday / anchor_hour)
    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule
      WHERE enabled
        AND coalesce(anchor_weekday, weekday) = iso_dow
      ORDER BY coalesce(anchor_hour, utc_hour), slot_key
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      eff_set_code := NULL;
      eff_product_kind := slot_row.required_product_kind;
      eff_product_qty := slot_row.required_product_qty;
      eff_pack_mix := NULL;
      slot_idempotency_key := slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD');

      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;

      IF slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge', 'spotlight_flashback_draft') THEN
        SELECT coalesce(array_agg(DISTINCT upper(o.set_code)), ARRAY[]::text[])
        INTO week_used_sets
        FROM app.collection_scheduled_occurrence o
        WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date BETWEEN week_start_date AND week_end_date
          AND o.set_code IS NOT NULL
          AND upper(o.set_code) NOT IN ('CHAOS', 'MYSTERY')
          AND o.idempotency_key NOT LIKE 'release-takeover-%'
          AND o.idempotency_key NOT LIKE 'spoiler-preview-%'
          AND o.idempotency_key NOT LIKE 'prerelease-%'
          AND o.idempotency_key <> slot_idempotency_key;

        eff_pool_mode := CASE
          WHEN coalesce(slot_row.set_code_mode, 'none') <> 'none' THEN slot_row.set_code_mode
          WHEN slot_row.event_kind IN ('friday_night_draft', 'sealed_challenge') THEN 'current_play'
          ELSE 'flashback_draft'
        END;

        eff_set_code := app.pick_weekly_limited_set(
          eff_pool_mode,
          week_idx,
          target_date,
          slot_row.slot_key,
          week_used_sets
        );

        IF eff_set_code IS NOT NULL AND upper(eff_set_code) NOT IN ('CHAOS', 'MYSTERY') THEN
          IF eff_format = 'sealed' THEN
            -- Default Sealed events to a real 6-pack Prerelease Kit when the set has one;
            -- otherwise construct 6 boosters using the authentic historical block mix.
            eff_kit_id := app.resolve_sealed_prerelease_kit(eff_set_code, slot_idempotency_key);
            IF eff_kit_id IS NOT NULL AND eff_product_qty > 0 THEN
              eff_product_kind := 'prerelease_pack';
              eff_product_qty := 1;
              eff_pack_mix := NULL;
            ELSE
              eff_pack_mix := app.resolve_authentic_limited_pack_mix(eff_set_code, 'sealed');
              IF app.format_pack_mix_label(eff_pack_mix) IS NULL THEN
                eff_pack_mix := NULL;
              END IF;
              IF eff_product_qty > 0 THEN
                eff_booster_id := app.resolve_limited_booster_product(eff_set_code, eff_product_kind);
                IF eff_booster_id IS NOT NULL THEN
                  SELECT sp.product_line INTO eff_product_kind FROM app.sealed_product sp WHERE sp.id = eff_booster_id;
                ELSIF eff_product_kind IS NULL THEN
                  eff_product_kind := 'play_booster';
                END IF;
              END IF;
            END IF;
          ELSE
            eff_pack_mix := app.resolve_authentic_limited_pack_mix(eff_set_code, 'draft');
            IF app.format_pack_mix_label(eff_pack_mix) IS NULL THEN
              eff_pack_mix := NULL;
            END IF;
            IF eff_product_qty > 0 THEN
              eff_booster_id := app.resolve_limited_booster_product(eff_set_code, eff_product_kind);
              IF eff_booster_id IS NOT NULL THEN
                SELECT sp.product_line INTO eff_product_kind FROM app.sealed_product sp WHERE sp.id = eff_booster_id;
              ELSIF eff_product_kind IS NULL THEN
                eff_product_kind := 'play_booster';
              END IF;
            END IF;
          END IF;
        END IF;
      END IF;

      IF slot_row.anchor_hour IS NOT NULL THEN
        event_ts := (target_date::timestamp + make_interval(hours => slot_row.anchor_hour)) AT TIME ZONE slot_row.anchor_tz;
      ELSE
        event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';
      END IF;

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, spoiler_pack_mix, starts_at,
        flight_label, commander_bracket, entry_coins, burn_coins,
        house_bonus_coins, house_bonus_max_players,
        required_product_kind, required_product_qty, min_players, max_players, trophy_title
      ) VALUES (
        slot_idempotency_key,
        slot_row.id,
        slot_row.event_kind,
        left(eff_title, 160),
        eff_format,
        eff_set_code,
        eff_pack_mix,
        event_ts,
        slot_row.flight_label,
        slot_row.commander_bracket,
        slot_row.entry_coins,
        slot_row.burn_coins,
        slot_row.house_bonus_coins,
        slot_row.house_bonus_max_players,
        eff_product_kind,
        eff_product_qty,
        slot_row.min_players,
        slot_row.max_players,
        slot_row.trophy_title
      ) ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
    END LOOP;

    -- 4 Weekly Random Wildcard Events (DST-aware America/New_York prime open hours: 10 AM, 3 PM, 5 PM, 6 PM)
    SELECT array_agg(d ORDER BY d)
    INTO wc_days
    FROM (
      SELECT d
      FROM generate_series(0, 6) AS d
      ORDER BY md5('wc-days:' || week_idx::text || ':' || d::text)
      LIMIT 4
    ) picked;

    wc_day_pos := array_position(wc_days, iso_dow);
    IF wc_day_pos IS NOT NULL AND NOT EXISTS (
      SELECT FROM app.collection_scheduled_occurrence o
      WHERE o.idempotency_key LIKE 'wildcard:%:' || to_char(target_date, 'YYYY-MM-DD')
    ) THEN
      SELECT * INTO wc_row
      FROM (
        SELECT p.*, row_number() OVER (ORDER BY md5('wc-pool:' || week_idx::text || ':' || p.pool_key)) AS rn
        FROM app.collection_wildcard_pool p
        WHERE p.enabled
      ) ranked
      WHERE ranked.rn = wc_day_pos;

      IF FOUND THEN
        SELECT array_agg(h ORDER BY md5('wc-hour:' || week_idx::text || ':' || iso_dow::text || ':' || h::text))
        INTO wc_hours
        FROM unnest(ARRAY[10, 15, 17, 18]) AS h;

        wc_idempotency_key := 'wildcard:' || wc_row.pool_key || ':' || to_char(target_date, 'YYYY-MM-DD');

        SELECT coalesce(array_agg(DISTINCT upper(o.set_code)), ARRAY[]::text[])
        INTO week_used_sets
        FROM app.collection_scheduled_occurrence o
        WHERE (o.starts_at AT TIME ZONE 'America/New_York')::date BETWEEN week_start_date AND week_end_date
          AND o.set_code IS NOT NULL
          AND upper(o.set_code) NOT IN ('CHAOS', 'MYSTERY')
          AND o.idempotency_key NOT LIKE 'release-takeover-%'
          AND o.idempotency_key NOT LIKE 'spoiler-preview-%'
          AND o.idempotency_key NOT LIKE 'prerelease-%'
          AND o.idempotency_key <> wc_idempotency_key;

        wc_set_code := app.pick_weekly_limited_set(
          wc_row.set_code_mode,
          week_idx,
          target_date,
          wc_row.pool_key,
          week_used_sets
        );
        wc_product_kind := wc_row.required_product_kind;
        wc_product_qty := wc_row.required_product_qty;
        wc_pack_mix := NULL;

        IF wc_set_code IS NOT NULL AND upper(wc_set_code) NOT IN ('CHAOS', 'MYSTERY')
           AND wc_row.format_key IN ('draft', 'sealed') THEN
          IF wc_row.format_key = 'sealed' THEN
            eff_kit_id := app.resolve_sealed_prerelease_kit(wc_set_code, wc_idempotency_key);
            IF eff_kit_id IS NOT NULL AND wc_product_qty > 0 THEN
              wc_product_kind := 'prerelease_pack';
              wc_product_qty := 1;
              wc_pack_mix := NULL;
            ELSE
              wc_pack_mix := app.resolve_authentic_limited_pack_mix(wc_set_code, 'sealed');
              IF app.format_pack_mix_label(wc_pack_mix) IS NULL THEN
                wc_pack_mix := NULL;
              END IF;
              IF wc_product_qty > 0 THEN
                eff_booster_id := app.resolve_limited_booster_product(wc_set_code, wc_product_kind);
                IF eff_booster_id IS NOT NULL THEN
                  SELECT sp.product_line INTO wc_product_kind FROM app.sealed_product sp WHERE sp.id = eff_booster_id;
                END IF;
              END IF;
            END IF;
          ELSE
            wc_pack_mix := app.resolve_authentic_limited_pack_mix(wc_set_code, 'draft');
            IF app.format_pack_mix_label(wc_pack_mix) IS NULL THEN
              wc_pack_mix := NULL;
            END IF;
            IF wc_product_qty > 0 THEN
              eff_booster_id := app.resolve_limited_booster_product(wc_set_code, wc_product_kind);
              IF eff_booster_id IS NOT NULL THEN
                SELECT sp.product_line INTO wc_product_kind FROM app.sealed_product sp WHERE sp.id = eff_booster_id;
              END IF;
            END IF;
          END IF;
        END IF;

        FOREACH wc_hour IN ARRAY wc_hours LOOP
          wc_ts := (target_date::timestamp + make_interval(hours => wc_hour)) AT TIME ZONE 'America/New_York';
          IF NOT EXISTS (
            SELECT 1 FROM app.collection_scheduled_occurrence o
            WHERE abs(extract(epoch FROM (o.starts_at - wc_ts))) < 1800
          ) THEN
            INSERT INTO app.collection_scheduled_occurrence (
              idempotency_key, schedule_id, event_kind, title, format_key, set_code, spoiler_pack_mix, starts_at,
              flight_label, commander_bracket, entry_coins, burn_coins,
              house_bonus_coins, house_bonus_max_players,
              required_product_kind, required_product_qty, min_players, max_players, trophy_title
            ) VALUES (
              wc_idempotency_key,
              NULL,
              wc_row.event_kind,
              left(wc_row.title, 160),
              wc_row.format_key,
              wc_set_code,
              wc_pack_mix,
              wc_ts,
              'Weekly Wildcard',
              wc_row.commander_bracket,
              wc_row.entry_coins,
              wc_row.burn_coins,
              wc_row.house_bonus_coins,
              wc_row.house_bonus_max_players,
              wc_product_kind,
              wc_product_qty,
              wc_row.min_players,
              wc_row.max_players,
              wc_row.trophy_title
            ) ON CONFLICT (idempotency_key) DO NOTHING;

            GET DIAGNOSTICS row_added = ROW_COUNT;
            inserted_count := inserted_count + row_added;
            EXIT;
          END IF;
        END LOOP;
      END IF;
    END IF;

    -- Tiered Spoiler Preview Phantom Drafts (>= 50% spoiled) + Weekend Preview Sealed (>= 75% spoiled)
    FOR rel_row IN
      SELECT * FROM app.automated_release_schedule r
      WHERE r.expected_set_size > 0
        AND (r.spoiled_card_count * 2) >= r.expected_set_size
        AND target_date < (r.global_release_date - 8)
        AND r.phase IN ('spoiler_open_play_only', 'spoiler_phantom_preview', 'awaiting_collation_verification')
    LOOP
      spoiled_pct := least(100, (rel_row.spoiled_card_count * 100) / greatest(rel_row.expected_set_size, 1));
      safe_set_name := left(rel_row.set_name, 100);

      SELECT array_agg(code) INTO prev_sets
      FROM (
        SELECT upper(cs.code) AS code
        FROM app.card_set cs
        WHERE cs.set_type = 'expansion'
          AND cs.released_at IS NOT NULL
          AND cs.released_at <= target_date
          AND upper(cs.code) <> upper(rel_row.set_code)
          AND EXISTS (
            SELECT 1 FROM app.sealed_product sp
            WHERE upper(sp.set_code) = upper(cs.code)
              AND sp.active = true
              AND NOT sp.is_container
              AND sp.product_line = 'play_booster'
          )
        ORDER BY cs.released_at DESC
        LIMIT 2
      ) recent;

      prev_set_1 := coalesce(prev_sets[1], 'FDN');
      prev_set_2 := coalesce(prev_sets[2], prev_set_1);

      IF spoiled_pct >= 85 THEN
        sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code)];
        sp_label := 'Preview Draft · 3× ' || upper(rel_row.set_code);
        sp_should_run := true;
      ELSIF spoiled_pct >= 70 THEN
        sp_pack_mix := ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), prev_set_1];
        sp_label := 'Preview Draft · 2× ' || upper(rel_row.set_code) || ' + 1× ' || prev_set_1;
        sp_should_run := (iso_dow IN (0, 2, 4, 5, 6));
      ELSE
        sp_pack_mix := ARRAY[upper(rel_row.set_code), prev_set_1, prev_set_2];
        sp_label := 'Preview Draft · 1× ' || upper(rel_row.set_code) || ' + ' || prev_set_1 || '/' || prev_set_2;
        sp_should_run := (iso_dow IN (2, 4, 5, 6));
      END IF;

      IF sp_should_run THEN
        FOREACH sp_hour IN ARRAY ARRAY[18, 17, 15, 10] LOOP
          event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'America/New_York';
          IF NOT EXISTS (
            SELECT 1 FROM app.collection_scheduled_occurrence o
            WHERE abs(extract(epoch FROM (o.starts_at - event_ts))) < 1800
          ) THEN
            INSERT INTO app.collection_scheduled_occurrence (
              idempotency_key, schedule_id, event_kind, title, format_key, set_code,
              spoiler_pack_mix, starts_at, flight_label, commander_bracket,
              entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
              required_product_kind, required_product_qty, min_players, max_players, trophy_title
            ) VALUES (
              'spoiler-preview-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
              NULL, 'spotlight_flashback_draft',
              left(safe_set_name || ' Spoiler Preview Draft', 160),
              'draft', upper(rel_row.set_code), sp_pack_mix, event_ts,
              sp_label, NULL, 600, 0, 200, 64, NULL, 0, 6, 64,
              upper(rel_row.set_code) || ' Spoiler Preview Champion'
            ) ON CONFLICT (idempotency_key) DO NOTHING;

            GET DIAGNOSTICS row_added = ROW_COUNT;
            inserted_count := inserted_count + row_added;
            EXIT;
          END IF;
        END LOOP;
      END IF;

      IF spoiled_pct >= 75 AND iso_dow IN (5, 6) THEN
        FOREACH sp_hour IN ARRAY ARRAY[15, 14, 10, 17] LOOP
          event_ts := (target_date::timestamp + make_interval(hours => sp_hour)) AT TIME ZONE 'America/New_York';
          IF NOT EXISTS (
            SELECT 1 FROM app.collection_scheduled_occurrence o
            WHERE abs(extract(epoch FROM (o.starts_at - event_ts))) < 1800
          ) THEN
            INSERT INTO app.collection_scheduled_occurrence (
              idempotency_key, schedule_id, event_kind, title, format_key, set_code,
              spoiler_pack_mix, starts_at, flight_label, commander_bracket,
              entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
              required_product_kind, required_product_qty, min_players, max_players, trophy_title
            ) VALUES (
              'spoiler-preview-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
              NULL, 'sealed_challenge',
              left(safe_set_name || ' Spoiler Preview Sealed', 160),
              'sealed', upper(rel_row.set_code),
              CASE
                WHEN spoiled_pct >= 85 THEN ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code)]
                ELSE ARRAY[upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), upper(rel_row.set_code), prev_set_1, prev_set_1]
              END,
              event_ts,
              'Weekend Preview Sealed', NULL, 600, 0, 250, 64, NULL, 0, 4, 64,
              upper(rel_row.set_code) || ' Preview Sealed Champion'
            ) ON CONFLICT (idempotency_key) DO NOTHING;

            GET DIAGNOSTICS row_added = ROW_COUNT;
            inserted_count := inserted_count + row_added;
            EXIT;
          END IF;
        END LOOP;
      END IF;
    END LOOP;

    -- Post-Release-Thursday Prerelease Weekend (Fri/Sat/Sun after Release Thursday)
    FOR rel_row IN
      SELECT * FROM app.automated_release_schedule r
      WHERE r.phase = 'pre_prerelease_live'
        AND target_date > (r.global_release_date - 8)
        AND target_date <= (r.global_release_date - 5)
    LOOP
      safe_set_name := left(rel_row.set_name, 120);
      event_ts := (target_date::timestamp + interval '13 hours') AT TIME ZONE 'America/New_York';
      IF NOT EXISTS (
        SELECT 1 FROM app.collection_scheduled_occurrence o
        WHERE abs(extract(epoch FROM (o.starts_at - event_ts))) < 1800
      ) THEN
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          house_bonus_coins, house_bonus_max_players,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL, 'quarterly_prerelease_sealed',
          left(safe_set_name || ' Prerelease Sealed', 160),
          'sealed', rel_row.set_code, event_ts,
          'Prerelease Weekend', NULL, 600, 0, 250, 64, 'prerelease_pack', 1, 4, 64,
          upper(rel_row.set_code) || ' Prerelease Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;

        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

REVOKE ALL ON FUNCTION app.materialize_collection_calendar_horizon(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.materialize_collection_calendar_horizon(integer)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 6. Patch `app.sweep_collection_event_lifecycle` for Playable Boosters,
--    Prerelease Kits, and Multi-Set `pack_mix` Propagation
-- ---------------------------------------------------------------------------
DO $patch_sweep_block_mix$
DECLARE
  src text := replace(
    pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure),
    chr(13),
    ''
  );
  old_sp_lookup text := $old$        IF recipe_id IS NULL THEN
          CONTINUE;
        END IF;

        SELECT sp.id INTO sealed_prod_id
        FROM app.sealed_product sp
        WHERE sp.active
          AND NOT sp.is_container
          AND (occ.set_code IS NULL OR upper(sp.set_code) = upper(occ.set_code))
          AND (occ.required_product_kind IS NULL OR sp.product_line = occ.required_product_kind)
        ORDER BY sp.id DESC
        LIMIT 1;
      END IF;

      INSERT INTO app.limited_event (
        title, format_variant, match_structure, economy_mode, play_mode,
        set_code, pack_recipe_id, max_seats, allow_ai_bots, is_two_headed_giant,
        entry_coins, entry_pack_count, required_product_kind, burn_coins,
        house_bonus_coins, house_bonus_max_players, state
      ) VALUES (
        left(occ.title, 128),
        lim_variant,
        'pod_swiss',
        CASE WHEN occ.play_mode = 'open' THEN 'open_free' ELSE lim_econ END, occ.play_mode,
        CASE WHEN occ.set_code IS NOT NULL AND lower(occ.set_code) ~ '^[a-z0-9]{2,8}$' THEN lower(occ.set_code) ELSE NULL END,
        recipe_id,
        least(greatest(occ.max_players, CASE WHEN lim_2hg THEN 4 ELSE 2 END), 128)::smallint,
        false,
        lim_2hg,
        occ.entry_coins,
        lim_pack_count,
        occ.required_product_kind,
        occ.burn_coins,
        occ.house_bonus_coins,
        occ.house_bonus_max_players,
        'registering'
      ) RETURNING id INTO new_limited_id;$old$;
  new_sp_lookup text := $new$        IF occ.required_product_kind = 'prerelease_pack' AND occ.set_code IS NOT NULL THEN
          sealed_prod_id := app.resolve_sealed_prerelease_kit(occ.set_code, occ.idempotency_key);
        ELSIF occ.set_code IS NOT NULL THEN
          sealed_prod_id := app.resolve_limited_booster_product(occ.set_code, occ.required_product_kind);
        END IF;
        IF sealed_prod_id IS NULL THEN
          SELECT sp.id INTO sealed_prod_id
          FROM app.sealed_product sp
          WHERE sp.active
            AND (occ.required_product_kind = 'prerelease_pack' OR NOT sp.is_container)
            AND (occ.set_code IS NULL OR upper(sp.set_code) = upper(occ.set_code))
            AND (occ.required_product_kind IS NULL OR sp.product_line = occ.required_product_kind)
          ORDER BY sp.id DESC
          LIMIT 1;
        END IF;

        IF recipe_id IS NULL AND sealed_prod_id IS NULL THEN
          CONTINUE;
        END IF;
      END IF;

      new_limited_id := NULL;
      IF lim_pack_count = 0 OR recipe_id IS NOT NULL THEN
        INSERT INTO app.limited_event (
          title, format_variant, match_structure, economy_mode, play_mode,
          set_code, pack_recipe_id, max_seats, allow_ai_bots, is_two_headed_giant,
          entry_coins, entry_pack_count, required_product_kind, burn_coins,
          house_bonus_coins, house_bonus_max_players, state
        ) VALUES (
          left(occ.title, 128),
          lim_variant,
          'pod_swiss',
          CASE WHEN occ.play_mode = 'open' THEN 'open_free' ELSE lim_econ END, occ.play_mode,
          CASE WHEN occ.set_code IS NOT NULL AND lower(occ.set_code) ~ '^[a-z0-9]{2,8}$' THEN lower(occ.set_code) ELSE NULL END,
          recipe_id,
          least(greatest(occ.max_players, CASE WHEN lim_2hg THEN 4 ELSE 2 END), 128)::smallint,
          false,
          lim_2hg,
          occ.entry_coins,
          lim_pack_count,
          occ.required_product_kind,
          occ.burn_coins,
          occ.house_bonus_coins,
          occ.house_bonus_max_players,
          'registering'
        ) RETURNING id INTO new_limited_id;
      END IF;$new$;
  old_sealed_branch text := $old$      ELSE
        lim_variant := 'sealed_deck';
        ev_card_source := 'sealed_deck';
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      END IF;$old$;
  new_sealed_branch text := $new$      ELSE
        lim_variant := CASE WHEN occ.required_product_kind = 'prerelease_pack' THEN 'prerelease_sealed' ELSE 'sealed_deck' END;
        ev_card_source := CASE WHEN occ.required_product_kind = 'prerelease_pack' THEN 'prerelease_sealed' ELSE 'sealed_deck' END;
        lim_econ := CASE WHEN occ.required_product_qty > 0 THEN 'collection_keeper_sealed' ELSE 'collection_phantom_sealed' END;
      END IF;$new$;
  old_ev_cols text := 'required_sealed_product_id, required_product_qty,';
  new_ev_cols text := 'required_sealed_product_id, required_product_qty, pack_mix, pack_mix_label,';
  old_ev_vals text := 'sealed_prod_id, CASE WHEN sealed_prod_id IS NOT NULL THEN lim_pack_count ELSE 0 END,';
  new_ev_vals text := $new$sealed_prod_id, CASE WHEN sealed_prod_id IS NOT NULL THEN lim_pack_count ELSE 0 END,
          CASE
            WHEN occ.spoiler_pack_mix IS NOT NULL AND cardinality(occ.spoiler_pack_mix) > 0
                 AND upper(coalesce(occ.set_code, '')) NOT IN ('CHAOS', 'MYSTERY')
              THEN app.build_event_pack_mix_json(occ.spoiler_pack_mix, ev_target_seats)
            ELSE '[]'::jsonb
          END,
          CASE
            WHEN occ.spoiler_pack_mix IS NOT NULL AND cardinality(occ.spoiler_pack_mix) > 0
                 AND upper(coalesce(occ.set_code, '')) NOT IN ('CHAOS', 'MYSTERY')
              THEN app.format_pack_mix_label(occ.spoiler_pack_mix)
            ELSE NULL
          END,$new$;
BEGIN
  IF position('resolve_sealed_prerelease_kit' IN src) = 0 THEN
    IF position(old_sp_lookup IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to patch sealed_prod_id lookup in app.sweep_collection_event_lifecycle';
    END IF;
    src := replace(src, old_sp_lookup, new_sp_lookup);
  END IF;

  IF position(old_sealed_branch IN src) > 0 THEN
    src := replace(src, old_sealed_branch, new_sealed_branch);
  END IF;

  IF position('build_event_pack_mix_json' IN src) = 0 THEN
    IF position(old_ev_vals IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to patch pack_mix propagation in app.sweep_collection_event_lifecycle';
    END IF;
    -- Only replace the second occurrence (Limited branch, which has `sealed_prod_id` values)
    src := regexp_replace(
      src,
      '(required_sealed_product_id, required_product_qty,)(\s+target_seats, min_seats, total_rounds,\s+allow_ai_bots, allow_custom_cards, share_host_decks,\s+planechase_enabled, is_two_headed_giant, is_ranked,\s+system_entry_coins, system_burn_coins,\s+system_house_bonus_coins, system_house_bonus_max_players,\s+state, starts_at, lobby_expires_at, trophy_title(?:, pod_seeding_mode)?\s+\) VALUES \(\s+''system_scheduled'', occ\.idempotency_key, NULL, false,\s+occ\.play_mode, ''open'', left\(occ\.title, 160\), NULLIF\(left\(btrim\(coalesce\(occ\.flight_label, ''''\)\), 120\), ''''\),\s+ev_card_source, ''swiss'', profile_id,\s+fmt_id, NULL,\s+CASE WHEN occ\.play_mode = ''open'' THEN ''open_free'' WHEN lim_pack_count > 0 THEN ''keeper'' ELSE ''system_phantom'' END,\s+CASE WHEN lim_pack_count > 0 AND sealed_prod_id IS NOT NULL THEN ''player_funded'' ELSE ''none'' END,\s+)sealed_prod_id, CASE WHEN sealed_prod_id IS NOT NULL THEN lim_pack_count ELSE 0 END,',
      '\1 pack_mix, pack_mix_label,\2' || new_ev_vals
    );
    IF position('build_event_pack_mix_json' IN src) = 0 THEN
      RAISE EXCEPTION 'Regex failed to splice pack_mix into Limited app.event INSERT';
    END IF;
  END IF;

  EXECUTE src;
END $patch_sweep_block_mix$;

-- ---------------------------------------------------------------------------
-- 7. Authentic Block-Mix Dealing for ALL Scheduled Phantom Limited Events
--    (Mystery Draft, Mystery Prerelease, Chaos, Crucible Phantom, Standard Phantom)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.deal_scheduled_phantom() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  occ app.collection_scheduled_occurrence;
  mode_code text;
  picked_set text;
  mix_codes text[];
  products uuid[];
  product uuid;
  seat record;
  is_draft boolean := NEW.card_source = 'booster_draft';
  pack_id uuid;
  drawn jsonb;
  kit app.sealed_product;
  kit_id uuid;
  extra_cards jsonb;
  promo jsonb;
  seat_no integer := 0;
  n integer;
  inserted integer;
  code_item text;
  sp_id uuid;
BEGIN
  SELECT o.* INTO occ
  FROM app.collection_scheduled_occurrence o
  WHERE o.unified_event_id = NEW.id
    AND o.idempotency_key = NEW.schedule_occurrence_key
    AND o.required_product_qty = 0;
  IF NOT FOUND THEN
    RETURN NEW;
  END IF;

  mode_code := upper(coalesce(occ.set_code, ''));
  IF NEW.required_product_qty <> 0
     OR NEW.required_sealed_product_id IS NOT NULL
     OR (NOT is_draft AND NEW.card_source NOT IN ('sealed_deck', 'prerelease_sealed'))
     OR (mode_code = 'CHAOS' AND NOT is_draft) THEN
    RAISE EXCEPTION 'Invalid scheduled phantom configuration';
  END IF;

  IF mode_code = 'CHAOS' THEN
    -- Equal odds per released draft set, regardless of how many SKUs it has.
    SELECT array_agg(id ORDER BY random()) INTO products FROM (
      SELECT DISTINCT ON (cs.id) sp.id
      FROM app.sealed_product sp
      JOIN app.card_set cs ON cs.id = sp.set_id
      WHERE sp.active AND NOT sp.is_container
        AND sp.product_line IN ('play_booster', 'draft_booster')
        AND sp.card_count BETWEEN 14 AND 16
        AND cs.released_at <= current_date
        AND sp.booster_config_json->>'boosterKey' IN ('play', 'draft', 'default')
        AND jsonb_array_length(coalesce(sp.booster_config_json->'variants', '[]'::jsonb)) > 0
        AND EXISTS (SELECT 1 FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id = sp.id)
      ORDER BY cs.id, sp.sku_key
    ) eligible;
    NEW.pack_mix_label := 'Chaos Mix';

  ELSIF mode_code = 'MYSTERY' THEN
    IF is_draft THEN
      -- Pick a random released draftable set, then expand it via its authentic block mix!
      SELECT upper(cs.code) INTO picked_set
      FROM app.sealed_product sp
      JOIN app.card_set cs ON cs.id = sp.set_id
      WHERE sp.active AND NOT sp.is_container
        AND sp.product_line IN ('play_booster', 'draft_booster')
        AND sp.card_count BETWEEN 14 AND 16
        AND cs.released_at <= current_date
        AND sp.booster_config_json->>'boosterKey' IN ('play', 'draft', 'default')
        AND jsonb_array_length(coalesce(sp.booster_config_json->'variants', '[]'::jsonb)) > 0
        AND EXISTS (SELECT 1 FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id = sp.id)
      GROUP BY cs.id, cs.code
      ORDER BY random()
      LIMIT 1;

      mix_codes := app.resolve_authentic_limited_pack_mix(picked_set, 'draft');
      products := ARRAY[]::uuid[];
      FOREACH code_item IN ARRAY coalesce(mix_codes, ARRAY[]::text[]) LOOP
        sp_id := app.resolve_limited_booster_product(code_item);
        IF sp_id IS NULL THEN
          RAISE EXCEPTION 'Missing collated phantom booster for %', code_item;
        END IF;
        products := array_append(products, sp_id);
      END LOOP;

      NEW.phantom_product_id := products[1];
      NEW.pack_mix := app.build_event_pack_mix_json(mix_codes, NEW.target_seats);
      NEW.pack_mix_label := coalesce(app.format_pack_mix_label(mix_codes), upper(picked_set));
    ELSE
      SELECT * INTO STRICT kit FROM app.phantom_prerelease_kits() ORDER BY random() LIMIT 1;
      NEW.phantom_product_id := kit.id;
      NEW.pack_mix_label := kit.title;
      products := app.phantom_kit_boosters(kit);
    END IF;

  ELSE
    -- Fixed-set / Crucible / Standard / Flashback / Spoiler scheduled Phantom events.
    IF NOT is_draft AND (occ.spoiler_pack_mix IS NULL OR cardinality(occ.spoiler_pack_mix) = 0) THEN
      kit_id := app.resolve_sealed_prerelease_kit(mode_code, occ.idempotency_key);
      IF kit_id IS NOT NULL THEN
        SELECT * INTO STRICT kit FROM app.sealed_product WHERE id = kit_id;
        NEW.phantom_product_id := kit.id;
        NEW.pack_mix_label := kit.title;
        products := app.phantom_kit_boosters(kit);
      END IF;
    END IF;

    IF products IS NULL THEN
      mix_codes := CASE
        WHEN occ.spoiler_pack_mix IS NOT NULL AND cardinality(occ.spoiler_pack_mix) > 0
          THEN occ.spoiler_pack_mix
        ELSE app.resolve_authentic_limited_pack_mix(mode_code, CASE WHEN is_draft THEN 'draft' ELSE 'sealed' END)
      END;
      products := ARRAY[]::uuid[];
      FOREACH code_item IN ARRAY coalesce(mix_codes, ARRAY[]::text[]) LOOP
        sp_id := app.resolve_limited_booster_product(code_item);
        IF sp_id IS NULL THEN
          RAISE EXCEPTION 'Missing collated phantom booster for %', code_item;
        END IF;
        products := array_append(products, sp_id);
      END LOOP;
      NEW.phantom_product_id := products[1];
      IF NEW.pack_mix = '[]'::jsonb THEN
        NEW.pack_mix := app.build_event_pack_mix_json(mix_codes, NEW.target_seats);
      END IF;
      NEW.pack_mix_label := coalesce(NEW.pack_mix_label, app.format_pack_mix_label(mix_codes), mode_code);
    END IF;
  END IF;

  IF coalesce(cardinality(products), 0) < (CASE WHEN is_draft THEN 3 ELSE 1 END) THEN
    RAISE EXCEPTION 'Missing collated phantom boosters';
  END IF;

  FOR seat IN
    SELECT id, seat_index, pod_index
    FROM app.event_participant
    WHERE event_id = NEW.id AND NOT dropped
    ORDER BY pod_index, seat_index
  LOOP
    IF NOT is_draft AND kit.id IS NOT NULL THEN
      extra_cards := coalesce(kit.authored_contents_json->'fixedCards', '[]'::jsonb);
      IF kit.authored_contents_json IS NULL AND kit.card_count > 0 THEN
        promo := app.roll_prerelease_promo_v1(kit.set_id, upper(kit.set_code), app.new_pack_seed_v1());
        IF promo IS NOT NULL THEN
          extra_cards := jsonb_build_array(promo);
        END IF;
      END IF;
      INSERT INTO app.event_card_pool(event_id, participant_id, card_definition_id, printing_id, quantity, source_kind)
      SELECT NEW.id, seat.id, p.definition_id, p.id, greatest(1, (item->>'quantity')::integer), 'sealed'
      FROM jsonb_array_elements(extra_cards) item
      JOIN app.printing p ON p.id = (item->>'printingId')::uuid;
      GET DIAGNOSTICS inserted = ROW_COUNT;
      IF inserted <> jsonb_array_length(extra_cards) THEN
        RAISE EXCEPTION 'Incomplete phantom kit';
      END IF;
    END IF;

    FOR n IN 1..(CASE WHEN is_draft THEN 3 ELSE cardinality(products) END) LOOP
      product := products[
        CASE
          WHEN NOT is_draft THEN n
          WHEN mode_code = 'CHAOS' THEN 1 + mod(seat_no * 3 + n - 1, cardinality(products))
          ELSE least(n, cardinality(products))
        END
      ];
      drawn := app.draw_sealed_product_v1(product, app.new_pack_seed_v1())->'contents';
      IF is_draft THEN
        INSERT INTO app.event_draft_pack(
          event_id, pod_index, pack_number, origin_seat_index,
          holder_participant_id, awaiting_pick, phantom_product_id
        )
        VALUES (NEW.id, seat.pod_index, n, seat.seat_index, seat.id, n = 1, product)
        RETURNING id INTO pack_id;

        INSERT INTO app.event_draft_item(pack_id, slot_index, card_definition_id, printing_id)
        SELECT pack_id, row_number() OVER (ORDER BY c.ord, copy) - 1, p.definition_id, p.id
        FROM jsonb_array_elements(drawn) WITH ORDINALITY c(item, ord)
        CROSS JOIN LATERAL generate_series(1, (item->>'quantity')::integer) copy
        JOIN app.printing p ON p.id = (item->>'printingId')::uuid;
      ELSE
        INSERT INTO app.event_card_pool(event_id, participant_id, card_definition_id, printing_id, quantity, source_kind)
        SELECT NEW.id, seat.id, p.definition_id, p.id, (item->>'quantity')::integer, 'sealed'
        FROM jsonb_array_elements(drawn) item
        JOIN app.printing p ON p.id = (item->>'printingId')::uuid;
      END IF;
      GET DIAGNOSTICS inserted = ROW_COUNT;
      IF inserted = 0 OR inserted IS DISTINCT FROM (
        SELECT sum(CASE WHEN is_draft THEN (item->>'quantity')::integer ELSE 1 END)
        FROM jsonb_array_elements(drawn) item
      ) THEN
        RAISE EXCEPTION 'Incomplete phantom booster';
      END IF;
    END LOOP;
    seat_no := seat_no + 1;
  END LOOP;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.deal_scheduled_phantom() FROM PUBLIC, anon, authenticated;

-- Allow ALL scheduled phantom Limited events (not just CHAOS/MYSTERY) to use
-- `app.phantom_seat_view` and `app.submit_phantom_action`.
DO $patch_phantom_seat_rpc$
DECLARE
  src text;
BEGIN
  src := replace(pg_get_functiondef('app.phantom_seat_view(uuid)'::regprocedure), chr(13), '');
  src := replace(src, $a$AND o.set_code IN ('CHAOS','MYSTERY')$a$, 'AND o.required_product_qty = 0');
  EXECUTE src;

  src := replace(pg_get_functiondef('app.submit_phantom_action(uuid,uuid[],jsonb)'::regprocedure), chr(13), '');
  src := replace(src, $a$AND o.set_code IN ('CHAOS','MYSTERY')$a$, 'AND o.required_product_qty = 0');
  EXECUTE src;
END $patch_phantom_seat_rpc$;

-- Update `app.resolve_event_pack_recipes` so single-set & block-mix events resolve
-- through `app.resolve_authentic_limited_pack_mix` consistently.
CREATE OR REPLACE FUNCTION app.resolve_event_pack_recipes(
  p_event_id uuid,
  p_pack_count integer DEFAULT 3
) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  occ app.collection_scheduled_occurrence;
  v_count integer := least(greatest(coalesce(p_pack_count, 3), 1), 12);
  v_code text;
  v_codes text[];
  v_recipe_id uuid;
  v_result jsonb := '[]'::jsonb;
  i integer;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'missing');
  END IF;

  SELECT * INTO occ
  FROM app.collection_scheduled_occurrence
  WHERE unified_event_id = p_event_id
     OR idempotency_key = ev.schedule_occurrence_key
  LIMIT 1;

  -- Case 1: Chaos Draft -> completely random pack from ANY active booster set per slot
  IF upper(coalesce(occ.set_code, '')) = 'CHAOS' THEN
    FOR i IN 1..v_count LOOP
      SELECT upper(cs.code), br.id INTO v_code, v_recipe_id
      FROM app.booster_recipe br
      JOIN app.booster_product bp ON bp.id = br.product_id
      JOIN app.card_set cs ON cs.id = bp.set_id
      WHERE app.resolve_limited_booster_product(cs.code) IS NOT NULL
      ORDER BY random()
      LIMIT 1;

      v_result := v_result || jsonb_build_object(
        'setCode', v_code,
        'recipeId', v_recipe_id,
        'mode', 'chaos_random'
      );
    END LOOP;
    RETURN jsonb_build_object('status', 'success', 'packs', v_result);
  END IF;

  -- Case 2: Explicit pack mix (Spoiler Preview or Authentic Block Mix)
  IF occ.id IS NOT NULL AND occ.spoiler_pack_mix IS NOT NULL AND cardinality(occ.spoiler_pack_mix) > 0 THEN
    v_codes := occ.spoiler_pack_mix;
  ELSE
    v_codes := app.resolve_authentic_limited_pack_mix(
      coalesce(occ.set_code, 'FDN'),
      CASE WHEN ev.card_source IN ('sealed_deck', 'prerelease_sealed') THEN 'sealed' ELSE 'draft' END
    );
  END IF;

  IF v_codes IS NOT NULL AND cardinality(v_codes) > 0 THEN
    FOREACH v_code IN ARRAY v_codes LOOP
      SELECT br.id INTO v_recipe_id
      FROM app.booster_recipe br
      JOIN app.booster_product bp ON bp.id = br.product_id
      JOIN app.card_set cs ON cs.id = bp.set_id
      WHERE upper(cs.code) = upper(v_code)
      ORDER BY br.id DESC
      LIMIT 1;

      v_result := v_result || jsonb_build_object(
        'setCode', upper(v_code),
        'recipeId', v_recipe_id,
        'mode', CASE WHEN v_recipe_id IS NULL THEN 'spoiler_pool_synthesis' ELSE 'booster_recipe' END
      );
    END LOOP;
    RETURN jsonb_build_object('status', 'success', 'packs', v_result);
  END IF;

  RETURN jsonb_build_object('status', 'success', 'packs', v_result);
END $$;

REVOKE ALL ON FUNCTION app.resolve_event_pack_recipes(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_event_pack_recipes(uuid, integer)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 8. Multi-Pack Keeper Support in `app.join_event_lobby`
--    (backward-compatible 7th arg `p_owned_pack_mix jsonb DEFAULT NULL`)
-- ---------------------------------------------------------------------------
DROP FUNCTION IF EXISTS app.join_event_lobby(uuid, text, uuid, smallint, uuid, text);

CREATE FUNCTION app.join_event_lobby(
  p_event_id uuid,
  p_team_ref text DEFAULT NULL::text,
  p_deck_revision_id uuid DEFAULT NULL::uuid,
  p_owned_packs_to_use smallint DEFAULT 0,
  p_pool_id uuid DEFAULT NULL::uuid,
  p_invite_code text DEFAULT NULL::text,
  p_owned_pack_mix jsonb DEFAULT NULL::jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  prof app.table_profile_revision;
  seat_count integer;
  next_seat smallint;
  clean_team text := NULLIF(btrim(coalesce(p_team_ref, '')), '');
  team_cap integer;
  team_count integer;
  owned_packs smallint := greatest(0, coalesce(p_owned_packs_to_use, 0));
  missing_packs integer := 0;
  v_pool_id uuid := p_pool_id;
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  entry_coins numeric(78,0) := 0;
  total_coins numeric(78,0) := 0;
  v_owner_id uuid;
  v_coin_def uuid;
  v_pack_def uuid;
  v_coin_inv uuid;
  v_pack_inv uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_res jsonb;
  v_part_id uuid;
  v_deck_bracket smallint;
  -- Multi-pack Keeper mix state
  v_is_multi_pack boolean := false;
  v_mix_line record;
  v_mix_reqs jsonb := '[]'::jsonb;
  v_mix_bundle jsonb := '[]'::jsonb;
  v_mix_inv_ids uuid[] := ARRAY[]::uuid[];
  v_mix_pool_ids uuid[] := ARRAY[]::uuid[];
  v_req_owned integer;
  v_req_missing integer;
  v_line_quote numeric(78,0);
  v_avail_owned bigint;
  v_remaining_legacy integer;
  v_total_owned_used integer := 0;
  v_total_missing_packs integer := 0;
  v_req_entry jsonb;
  v_req_sp_id uuid;
  v_req_pool_id uuid;
  v_req_inv_id uuid;
  v_req_qty integer;
  v_req_own integer;
  v_req_miss integer;
BEGIN
  IF actor IS NOT NULL AND app.has_active_restriction(actor, 'event_participation') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'Event participation is temporarily restricted on this account.'));
  END IF;

  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event row
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  -- Enforce event visibility access control.
  IF ev.visibility = 'friends_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.friendship f
      WHERE f.account_low_id = least(actor, ev.host_account_id)
        AND f.account_high_id = greatest(actor, ev.host_account_id)
        AND f.state = 'accepted'
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'event is restricted to friends of the host'));
    END IF;
  ELSIF ev.visibility = 'invite_only' AND ev.host_account_id IS NOT NULL AND actor <> ev.host_account_id THEN
    IF ev.invite_code IS NULL OR p_invite_code IS NULL OR btrim(p_invite_code) <> ev.invite_code THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('visibility', 'valid invite code is required to join this event'));
    END IF;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  -- Scheduled Collection Play eligibility: format-matching Collection deck, Commander Bracket.
  IF ev.origin = 'system_scheduled' AND ev.play_mode = 'collection' THEN
    IF ev.card_source = 'constructed' THEN
      IF p_deck_revision_id IS NULL OR NOT EXISTS (
        SELECT 1
        FROM app.deck_revision r
        JOIN app.deck d ON d.id = r.deck_id
        WHERE r.id = p_deck_revision_id
          AND d.account_id = actor
          AND d.mode = 'collection'
          AND d.format_id = ev.format_id
      ) THEN
        RETURN jsonb_build_object(
          'status', 'fail',
          'data', jsonb_build_object('deck', 'valid owned collection deck matching the event format is required')
        );
      END IF;

      IF ev.commander_bracket IS NOT NULL THEN
        SELECT a.assessed_bracket INTO v_deck_bracket
        FROM app.deck_bracket_assessment a
        WHERE a.deck_revision_id = p_deck_revision_id
          AND a.owner_account_id = actor;

        IF v_deck_bracket IS NULL OR v_deck_bracket <> ev.commander_bracket THEN
          RETURN jsonb_build_object(
            'status', 'fail',
            'data', jsonb_build_object(
              'bracket',
              format('deck must be assessed in Commander Bracket %s to enter this event', ev.commander_bracket)
            )
          );
        END IF;
      END IF;
    END IF;
  END IF;

  SELECT * INTO STRICT prof FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count >= ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'event lobby is full'));
  END IF;

  IF prof.entry_unit IN ('team_2', 'team_3') THEN
    team_cap := CASE WHEN prof.entry_unit = 'team_2' THEN 2 ELSE 3 END;
    IF clean_team IS NULL AND ev.origin = 'system_scheduled' THEN
      SELECT 'team-' || gs::text INTO clean_team
      FROM generate_series(1, greatest(1, ceil(ev.target_seats::numeric / team_cap)::integer)) AS gs
      WHERE (
        SELECT count(*)::integer
        FROM app.event_participant ep
        WHERE ep.event_id = p_event_id AND ep.team_ref = 'team-' || gs::text
      ) < team_cap
      ORDER BY gs ASC
      LIMIT 1;
    END IF;
    IF clean_team IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'teamRef is required for team events'));
    END IF;
    SELECT count(*)::integer INTO team_count
    FROM app.event_participant
    WHERE event_id = p_event_id AND team_ref = clean_team;
    IF team_count >= team_cap THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'selected team is full'));
    END IF;
  END IF;

  -- Pick lowest unused seat_index in [0, target_seats - 1].
  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.target_seats - 1) AS gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND ep.seat_index = gs
  )
  ORDER BY gs ASC
  LIMIT 1;

  -- Compute entry packs + system entry fee + prize fee + host extra fee for Collection Play.
  IF ev.play_mode = 'collection' THEN
    v_is_multi_pack := (
      ev.pack_funding_mode = 'player_funded'
      AND ev.required_product_qty > 0
      AND jsonb_typeof(ev.pack_mix) = 'array'
      AND (
        SELECT count(DISTINCT (elem->>'sealedProductId'))
        FROM jsonb_array_elements(ev.pack_mix) elem
        WHERE coalesce(elem->>'sealedProductId', '') <> ''
      ) > 1
    );

    IF v_is_multi_pack THEN
      SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
      IF v_owner_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'active asset owner unavailable'));
      END IF;

      v_remaining_legacy := owned_packs;

      -- Step A: Aggregate distinct sealed products required per player & resolve pools.
      FOR v_mix_line IN
        SELECT
          (elem->>'sealedProductId')::uuid AS sp_id,
          sum(
            greatest(
              1,
              coalesce(
                (elem->>'perPlayerQuantity')::integer,
                greatest(1, coalesce((elem->>'quantity')::integer, 1) / greatest(1, ev.target_seats))
              )
            )
          )::integer AS req_qty
        FROM jsonb_array_elements(ev.pack_mix) elem
        WHERE coalesce(elem->>'sealedProductId', '') <> ''
        GROUP BY (elem->>'sealedProductId')::uuid
        ORDER BY (elem->>'sealedProductId')::uuid ASC
      LOOP
        IF p_owned_pack_mix IS NOT NULL AND jsonb_typeof(p_owned_pack_mix) = 'object' THEN
          v_req_owned := greatest(0, coalesce((p_owned_pack_mix->>(v_mix_line.sp_id::text))::integer, 0));
        ELSIF p_owned_pack_mix IS NOT NULL AND jsonb_typeof(p_owned_pack_mix) = 'array' THEN
          SELECT coalesce(sum(greatest(0, coalesce((it->>'quantity')::integer, 0))), 0)::integer
          INTO v_req_owned
          FROM jsonb_array_elements(p_owned_pack_mix) it
          WHERE (it->>'sealedProductId') = v_mix_line.sp_id::text;
        ELSIF v_remaining_legacy > 0 THEN
          SELECT coalesce(
            greatest(
              ia.owned_quantity - coalesce((
                SELECT sum(hl.quantity)
                FROM app.hold_line hl
                JOIN app.asset_hold ah ON ah.id = hl.hold_id
                WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
              ), 0),
              0
            ),
            0
          ) INTO v_avail_owned
          FROM app.asset_definition ad
          JOIN app.inventory_asset ia
            ON ia.owner_id = v_owner_id
           AND ia.asset_definition_id = ad.id
          WHERE ad.kind = 'sealed_product'
            AND ad.sealed_product_id = v_mix_line.sp_id
          LIMIT 1;
          v_req_owned := least(v_mix_line.req_qty, v_remaining_legacy, coalesce(v_avail_owned, 0)::integer);
          v_remaining_legacy := v_remaining_legacy - v_req_owned;
        ELSE
          v_req_owned := 0;
        END IF;

        v_req_owned := least(v_mix_line.req_qty, greatest(0, v_req_owned));
        v_req_missing := v_mix_line.req_qty - v_req_owned;
        v_req_pool_id := NULL;

        IF v_req_missing > 0 THEN
          SELECT p.id INTO v_req_pool_id
          FROM app.set_supply_pool p
          JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
          WHERE sp.id = v_mix_line.sp_id AND p.state = 'active'
          ORDER BY p.created_at DESC
          LIMIT 1;
          IF v_req_pool_id IS NULL THEN
            RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
          END IF;
          v_mix_pool_ids := array_append(v_mix_pool_ids, v_req_pool_id);
        END IF;

        v_total_owned_used := v_total_owned_used + v_req_owned;
        v_total_missing_packs := v_total_missing_packs + v_req_missing;
        v_mix_reqs := v_mix_reqs || jsonb_build_array(jsonb_build_object(
          'spId', v_mix_line.sp_id,
          'poolId', v_req_pool_id,
          'reqQty', v_mix_line.req_qty,
          'ownedQty', v_req_owned,
          'missingQty', v_req_missing
        ));
      END LOOP;

      owned_packs := v_total_owned_used::smallint;
      missing_packs := v_total_missing_packs;

      -- Lock 2: Lock all involved supply pools strictly ORDER BY id ASC
      IF cardinality(v_mix_pool_ids) > 0 THEN
        PERFORM p.id
        FROM app.set_supply_pool p
        WHERE p.id = ANY(v_mix_pool_ids)
        ORDER BY p.id ASC
        FOR UPDATE;
      END IF;

      -- Quote every missing product against its locked pool
      FOR v_req_entry IN SELECT value FROM jsonb_array_elements(v_mix_reqs) LOOP
        v_req_miss := (v_req_entry->>'missingQty')::integer;
        IF v_req_miss > 0 THEN
          v_req_sp_id := (v_req_entry->>'spId')::uuid;
          v_req_pool_id := (v_req_entry->>'poolId')::uuid;
          SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_req_pool_id;
          SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_sp_id AND active;
          IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
            RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'supply pool or sealed product unavailable'));
          END IF;
          v_line_quote := app.quote_set_pool_sku_coins(
            v_sp.base_price_coins,
            v_sp.pack_equivalent_units,
            v_req_miss,
            v_pool.starting_pack_units,
            v_pool.remaining_pack_units - v_pool.reserved_pack_units
          );
          IF v_line_quote IS NULL OR v_line_quote <= 0 THEN
            RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock for entry packs'));
          END IF;
          entry_coins := entry_coins + v_line_quote;
        END IF;
      END LOOP;

      total_coins := entry_coins + ev.system_entry_coins + ev.prize_fee_per_player_coins + ev.host_extra_fee_coins;

      IF total_coins > 0 OR owned_packs > 0 THEN
        IF total_coins > 0 THEN
          SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
          v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);
          v_mix_inv_ids := array_append(v_mix_inv_ids, v_coin_inv);
          v_mix_bundle := v_mix_bundle || jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', total_coins::text));
        END IF;

        FOR v_req_entry IN SELECT value FROM jsonb_array_elements(v_mix_reqs) LOOP
          v_req_own := (v_req_entry->>'ownedQty')::integer;
          IF v_req_own > 0 THEN
            v_req_sp_id := (v_req_entry->>'spId')::uuid;
            v_pack_def := app.ensure_sealed_product_asset(v_req_sp_id);
            v_pack_inv := app.ensure_inventory(v_owner_id, v_pack_def);
            v_mix_inv_ids := array_append(v_mix_inv_ids, v_pack_inv);
            v_mix_bundle := v_mix_bundle || jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_req_own::text));
          END IF;
        END LOOP;

        -- Lock 3: Inventory rows strictly ordered by id
        PERFORM id FROM app.inventory_asset
        WHERE id = ANY(v_mix_inv_ids)
        ORDER BY id ASC
        FOR UPDATE;

        IF NOT app.bundle_available(v_owner_id, v_mix_bundle) THEN
          IF total_coins > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', total_coins::text))) THEN
            RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('coins', 'not enough available coins'));
          END IF;
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packs', 'not enough available owned packs'));
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_entry_hold', p_event_id::text || ':' || actor::text || ':' || gen_random_uuid()::text, 'unified_event_join_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_owner_id, 'event_entry', p_event_id::text || ':' || v_hold_op::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        IF total_coins > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_hold_id, v_coin_inv, total_coins);
        END IF;

        FOR v_req_entry IN SELECT value FROM jsonb_array_elements(v_mix_reqs) LOOP
          v_req_own := (v_req_entry->>'ownedQty')::integer;
          IF v_req_own > 0 THEN
            v_req_sp_id := (v_req_entry->>'spId')::uuid;
            v_pack_def := app.ensure_sealed_product_asset(v_req_sp_id);
            v_pack_inv := app.ensure_inventory(v_owner_id, v_pack_def);
            INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
            VALUES (v_hold_id, v_pack_inv, v_req_own);
          END IF;
        END LOOP;

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        FOR v_req_entry IN SELECT value FROM jsonb_array_elements(v_mix_reqs) LOOP
          v_req_miss := (v_req_entry->>'missingQty')::integer;
          IF v_req_miss > 0 THEN
            v_res := app.reserve_set_supply_units(
              (v_req_entry->>'poolId')::uuid,
              (v_req_entry->>'spId')::uuid,
              p_event_id,
              actor,
              'entry_pack',
              v_req_miss,
              v_hold_id,
              coalesce(ev.lobby_expires_at, clock_timestamp() + interval '30 minutes')
            );
            IF v_res->>'status' <> 'success' THEN
              RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'supply reservation failed');
            END IF;
          END IF;
        END LOOP;
      END IF;

    ELSE
      -- Single-product Keeper or non-pack Collection Play entry
      IF ev.pack_funding_mode = 'player_funded' AND ev.required_product_qty > 0 AND ev.required_sealed_product_id IS NOT NULL THEN
        IF p_owned_pack_mix IS NOT NULL AND jsonb_typeof(p_owned_pack_mix) = 'object' THEN
          owned_packs := greatest(0, coalesce((p_owned_pack_mix->>(ev.required_sealed_product_id::text))::integer, owned_packs))::smallint;
        END IF;
        IF owned_packs > ev.required_product_qty THEN
          owned_packs := ev.required_product_qty;
        END IF;
        missing_packs := ev.required_product_qty - owned_packs;
      ELSE
        owned_packs := 0;
        missing_packs := 0;
      END IF;

      IF missing_packs > 0 THEN
        IF v_pool_id IS NULL THEN
          SELECT p.id INTO v_pool_id
          FROM app.set_supply_pool p
          JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
          WHERE sp.id = ev.required_sealed_product_id AND p.state = 'active'
          ORDER BY p.created_at DESC
          LIMIT 1;
        END IF;
        IF v_pool_id IS NULL THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
        END IF;

        -- Lock 2: Supply pool before inventory_asset
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = ev.required_sealed_product_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'supply pool or sealed product unavailable'));
        END IF;

        entry_coins := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          missing_packs,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF entry_coins IS NULL OR entry_coins <= 0 THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock for entry packs'));
        END IF;
      END IF;

      total_coins := entry_coins + ev.system_entry_coins + ev.prize_fee_per_player_coins + ev.host_extra_fee_coins;

      IF total_coins > 0 OR owned_packs > 0 THEN
        SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
        IF v_owner_id IS NULL THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'active asset owner unavailable'));
        END IF;

        IF total_coins > 0 THEN
          SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
          v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);
        END IF;
        IF owned_packs > 0 THEN
          v_pack_def := app.ensure_sealed_product_asset(ev.required_sealed_product_id);
          v_pack_inv := app.ensure_inventory(v_owner_id, v_pack_def);
        END IF;

        -- Lock 3: Inventory rows strictly ordered by id
        PERFORM id FROM app.inventory_asset
        WHERE id IN (v_coin_inv, v_pack_inv)
        ORDER BY id FOR UPDATE;

        IF total_coins > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', total_coins::text))) THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('coins', 'not enough available coins'));
        END IF;
        IF owned_packs > 0 AND NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', owned_packs::text))) THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packs', 'not enough available owned packs'));
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_entry_hold', p_event_id::text || ':' || actor::text || ':' || gen_random_uuid()::text, 'unified_event_join_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_owner_id, 'event_entry', p_event_id::text || ':' || v_hold_op::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        IF total_coins > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_hold_id, v_coin_inv, total_coins);
        END IF;
        IF owned_packs > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_hold_id, v_pack_inv, owned_packs);
        END IF;

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        IF missing_packs > 0 THEN
          v_res := app.reserve_set_supply_units(
            v_pool_id,
            ev.required_sealed_product_id,
            p_event_id,
            actor,
            'entry_pack',
            missing_packs,
            v_hold_id,
            coalesce(ev.lobby_expires_at, clock_timestamp() + interval '30 minutes')
          );
          IF v_res->>'status' <> 'success' THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'supply reservation failed');
          END IF;
        END IF;
      END IF;
    END IF;
  END IF;

  INSERT INTO app.event_participant (
    event_id, seat_index, team_ref, account_id, controller_kind,
    deck_revision_id, owned_packs_used, entry_hold_id
  ) VALUES (
    p_event_id, next_seat, clean_team, actor, 'human',
    p_deck_revision_id, owned_packs, v_hold_id
  ) RETURNING id INTO v_part_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'participantId', v_part_id,
      'seatIndex', next_seat,
      'breakdown', jsonb_build_object(
        'ownedPacksUsed', owned_packs,
        'purchasedPacks', missing_packs,
        'packCoins', entry_coins::text,
        'systemEntryCoins', ev.system_entry_coins::text,
        'prizeFeeCoins', ev.prize_fee_per_player_coins::text,
        'hostExtraFeeCoins', ev.host_extra_fee_coins::text,
        'totalCoins', total_coins::text
      )
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.join_event_lobby(uuid, text, uuid, smallint, uuid, text, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.join_event_lobby(uuid, text, uuid, smallint, uuid, text, jsonb)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 9. Calendar Read RPC: Expose Resolved Per-Player `packMix` + Owned Counts
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_collection_event_calendar(
  p_from timestamptz,
  p_until timestamptz
) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  now_ts timestamptz := clock_timestamp();
  default_week_start timestamptz := (date_trunc('week', now_ts AT TIME ZONE 'UTC') AT TIME ZONE 'UTC') - interval '1 day';
  window_from timestamptz := coalesce(p_from, default_week_start);
  window_until timestamptz := coalesce(p_until, greatest(window_from + interval '14 days', now_ts + interval '14 days'));
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF window_until < window_from OR window_until - window_from > interval '60 days' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('window', 'calendar window must be between 0 and 60 days'));
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE o.play_mode = 'collection'
      AND o.starts_at >= now_ts - interval '1 day'
      AND o.starts_at <= now_ts + interval '7 days'
  ) OR (
    window_until > now_ts + interval '7 days'
    AND window_until <= now_ts + interval '58 days'
    AND NOT EXISTS (
      SELECT 1 FROM app.collection_scheduled_occurrence o
      WHERE o.play_mode = 'collection'
        AND o.starts_at >= window_until - interval '7 days'
        AND o.starts_at <= window_until
    )
  ) THEN
    PERFORM app.materialize_collection_calendar_horizon(
      least(greatest(ceil(extract(epoch FROM (window_until - now_ts)) / 86400.0)::integer + 2, 14), 60)
    );
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.collection_scheduled_occurrence o
    WHERE (o.state = 'scheduled' AND o.starts_at <= now_ts)
       OR (o.state = 'open' AND o.starts_at + interval '30 minutes' <= now_ts)
  ) OR EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.state = 'lobby'
      AND e.origin <> 'system_scheduled'
      AND e.lobby_expires_at IS NOT NULL
      AND e.lobby_expires_at <= now_ts
  ) THEN
    PERFORM app.sweep_collection_event_lifecycle(0);
    PERFORM app.sweep_unified_event_lifecycle();
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'setName', CASE
      WHEN upper(coalesce(o.set_code, '')) = 'CHAOS' THEN 'Chaos Mix'
      WHEN o.set_code = 'MYSTERY' THEN 'Set revealed at start'
      ELSE cs.name
    END,
    'spoilerPackMix', CASE
      WHEN o.spoiler_pack_mix IS NOT NULL THEN to_jsonb(o.spoiler_pack_mix)
      ELSE NULL
    END,
    'packMix', CASE
      WHEN o.spoiler_pack_mix IS NOT NULL AND cardinality(o.spoiler_pack_mix) > 0
           AND upper(coalesce(o.set_code, '')) NOT IN ('CHAOS', 'MYSTERY') THEN (
        SELECT jsonb_agg(
          jsonb_build_object(
            'sealedProductId', elem->>'sealedProductId',
            'setCode', elem->>'setCode',
            'setName', elem->>'setName',
            'title', elem->>'title',
            'quantity', coalesce((elem->>'perPlayerQuantity')::integer, 1),
            'productLine', elem->>'productLine',
            'ownedPacks', coalesce((
              SELECT greatest(
                ia.owned_quantity - coalesce((
                  SELECT sum(hl.quantity)
                  FROM app.hold_line hl
                  JOIN app.asset_hold ah ON ah.id = hl.hold_id
                  WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
                ), 0),
                0
              )::integer
              FROM app.asset_owner ao
              JOIN app.asset_definition ad
                ON ad.kind = 'sealed_product'
               AND ad.sealed_product_id = (elem->>'sealedProductId')::uuid
              JOIN app.inventory_asset ia
                ON ia.owner_id = ao.id
               AND ia.asset_definition_id = ad.id
              WHERE ao.account_id = actor
                AND ao.state = 'active'
              LIMIT 1
            ), 0)
          ) ORDER BY ord ASC
        )
        FROM jsonb_array_elements(
          CASE
            WHEN e.id IS NOT NULL AND jsonb_array_length(coalesce(e.pack_mix, '[]'::jsonb)) > 0
              THEN e.pack_mix
            ELSE app.build_event_pack_mix_json(o.spoiler_pack_mix, 1)
          END
        ) WITH ORDINALITY AS t(elem, ord)
      )
      ELSE NULL
    END,
    'flightLabel', o.flight_label,
    'commanderBracket', o.commander_bracket,
    'entryCoins', o.entry_coins::bigint,
    'burnCoins', o.burn_coins::bigint,
    'houseBonusCoins', o.house_bonus_coins::bigint,
    'houseBonusMaxPlayers', o.house_bonus_max_players,
    'requiredProductKind', o.required_product_kind,
    'requiredProductQty', o.required_product_qty,
    'minPlayers', o.min_players,
    'maxPlayers', o.max_players,
    'trophyTitle', o.trophy_title,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'lobbyExpiresAt', CASE
      WHEN e.lobby_expires_at IS NOT NULL THEN to_char(e.lobby_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      ELSE to_char((o.starts_at + interval '30 minutes') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    END,
    'unifiedEventId', o.unified_event_id,
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'participantCount', coalesce((
      SELECT count(*)::integer FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND NOT ep.dropped
    ), 0),
    'myParticipantId', (
      SELECT ep.id FROM app.event_participant ep
      WHERE ep.event_id = o.unified_event_id AND ep.account_id = actor AND NOT ep.dropped
      LIMIT 1
    ),
    'myOwnedPacks', coalesce((
      SELECT greatest(
        ia.owned_quantity - coalesce((
          SELECT sum(hl.quantity)
          FROM app.hold_line hl
          JOIN app.asset_hold ah ON ah.id = hl.hold_id
          WHERE hl.inventory_asset_id = ia.id AND ah.state = 'held'
        ), 0),
        0
      )::integer
      FROM app.asset_owner ao
      JOIN app.asset_definition ad
        ON ad.kind = 'sealed_product'
       AND ad.sealed_product_id = e.required_sealed_product_id
      JOIN app.inventory_asset ia
        ON ia.owner_id = ao.id
       AND ia.asset_definition_id = ad.id
      WHERE ao.account_id = actor
        AND ao.state = 'active'
        AND e.required_sealed_product_id IS NOT NULL
      LIMIT 1
    ), 0),
    'state', CASE
      WHEN e.state = 'lobby' THEN 'open'
      WHEN e.state IN ('drafting', 'deckbuilding', 'running') THEN 'running'
      WHEN e.state IN ('completed', 'canceled') THEN e.state
      ELSE o.state
    END
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  LEFT JOIN app.event e ON e.id = o.unified_event_id
  LEFT JOIN app.card_set cs ON upper(cs.code) = upper(o.set_code)
  WHERE o.play_mode = 'collection'
    AND o.starts_at >= window_from
    AND o.starts_at <= window_until;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

REVOKE ALL ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_collection_event_calendar(timestamptz, timestamptz)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 10. Re-materialize unjoined future Limited occurrences & verify zero overlaps
-- ---------------------------------------------------------------------------
DELETE FROM app.collection_scheduled_occurrence o
WHERE o.state = 'scheduled'
  AND o.unified_event_id IS NULL
  AND o.limited_event_id IS NULL
  AND o.starts_at > clock_timestamp()
  AND (
    o.format_key IN ('draft', 'sealed')
    OR o.idempotency_key LIKE 'fri-draft-%'
    OR o.idempotency_key LIKE 'fri-phantom-draft-%'
    OR o.idempotency_key LIKE 'sat-sealed-%'
    OR o.idempotency_key LIKE 'sat-standard-sealed:%'
  );

SELECT app.materialize_collection_calendar_horizon(35);

DO $verify_crucible_limited_no_overlaps$
DECLARE
  v_overlap_count integer := 0;
BEGIN
  WITH future_slots AS (
    SELECT id, starts_at
    FROM app.collection_scheduled_occurrence
    WHERE play_mode = 'collection'
      AND starts_at >= clock_timestamp()
      AND state <> 'canceled'
  )
  SELECT count(*)::integer INTO v_overlap_count
  FROM future_slots a
  JOIN future_slots b
    ON a.id < b.id
   AND abs(extract(epoch FROM (a.starts_at - b.starts_at))) < 1800;

  IF v_overlap_count > 0 THEN
    RAISE EXCEPTION USING
      ERRCODE = '23514',
      MESSAGE = format('calendar has %s overlapping upcoming scheduled event pair(s)', v_overlap_count);
  END IF;
END $verify_crucible_limited_no_overlaps$;

NOTIFY pgrst, 'reload schema';
COMMIT;
