-- Cross-set collation RPC, database-backed collation augmentation layer
-- (slot replacement & whole-pack variant injection, surviving MTGJSON refreshes),
-- and globally-unique finite serialized card pools (e.g. /500, 001/001).

BEGIN;

-- Preserve the raw MTGJSON booster config separately from the compiled (augmented)
-- booster_config_json so re-applying augmentations is always idempotent.
ALTER TABLE app.sealed_product
  ADD COLUMN IF NOT EXISTS base_booster_config_json jsonb;

UPDATE app.sealed_product
SET base_booster_config_json = booster_config_json
WHERE base_booster_config_json IS NULL
  AND booster_config_json IS NOT NULL;

-- ---------------------------------------------------------------------------
-- 1. Cross-set printing lookup RPC for MTGJSON sourceSetCodes resolution
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.resolve_printings_by_scryfall_ids(p_scryfall_ids text[])
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_norm text[];
  v_result jsonb;
BEGIN
  IF p_scryfall_ids IS NULL OR cardinality(p_scryfall_ids) = 0 THEN
    RETURN '[]'::jsonb;
  END IF;

  SELECT ARRAY(
    SELECT DISTINCT lower(btrim(x))
    FROM unnest(p_scryfall_ids) AS x
    WHERE btrim(coalesce(x, '')) <> ''
    LIMIT 5000
  ) INTO v_norm;

  SELECT COALESCE(
    jsonb_agg(
      jsonb_build_object(
        'id', p.id,
        'scryfallId', lower(regexp_replace(p.external_printing_ref, '^scryfall:', '', 'i')),
        'finish', lower(p.finish)
      )
    ),
    '[]'::jsonb
  )
  INTO v_result
  FROM app.printing p
  WHERE p.external_printing_ref IS NOT NULL
    AND lower(regexp_replace(p.external_printing_ref, '^scryfall:', '', 'i')) = ANY(v_norm);

  RETURN v_result;
END;
$$;

REVOKE ALL ON FUNCTION app.resolve_printings_by_scryfall_ids(text[])
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_printings_by_scryfall_ids(text[])
  TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Collation augmentation rules table
-- ---------------------------------------------------------------------------
CREATE TABLE app.sealed_collation_augmentation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  rule_key text NOT NULL UNIQUE CHECK (rule_key ~ '^[a-z0-9][a-z0-9_-]{2,95}$'),
  set_code text NOT NULL CHECK (set_code ~ '^[A-Za-z0-9]{2,16}$'),
  product_line text CHECK (product_line IS NULL OR product_line IN (
    'draft_booster',
    'play_booster',
    'set_booster',
    'collector_booster',
    'jumpstart_booster',
    'theme_booster',
    'promo_pack',
    'tournament_pack',
    'prerelease_pack'
  )),
  sku_key text CHECK (sku_key IS NULL OR sku_key ~ '^[a-z0-9][a-z0-9_-]{2,95}$'),
  kind text NOT NULL CHECK (kind IN ('slot_replacement', 'variant_injection')),
  odds_numerator bigint NOT NULL CHECK (odds_numerator > 0),
  odds_denominator bigint NOT NULL CHECK (odds_denominator > odds_numerator),
  target_sheet_key text CHECK (
    (kind = 'slot_replacement' AND target_sheet_key IS NOT NULL AND length(btrim(target_sheet_key)) BETWEEN 1 AND 128)
    OR (kind = 'variant_injection' AND target_sheet_key IS NULL)
  ),
  sheet_key text NOT NULL CHECK (length(btrim(sheet_key)) BETWEEN 1 AND 128),
  finish_kind text NOT NULL DEFAULT 'nonfoil',
  is_foil boolean NOT NULL DEFAULT false,
  allow_duplicates boolean NOT NULL DEFAULT false,
  reveal_chapter smallint NOT NULL DEFAULT 3 CHECK (reveal_chapter BETWEEN 0 AND 32),
  variant_card_count integer CHECK (variant_card_count IS NULL OR variant_card_count BETWEEN 1 AND 60),
  slots_json jsonb CHECK (slots_json IS NULL OR jsonb_typeof(slots_json) = 'array'),
  pool_spec_json jsonb NOT NULL CHECK (jsonb_typeof(pool_spec_json) = 'object'),
  metadata_json jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata_json) = 'object'),
  active boolean NOT NULL DEFAULT true,
  description text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX sealed_collation_augmentation_set_idx
  ON app.sealed_collation_augmentation (upper(set_code))
  WHERE active;

ALTER TABLE app.sealed_collation_augmentation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_collation_augmentation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.sealed_collation_augmentation
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, rule_key, set_code, product_line, sku_key, kind,
  odds_numerator, odds_denominator, target_sheet_key, sheet_key,
  finish_kind, is_foil, allow_duplicates, reveal_chapter,
  variant_card_count, metadata_json, active, description
) ON app.sealed_collation_augmentation TO authenticated;
GRANT SELECT ON app.sealed_collation_augmentation TO service_role;

CREATE POLICY authenticated_sealed_collation_augmentation_read
  ON app.sealed_collation_augmentation
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- ---------------------------------------------------------------------------
-- 3. Finite / serialized card pool & atomic claim registry
-- ---------------------------------------------------------------------------
CREATE TABLE app.sealed_serial_pool (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  pool_key text NOT NULL UNIQUE CHECK (pool_key ~ '^[a-z0-9][a-z0-9_-]{2,95}$'),
  set_code text NOT NULL CHECK (set_code ~ '^[A-Za-z0-9]{2,16}$'),
  product_line text CHECK (product_line IS NULL OR product_line IN (
    'draft_booster',
    'play_booster',
    'set_booster',
    'collector_booster',
    'jumpstart_booster',
    'theme_booster',
    'promo_pack',
    'tournament_pack',
    'prerelease_pack'
  )),
  printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  fallback_printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  printing_selector_json jsonb CHECK (
    printing_selector_json IS NULL OR jsonb_typeof(printing_selector_json) = 'object'
  ),
  total_supply integer NOT NULL CHECK (total_supply BETWEEN 1 AND 100000),
  claimed_count integer NOT NULL DEFAULT 0 CHECK (claimed_count >= 0 AND claimed_count <= total_supply),
  serial_pad_width smallint NOT NULL DEFAULT 3 CHECK (serial_pad_width BETWEEN 1 AND 6),
  active boolean NOT NULL DEFAULT true,
  description text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX sealed_serial_pool_printing_idx
  ON app.sealed_serial_pool (printing_id)
  WHERE active AND printing_id IS NOT NULL;

CREATE INDEX sealed_serial_pool_set_idx
  ON app.sealed_serial_pool (upper(set_code))
  WHERE active;

ALTER TABLE app.sealed_serial_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_serial_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.sealed_serial_pool
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, pool_key, set_code, product_line, printing_id,
  total_supply, claimed_count, serial_pad_width, active, description
) ON app.sealed_serial_pool TO authenticated;
GRANT SELECT ON app.sealed_serial_pool TO service_role;

CREATE POLICY authenticated_sealed_serial_pool_read
  ON app.sealed_serial_pool
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.sealed_serial_claim (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  pool_id uuid NOT NULL REFERENCES app.sealed_serial_pool(id) ON DELETE RESTRICT,
  serial_index integer NOT NULL CHECK (serial_index >= 1),
  serial_label text NOT NULL CHECK (length(btrim(serial_label)) BETWEEN 1 AND 32),
  printing_id uuid NOT NULL REFERENCES app.printing(id) ON DELETE RESTRICT,
  operation_id uuid NOT NULL REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  pack_open_receipt_id uuid NOT NULL,
  slot_index integer NOT NULL CHECK (slot_index >= 0),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  claimed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (pool_id, serial_index),
  UNIQUE (operation_id, slot_index)
);

CREATE INDEX sealed_serial_claim_operation_idx
  ON app.sealed_serial_claim (operation_id);

CREATE INDEX sealed_serial_claim_account_idx
  ON app.sealed_serial_claim (account_id);

ALTER TABLE app.sealed_serial_claim ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.sealed_serial_claim FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.sealed_serial_claim
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, pool_id, serial_index, serial_label, printing_id,
  operation_id, pack_open_receipt_id, slot_index, account_id, claimed_at
) ON app.sealed_serial_claim TO authenticated;
GRANT SELECT ON app.sealed_serial_claim TO service_role;

CREATE POLICY authenticated_sealed_serial_claim_read
  ON app.sealed_serial_claim
  FOR SELECT TO authenticated
  USING (account_id = (SELECT app.current_account_id()));

-- ---------------------------------------------------------------------------
-- 4. Resolve augmentation pool_spec_json -> sheet entries_json
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.resolve_augmentation_pool_v1(p_pool_spec jsonb)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_mode text := lower(coalesce(p_pool_spec->>'mode', 'explicit'));
  v_entries jsonb := '[]'::jsonb;
  v_set_codes text[];
  v_names text[];
  v_finish text := lower(coalesce(p_pool_spec->>'finish', 'nonfoil'));
  v_default_weight bigint := GREATEST(1, COALESCE((p_pool_spec->>'defaultWeight')::bigint, 1));
  v_weights jsonb := COALESCE(p_pool_spec->'weights', '{}'::jsonb);
BEGIN
  IF v_mode = 'explicit' THEN
    IF jsonb_typeof(p_pool_spec->'entries') <> 'array' THEN
      RETURN '[]'::jsonb;
    END IF;
    SELECT COALESCE(
      jsonb_agg(
        jsonb_build_object(
          'printingId', p.id::text,
          'weight', GREATEST(1, COALESCE((e->>'weight')::bigint, 1))
        )
      ),
      '[]'::jsonb
    )
    INTO v_entries
    FROM jsonb_array_elements(p_pool_spec->'entries') AS e
    JOIN app.printing p ON p.id = (e->>'printingId')::uuid;
    RETURN v_entries;
  END IF;

  IF v_mode IN ('card_names', 'set_cards') THEN
    SELECT ARRAY(
      SELECT upper(btrim(value))
      FROM jsonb_array_elements_text(COALESCE(p_pool_spec->'setCodes', '[]'::jsonb))
      WHERE btrim(value) <> ''
    ) INTO v_set_codes;

    SELECT ARRAY(
      SELECT lower(btrim(value))
      FROM jsonb_array_elements_text(COALESCE(p_pool_spec->'names', '[]'::jsonb))
      WHERE btrim(value) <> ''
    ) INTO v_names;

    IF cardinality(v_names) = 0 THEN
      RETURN '[]'::jsonb;
    END IF;

    -- Pick one canonical printing per requested card name (preferring requested set order & finish).
    WITH candidates AS (
      SELECT DISTINCT ON (lower(cd.name))
        p.id AS printing_id,
        cd.name AS card_name,
        GREATEST(
          1,
          COALESCE(
            (v_weights->>cd.name)::bigint,
            (v_weights->>lower(cd.name))::bigint,
            v_default_weight
          )
        ) AS weight
      FROM app.printing p
      JOIN app.card_definition cd ON cd.id = p.definition_id
      JOIN app.card_set cs ON cs.id = p.set_id
      WHERE lower(cd.name) = ANY(v_names)
        AND (cardinality(v_set_codes) = 0 OR upper(cs.code) = ANY(v_set_codes))
        AND (v_finish = 'any' OR lower(p.finish) = v_finish)
      ORDER BY
        lower(cd.name),
        CASE
          WHEN cardinality(v_set_codes) > 0 THEN array_position(v_set_codes, upper(cs.code))
          ELSE 1
        END ASC NULLS LAST,
        p.id ASC
    )
    SELECT COALESCE(
      jsonb_agg(
        jsonb_build_object('printingId', c.printing_id::text, 'weight', c.weight)
        ORDER BY c.printing_id
      ),
      '[]'::jsonb
    )
    INTO v_entries
    FROM candidates c;

    RETURN v_entries;
  END IF;

  RETURN '[]'::jsonb;
END;
$$;

REVOKE ALL ON FUNCTION app.resolve_augmentation_pool_v1(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 5. Compile active augmentations on top of base_booster_config_json
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.apply_sealed_collation_augmentations(p_sealed_product_id uuid)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_sp app.sealed_product;
  v_config jsonb;
  v_variants jsonb;
  v_rule app.sealed_collation_augmentation;
  v_entries jsonb;
  v_total_weight bigint;
  v_applied integer := 0;
  v_base_total numeric;
  v_new_variants jsonb;
  v_variant jsonb;
  v_vweight numeric;
  v_slots jsonb;
  v_new_slots jsonb;
  v_slot jsonb;
  v_replaced boolean;
  v_injected_slots jsonb;
  v_final_total numeric;
BEGIN
  SELECT * INTO STRICT v_sp
  FROM app.sealed_product
  WHERE id = p_sealed_product_id AND active AND NOT is_container;

  v_config := COALESCE(v_sp.base_booster_config_json, v_sp.booster_config_json);
  IF v_config IS NULL
     OR jsonb_typeof(v_config->'variants') <> 'array'
     OR jsonb_array_length(v_config->'variants') = 0 THEN
    RETURN 0;
  END IF;

  v_variants := v_config->'variants';

  FOR v_rule IN
    SELECT *
    FROM app.sealed_collation_augmentation a
    WHERE a.active
      AND upper(a.set_code) = upper(v_sp.set_code)
      AND (a.product_line IS NULL OR a.product_line = v_sp.product_line)
      AND (a.sku_key IS NULL OR a.sku_key = v_sp.sku_key)
    ORDER BY a.created_at ASC, a.rule_key ASC
  LOOP
    v_entries := app.resolve_augmentation_pool_v1(v_rule.pool_spec_json);
    IF jsonb_typeof(v_entries) <> 'array' OR jsonb_array_length(v_entries) = 0 THEN
      CONTINUE;
    END IF;

    SELECT COALESCE(SUM(GREATEST(1, (e->>'weight')::bigint)), 0)
    INTO v_total_weight
    FROM jsonb_array_elements(v_entries) AS e;

    IF v_total_weight <= 0 THEN
      CONTINUE;
    END IF;

    -- Upsert the augmented sheet into app.sealed_product_sheet.
    INSERT INTO app.sealed_product_sheet (
      sealed_product_id,
      sheet_key,
      entries_json,
      total_weight,
      is_foil,
      finish_kind,
      is_fixed,
      balance_colors,
      allow_duplicates,
      reveal_chapter
    ) VALUES (
      v_sp.id,
      btrim(v_rule.sheet_key),
      v_entries,
      v_total_weight,
      v_rule.is_foil,
      v_rule.finish_kind,
      false,
      false,
      v_rule.allow_duplicates,
      v_rule.reveal_chapter
    )
    ON CONFLICT (sealed_product_id, sheet_key) DO UPDATE SET
      entries_json = EXCLUDED.entries_json,
      total_weight = EXCLUDED.total_weight,
      is_foil = EXCLUDED.is_foil,
      finish_kind = EXCLUDED.finish_kind,
      allow_duplicates = EXCLUDED.allow_duplicates,
      reveal_chapter = EXCLUDED.reveal_chapter;

    SELECT COALESCE(SUM(GREATEST(1, (v->>'weight')::numeric)), 0)
    INTO v_base_total
    FROM jsonb_array_elements(v_variants) AS v;

    IF v_base_total <= 0 THEN
      CONTINUE;
    END IF;

    IF v_rule.kind = 'slot_replacement' THEN
      v_new_variants := '[]'::jsonb;
      FOR v_variant IN SELECT value FROM jsonb_array_elements(v_variants) LOOP
        v_vweight := GREATEST(1, COALESCE((v_variant->>'weight')::numeric, 1));
        v_slots := COALESCE(v_variant->'slots', '[]'::jsonb);

        -- Keep original variant scaled by (denom - num).
        v_new_variants := v_new_variants || jsonb_build_array(
          jsonb_build_object(
            'weight', v_vweight * (v_rule.odds_denominator - v_rule.odds_numerator),
            'slots', v_slots
          )
        );

        -- Build replaced variant swapping 1 count of target_sheet_key -> rule.sheet_key.
        v_replaced := false;
        v_new_slots := '[]'::jsonb;
        FOR v_slot IN SELECT value FROM jsonb_array_elements(v_slots) LOOP
          IF NOT v_replaced
             AND (v_slot->>'sheetKey') = v_rule.target_sheet_key
             AND COALESCE((v_slot->>'count')::integer, 0) >= 1 THEN
            v_replaced := true;
            IF (v_slot->>'count')::integer > 1 THEN
              v_new_slots := v_new_slots || jsonb_build_array(
                jsonb_set(v_slot, '{count}', to_jsonb((v_slot->>'count')::integer - 1))
              );
            END IF;
            v_new_slots := v_new_slots || jsonb_build_array(
              jsonb_build_object(
                'sheetKey', btrim(v_rule.sheet_key),
                'count', 1,
                'chapter', v_rule.reveal_chapter
              )
            );
          ELSE
            v_new_slots := v_new_slots || jsonb_build_array(v_slot);
          END IF;
        END LOOP;

        IF v_replaced THEN
          v_new_variants := v_new_variants || jsonb_build_array(
            jsonb_build_object(
              'weight', v_vweight * v_rule.odds_numerator,
              'slots', v_new_slots
            )
          );
        ELSE
          -- Target slot absent in this variant: give its probability mass back to the original.
          v_new_variants := jsonb_set(
            v_new_variants,
            ARRAY[(jsonb_array_length(v_new_variants) - 1)::text, 'weight'],
            to_jsonb(v_vweight * v_rule.odds_denominator)
          );
        END IF;
      END LOOP;
      v_variants := v_new_variants;
      v_applied := v_applied + 1;

    ELSIF v_rule.kind = 'variant_injection' THEN
      IF v_rule.slots_json IS NOT NULL AND jsonb_array_length(v_rule.slots_json) > 0 THEN
        v_injected_slots := v_rule.slots_json;
      ELSE
        v_injected_slots := jsonb_build_array(
          jsonb_build_object(
            'sheetKey', btrim(v_rule.sheet_key),
            'count', COALESCE(v_rule.variant_card_count, jsonb_array_length(v_entries)),
            'chapter', v_rule.reveal_chapter
          )
        );
      END IF;

      v_new_variants := '[]'::jsonb;
      FOR v_variant IN SELECT value FROM jsonb_array_elements(v_variants) LOOP
        v_vweight := GREATEST(1, COALESCE((v_variant->>'weight')::numeric, 1));
        v_new_variants := v_new_variants || jsonb_build_array(
          jsonb_build_object(
            'weight', v_vweight * (v_rule.odds_denominator - v_rule.odds_numerator),
            'slots', COALESCE(v_variant->'slots', '[]'::jsonb)
          )
        );
      END LOOP;

      v_new_variants := v_new_variants || jsonb_build_array(
        jsonb_build_object(
          'weight', v_base_total * v_rule.odds_numerator,
          'slots', v_injected_slots
        )
      );

      v_variants := v_new_variants;
      v_applied := v_applied + 1;
    END IF;
  END LOOP;

  SELECT COALESCE(SUM(GREATEST(1, (v->>'weight')::numeric)), 1)
  INTO v_final_total
  FROM jsonb_array_elements(v_variants) AS v;

  UPDATE app.sealed_product
  SET booster_config_json = jsonb_set(
        jsonb_set(v_config, '{variants}', v_variants, true),
        '{totalWeight}',
        to_jsonb(v_final_total),
        true
      )
  WHERE id = v_sp.id;

  RETURN v_applied;
END;
$$;

REVOKE ALL ON FUNCTION app.apply_sealed_collation_augmentations(uuid)
  FROM PUBLIC, anon, authenticated, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.apply_sealed_collation_augmentations(uuid)
  TO service_role;

-- Update upsert_sealed_product_collation to save base_booster_config_json and
-- automatically apply any active augmentation rules after every MTGJSON sync.
CREATE OR REPLACE FUNCTION app.upsert_sealed_product_collation(p_payload jsonb)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_sp_id uuid;
  v_set_code text;
  v_config jsonb;
  v_sheet jsonb;
  v_sheets_upserted integer := 0;
BEGIN
  IF jsonb_typeof(p_payload) IS DISTINCT FROM 'object' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'collation payload object required';
  END IF;

  v_sp_id := (p_payload->>'sealedProductId')::uuid;
  v_config := p_payload->'boosterConfig';

  IF v_sp_id IS NULL OR jsonb_typeof(v_config) IS DISTINCT FROM 'object'
     OR jsonb_typeof(p_payload->'sheets') IS DISTINCT FROM 'array'
     OR jsonb_array_length(p_payload->'sheets') = 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid sealed product collation payload';
  END IF;

  SELECT upper(set_code) INTO STRICT v_set_code
  FROM app.sealed_product
  WHERE id = v_sp_id AND active AND NOT is_container;

  FOR v_sheet IN SELECT value FROM jsonb_array_elements(p_payload->'sheets') LOOP
    INSERT INTO app.sealed_product_sheet (
      sealed_product_id,
      sheet_key,
      entries_json,
      total_weight,
      is_foil,
      finish_kind,
      is_fixed,
      balance_colors,
      allow_duplicates,
      reveal_chapter
    ) VALUES (
      v_sp_id,
      btrim(v_sheet->>'sheetKey'),
      v_sheet->'entries',
      GREATEST(1, (v_sheet->>'totalWeight')::bigint),
      COALESCE((v_sheet->>'isFoil')::boolean, false),
      COALESCE(v_sheet->>'finishKind', 'nonfoil'),
      COALESCE((v_sheet->>'isFixed')::boolean, false),
      COALESCE((v_sheet->>'balanceColors')::boolean, false),
      COALESCE((v_sheet->>'allowDuplicates')::boolean, false),
      GREATEST(0, COALESCE((v_sheet->>'revealChapter')::smallint, 0))
    )
    ON CONFLICT (sealed_product_id, sheet_key) DO UPDATE SET
      entries_json = EXCLUDED.entries_json,
      total_weight = EXCLUDED.total_weight,
      is_foil = EXCLUDED.is_foil,
      finish_kind = EXCLUDED.finish_kind,
      is_fixed = EXCLUDED.is_fixed,
      balance_colors = EXCLUDED.balance_colors,
      allow_duplicates = EXCLUDED.allow_duplicates,
      reveal_chapter = EXCLUDED.reveal_chapter;
    v_sheets_upserted := v_sheets_upserted + 1;
  END LOOP;

  UPDATE app.sealed_product
  SET base_booster_config_json = v_config,
      booster_config_json = v_config
  WHERE id = v_sp_id;

  -- Compile any active collation augmentation rules on top of the MTGJSON base.
  PERFORM app.apply_sealed_collation_augmentations(v_sp_id);

  -- Link any matching booster_product row that is not yet linked to a sealed_product.
  UPDATE app.booster_product bp
  SET sealed_product_id = v_sp_id
  FROM app.card_set cs, app.sealed_product sp
  WHERE bp.set_id = cs.id
    AND sp.id = v_sp_id
    AND bp.sealed_product_id IS NULL
    AND upper(cs.code) = v_set_code
    AND sp.sku_key NOT LIKE '%promo%'
    AND sp.sku_key NOT LIKE '%sample%'
    AND sp.sku_key NOT LIKE '%value%'
    AND sp.sku_key NOT LIKE '%nightmare%'
    AND (
      (lower(bp.name) LIKE '%play booster%' AND sp.product_line = 'play_booster')
      OR (lower(bp.name) LIKE '%collector booster%' AND sp.product_line = 'collector_booster')
      OR (lower(bp.name) LIKE '%set booster%' AND sp.product_line = 'set_booster')
      OR (lower(bp.name) LIKE '%draft booster%' AND sp.product_line = 'draft_booster')
      OR (lower(bp.name) LIKE '%booster pack%' AND sp.product_line IN ('draft_booster', 'play_booster'))
    );

  UPDATE app.automated_release_schedule
  SET has_verified_collation_sheets = true,
      updated_at = clock_timestamp()
  WHERE set_code = v_set_code;

  RETURN v_sheets_upserted;
END;
$$;

-- ---------------------------------------------------------------------------
-- 6. Atomic serial claiming inside open_pack + verification in validate_pack_open
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.claim_sealed_serials_v1(
  p_sealed_product_id uuid,
  p_operation_id uuid,
  p_receipt_id uuid,
  p_actor uuid,
  p_seed bytea,
  p_drawn jsonb
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_sp app.sealed_product;
  v_packs jsonb := p_drawn->'revealTree'->'packs';
  v_pack jsonb;
  v_cards jsonb;
  v_new_cards jsonb := '[]'::jsonb;
  v_card jsonb;
  v_slot_idx integer := 0;
  v_printing_id uuid;
  v_pool app.sealed_serial_pool;
  v_remaining integer;
  v_draw_res record;
  v_counter bigint := 1000000;
  v_pick_offset integer;
  v_serial_index integer;
  v_serial_label text;
  v_changed boolean := false;
  v_counts jsonb := '{}'::jsonb;
  v_contents jsonb := '[]'::jsonb;
  v_k text;
BEGIN
  IF v_packs IS NULL OR jsonb_array_length(v_packs) <> 1 THEN
    RETURN p_drawn;
  END IF;

  SELECT * INTO STRICT v_sp
  FROM app.sealed_product
  WHERE id = p_sealed_product_id;

  v_pack := v_packs->0;
  v_cards := COALESCE(v_pack->'cards', '[]'::jsonb);

  FOR v_card IN SELECT value FROM jsonb_array_elements(v_cards) LOOP
    v_printing_id := (v_card->>'printingId')::uuid;

    -- Lock any matching active serial pool for this printing & set/product_line.
    SELECT * INTO v_pool
    FROM app.sealed_serial_pool sp
    WHERE sp.active
      AND sp.printing_id = v_printing_id
      AND upper(sp.set_code) = upper(v_sp.set_code)
      AND (sp.product_line IS NULL OR sp.product_line = v_sp.product_line)
    ORDER BY sp.created_at ASC
    LIMIT 1
    FOR UPDATE;

    IF FOUND THEN
      v_remaining := v_pool.total_supply - v_pool.claimed_count;
      IF v_remaining > 0 THEN
        SELECT s.sample, s.next_counter INTO v_draw_res
        FROM app.pack_sample_v1(p_seed, v_counter, v_remaining::numeric) s;
        v_pick_offset := v_draw_res.sample::integer;
        v_counter := v_draw_res.next_counter;

        SELECT gs.n INTO STRICT v_serial_index
        FROM generate_series(1, v_pool.total_supply) AS gs(n)
        WHERE NOT EXISTS (
          SELECT 1
          FROM app.sealed_serial_claim c
          WHERE c.pool_id = v_pool.id AND c.serial_index = gs.n
        )
        ORDER BY gs.n ASC
        OFFSET v_pick_offset
        LIMIT 1;

        v_serial_label := lpad(v_serial_index::text, v_pool.serial_pad_width, '0')
          || ' / '
          || lpad(v_pool.total_supply::text, v_pool.serial_pad_width, '0');

        INSERT INTO app.sealed_serial_claim (
          pool_id,
          serial_index,
          serial_label,
          printing_id,
          operation_id,
          pack_open_receipt_id,
          slot_index,
          account_id
        ) VALUES (
          v_pool.id,
          v_serial_index,
          v_serial_label,
          v_printing_id,
          p_operation_id,
          p_receipt_id,
          v_slot_idx,
          p_actor
        );

        UPDATE app.sealed_serial_pool
        SET claimed_count = claimed_count + 1,
            updated_at = clock_timestamp()
        WHERE id = v_pool.id;

        v_card := jsonb_set(v_card, '{serialNumber}', to_jsonb(v_serial_label), true);
        v_changed := true;
      ELSIF v_pool.fallback_printing_id IS NOT NULL THEN
        -- Finite serial pool exhausted: substitute configured fallback printing.
        v_printing_id := v_pool.fallback_printing_id;
        v_card := jsonb_set(v_card, '{printingId}', to_jsonb(v_printing_id::text), true);
        v_changed := true;
      END IF;
    END IF;

    v_new_cards := v_new_cards || jsonb_build_array(v_card);
    v_counts := jsonb_set(
      v_counts,
      ARRAY[v_printing_id::text],
      to_jsonb(COALESCE((v_counts->>v_printing_id::text)::integer, 0) + 1),
      true
    );
    v_slot_idx := v_slot_idx + 1;
  END LOOP;

  IF NOT v_changed THEN
    RETURN p_drawn;
  END IF;

  FOR v_k IN SELECT key FROM jsonb_each(v_counts) ORDER BY key LOOP
    v_contents := v_contents || jsonb_build_array(
      jsonb_build_object('printingId', v_k, 'quantity', (v_counts->>v_k))
    );
  END LOOP;

  RETURN jsonb_build_object(
    'contents', v_contents,
    'revealTree', jsonb_build_object(
      'packs', jsonb_build_array(
        jsonb_set(v_pack, '{cards}', v_new_cards, true)
      )
    )
  );
END;
$$;

REVOKE ALL ON FUNCTION app.claim_sealed_serials_v1(uuid, uuid, uuid, uuid, bytea, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Wire atomic serial claiming into app.open_pack (after ledger_operation exists so FK holds).
CREATE OR REPLACE FUNCTION app.open_pack(p_actor uuid, p_inventory uuid, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  command app.command_receipt;
  recipe app.booster_recipe;
  pack app.inventory_asset;
  owner uuid;
  seed bytea;
  contents jsonb;
  reveal_tree jsonb := NULL;
  collation_sp_id uuid := NULL;
  drawn jsonb;
  line jsonb;
  card uuid;
  ids uuid[];
  inventory uuid;
  available numeric;
  operation uuid := gen_random_uuid();
  opened uuid := gen_random_uuid();
  result jsonb;
  is_container_sku boolean := false;
BEGIN
  IF p_inventory IS NULL OR p_inventory = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'pack inventory identity required';
  END IF;

  -- Route container SKUs (Booster Boxes, Bundles / Fat Packs, Prerelease Packs) to container unpacking.
  SELECT EXISTS(
    SELECT 1
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    JOIN app.booster_recipe r ON r.id = d.recipe_id
    JOIN app.booster_product bp ON bp.id = r.product_id
    JOIN app.sealed_product sp ON sp.active AND sp.is_container
      AND (sp.sku_key = bp.external_product_ref OR (sp.set_id = bp.set_id AND lower(sp.title) = lower(bp.name)))
    WHERE i.id = p_inventory AND d.kind = 'pack'
  ) INTO is_container_sku;

  IF is_container_sku THEN
    RETURN app.unpack_sealed_container(p_actor, p_inventory, p_request);
  END IF;

  command := app.begin_account_command(
    p_actor,
    p_request,
    'pack_open',
    p_inventory::text,
    jsonb_build_object('inventoryAssetId', p_inventory)
  );
  IF command.state <> 'pending' THEN RETURN command.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT i.* INTO pack
  FROM app.inventory_asset i
  JOIN app.asset_owner a ON a.id = i.owner_id
  JOIN app.asset_definition d ON d.id = i.asset_definition_id
  WHERE i.id = p_inventory
    AND a.account_id = p_actor
    AND a.state = 'active'
    AND d.kind = 'pack';
  IF NOT FOUND THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'owned pack unavailable'));
  END IF;
  owner := pack.owner_id;
  PERFORM app.lock_valuation_catalogue(false);

  SELECT r.* INTO STRICT recipe
  FROM app.booster_recipe r
  JOIN app.asset_definition d ON d.recipe_id = r.id
  WHERE d.id = pack.asset_definition_id
  FOR SHARE OF r;

  IF recipe.opening_plan IS NULL THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'opening recipe not qualified'));
  END IF;

  SELECT a.available INTO available
  FROM app.asset_availability a
  WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RETURN app.finish_account_command(command.id, false, jsonb_build_object('pack', 'no unheld pack available'));
  END IF;

  -- Resolve per-set, per-product MTGJSON sealed_product collation if populated.
  SELECT sp.id INTO collation_sp_id
  FROM app.booster_product bp
  JOIN app.sealed_product sp ON sp.id = bp.sealed_product_id
  WHERE bp.id = recipe.product_id
    AND sp.active
    AND NOT sp.is_container
    AND sp.booster_config_json IS NOT NULL
    AND EXISTS (
      SELECT 1 FROM app.sealed_product_sheet s WHERE s.sealed_product_id = sp.id
    )
  LIMIT 1;

  INSERT INTO app.ledger_operation(id, kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES(operation, 'pack_open', command.id::text, 'pack_open', p_actor, clock_timestamp(), 'pending');
  UPDATE app.command_receipt SET operation_id = operation WHERE id = command.id;

  seed := app.new_pack_seed_v1();
  IF collation_sp_id IS NOT NULL THEN
    drawn := app.draw_sealed_product_v1(collation_sp_id, seed);
    drawn := app.claim_sealed_serials_v1(collation_sp_id, operation, opened, p_actor, seed, drawn);
    contents := drawn->'contents';
    reveal_tree := drawn->'revealTree';
  ELSE
    contents := app.draw_booster_recipe_v1(recipe.id, seed);
  END IF;

  ids := ARRAY[p_inventory];
  FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
    INSERT INTO app.asset_definition(kind, printing_id)
    VALUES('card', (line->>'printingId')::uuid)
    ON CONFLICT(printing_id) DO NOTHING;
    SELECT id INTO STRICT card
    FROM app.asset_definition
    WHERE kind = 'card' AND printing_id = (line->>'printingId')::uuid;
    inventory := app.ensure_inventory(owner, card);
    ids := array_append(ids, inventory);
  END LOOP;

  PERFORM id FROM app.inventory_asset WHERE id = ANY(ids) ORDER BY id FOR NO KEY UPDATE;

  SELECT a.available INTO available
  FROM app.asset_availability a
  WHERE a.inventory_asset_id = p_inventory;
  IF available < 1 THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'no unheld pack available';
  END IF;

  IF collation_sp_id IS NOT NULL THEN
    result := jsonb_build_object(
      'version', 'pack-result-sealed-collation-v2',
      'seed', encode(seed, 'hex'),
      'sealedProductId', collation_sp_id,
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents,
      'revealTree', reveal_tree
    );
  ELSE
    result := jsonb_build_object(
      'version', 'pack-result-sha256-counter512-v1',
      'seed', encode(seed, 'hex'),
      'planHash', recipe.opening_plan_hash,
      'recipeQualification', recipe.qualification_ref,
      'contents', contents
    );
  END IF;

  INSERT INTO app.pack_open_receipt(id, inventory_asset_id, recipe_id, operation_id, result_ref)
  VALUES(opened, p_inventory, recipe.id, operation, result::text);

  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES(operation, p_inventory, 'debit', 1, 'pack_open', opened::text);

  FOR line IN SELECT value FROM jsonb_array_elements(contents) LOOP
    SELECT i.id INTO STRICT inventory
    FROM app.inventory_asset i
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE i.owner_id = owner AND d.printing_id = (line->>'printingId')::uuid AND d.kind = 'card';
    INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
    VALUES(operation, inventory, 'credit', (line->>'quantity')::numeric, 'pack_open', opened::text);
  END LOOP;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
  RETURN app.finish_account_command(command.id, true, jsonb_build_object('resourceId', opened));
END $function$;

-- Upgrade app.validate_pack_open to overlay verified serial claims on deterministic replay.
CREATE OR REPLACE FUNCTION app.validate_pack_open(p_operation uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  opened app.pack_open_receipt;
  recipe app.booster_recipe;
  result jsonb;
  expected jsonb;
  expected_draw jsonb;
  expected_tree jsonb;
  expected_cards jsonb;
  claim record;
  v_slot_idx integer;
  v_slot_card jsonb;
  v_result_cards jsonb;
  v_fallback_id uuid;
  v_rebuilt_counts jsonb;
  v_rebuilt_contents jsonb;
  v_k text;
  v_any_fallback boolean := false;
  owner uuid;
  actor uuid;
  wanted jsonb;
  actual jsonb;
BEGIN
  SELECT * INTO STRICT opened FROM app.pack_open_receipt WHERE operation_id = p_operation;
  SELECT * INTO STRICT recipe FROM app.booster_recipe WHERE id = opened.recipe_id;
  SELECT i.owner_id, a.account_id INTO STRICT owner, actor
  FROM app.inventory_asset i
  JOIN app.asset_owner a ON a.id = i.owner_id
  WHERE i.id = opened.inventory_asset_id;

  result := opened.result_ref::jsonb;
  IF jsonb_typeof(result) IS DISTINCT FROM 'object'
    OR jsonb_typeof(result->'seed') IS DISTINCT FROM 'string'
    OR NOT coalesce(result->>'seed' ~ '^[0-9a-f]{64}$', false)
    OR result->>'planHash' IS DISTINCT FROM recipe.opening_plan_hash
    OR result->>'recipeQualification' IS DISTINCT FROM recipe.qualification_ref THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
  END IF;

  IF result->>'version' = 'pack-result-sealed-collation-v2' THEN
    IF result - ARRAY['version','seed','sealedProductId','planHash','recipeQualification','contents','revealTree'] <> '{}'::jsonb
      OR jsonb_typeof(result->'sealedProductId') IS DISTINCT FROM 'string' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected_draw := app.draw_sealed_product_v1(
      (result->>'sealedProductId')::uuid,
      decode(result->>'seed', 'hex')
    );
    expected_tree := expected_draw->'revealTree';
    expected_cards := expected_tree->'packs'->0->'cards';

    -- Overlay any recorded serial claims for this operation onto the deterministic draw.
    FOR claim IN
      SELECT c.slot_index, c.printing_id, c.serial_label, c.account_id, c.pack_open_receipt_id
      FROM app.sealed_serial_claim c
      WHERE c.operation_id = p_operation
      ORDER BY c.slot_index ASC
    LOOP
      IF claim.account_id <> actor
         OR claim.pack_open_receipt_id <> opened.id
         OR claim.slot_index < 0
         OR claim.slot_index >= jsonb_array_length(expected_cards)
         OR (expected_cards->claim.slot_index->>'printingId')::uuid <> claim.printing_id THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack serial claim does not match deterministic draw';
      END IF;
      expected_cards := jsonb_set(
        expected_cards,
        ARRAY[claim.slot_index::text, 'serialNumber'],
        to_jsonb(claim.serial_label),
        true
      );
    END LOOP;

    expected_tree := jsonb_set(expected_tree, '{packs,0,cards}', expected_cards, true);

    -- Handle exhausted serial pools that substituted fallback_printing_id cleanly.
    v_result_cards := result->'revealTree'->'packs'->0->'cards';
    IF jsonb_typeof(v_result_cards) = 'array'
       AND jsonb_array_length(v_result_cards) = jsonb_array_length(expected_cards) THEN
      FOR v_slot_idx IN 0..(jsonb_array_length(expected_cards) - 1) LOOP
        v_slot_card := expected_cards->v_slot_idx;
        IF (v_slot_card->>'printingId') IS DISTINCT FROM (v_result_cards->v_slot_idx->>'printingId') THEN
          SELECT sp.fallback_printing_id INTO v_fallback_id
          FROM app.sealed_serial_pool sp
          JOIN app.sealed_product prod ON prod.id = (result->>'sealedProductId')::uuid
          WHERE sp.active
            AND sp.printing_id = (v_slot_card->>'printingId')::uuid
            AND upper(sp.set_code) = upper(prod.set_code)
            AND (sp.product_line IS NULL OR sp.product_line = prod.product_line)
            AND sp.claimed_count >= sp.total_supply
            AND sp.fallback_printing_id IS NOT NULL
          LIMIT 1;

          IF v_fallback_id IS NOT NULL
             AND v_fallback_id::text = (v_result_cards->v_slot_idx->>'printingId') THEN
            expected_cards := jsonb_set(
              expected_cards,
              ARRAY[v_slot_idx::text, 'printingId'],
              to_jsonb(v_fallback_id::text),
              true
            );
            v_any_fallback := true;
          END IF;
        END IF;
      END LOOP;
    END IF;

    IF v_any_fallback THEN
      expected_tree := jsonb_set(expected_tree, '{packs,0,cards}', expected_cards, true);
      v_rebuilt_counts := '{}'::jsonb;
      v_rebuilt_contents := '[]'::jsonb;
      FOR v_slot_card IN SELECT value FROM jsonb_array_elements(expected_cards) LOOP
        v_rebuilt_counts := jsonb_set(
          v_rebuilt_counts,
          ARRAY[v_slot_card->>'printingId'],
          to_jsonb(COALESCE((v_rebuilt_counts->>(v_slot_card->>'printingId'))::integer, 0) + 1),
          true
        );
      END LOOP;
      FOR v_k IN SELECT key FROM jsonb_each(v_rebuilt_counts) ORDER BY key LOOP
        v_rebuilt_contents := v_rebuilt_contents || jsonb_build_array(
          jsonb_build_object('printingId', v_k, 'quantity', (v_rebuilt_counts->>v_k))
        );
      END LOOP;
      expected := v_rebuilt_contents;
    ELSE
      expected := expected_draw->'contents';
    END IF;

    IF result->'contents' IS DISTINCT FROM expected
      OR result->'revealTree' IS DISTINCT FROM expected_tree THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result differs from deterministic sealed collation draw';
    END IF;
  ELSIF result->>'version' = 'pack-result-sha256-counter512-v1' THEN
    IF result - ARRAY['version','seed','planHash','recipeQualification','contents'] <> '{}'::jsonb THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
    END IF;
    expected := app.draw_booster_recipe_v1(opened.recipe_id, decode(result->>'seed', 'hex'));
    IF result->'contents' IS DISTINCT FROM expected THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result requires its exact accepted operation';
    END IF;
  ELSE
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result codec or qualification is inconsistent';
  END IF;

  IF NOT EXISTS(
    SELECT 1 FROM app.ledger_operation o
    JOIN app.command_receipt c ON c.id::text = o.source_ref
    WHERE o.id = p_operation
      AND o.kind = 'pack_open'
      AND o.source_scope = 'pack_open'
      AND o.state = 'committed'
      AND o.actor_account_id = actor
      AND c.account_id = actor
      AND c.scope = 'pack_open'
      AND c.state = 'accepted'
      AND c.operation_id = o.id
      AND c.target_ref = opened.inventory_asset_id::text
      AND c.response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', opened.id))
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack result requires its exact accepted operation';
  END IF;

  SELECT jsonb_object_agg(value->>'printingId', value->>'quantity') INTO wanted
  FROM jsonb_array_elements(expected);

  SELECT coalesce(jsonb_object_agg(p.printing_id::text, p.quantity::text), '{}') INTO actual
  FROM (
    SELECT d.printing_id, sum(l.quantity) AS quantity
    FROM app.ledger_posting l
    JOIN app.inventory_asset i ON i.id = l.inventory_asset_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    WHERE l.operation_id = p_operation AND l.direction = 'credit' AND d.kind = 'card'
    GROUP BY d.printing_id
  ) p;

  IF wanted IS DISTINCT FROM actual
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation) <> jsonb_array_length(expected) + 1
    OR (SELECT count(*) FROM app.ledger_posting WHERE operation_id = p_operation AND direction = 'debit' AND inventory_asset_id = opened.inventory_asset_id AND quantity = 1) <> 1
    OR EXISTS(
      SELECT 1 FROM app.ledger_posting p
      JOIN app.inventory_asset i ON i.id = p.inventory_asset_id
      JOIN app.asset_definition d ON d.id = i.asset_definition_id
      WHERE p.operation_id = p_operation AND (
        i.owner_id <> owner
        OR p.source_kind <> 'pack_open'
        OR p.source_ref <> opened.id::text
        OR NOT (
          (p.direction = 'debit' AND i.id = opened.inventory_asset_id AND p.quantity = 1)
          OR (p.direction = 'credit' AND d.kind = 'card')
        )
      )
    ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'pack postings differ from one consumed pack and committed contents';
  END IF;
END $function$;

-- ---------------------------------------------------------------------------
-- 7. Seed initial real-life historical collation augmentations & serial pools
-- ---------------------------------------------------------------------------

-- (a) Zendikar (ZEN) Priceless Treasures: ~1 in 144 standard 15-card boosters replaces
-- the Basic Land slot with an authentic vintage card (Power Nine, Dual Lands, classic staples).
INSERT INTO app.sealed_collation_augmentation (
  rule_key, set_code, product_line, sku_key, kind,
  odds_numerator, odds_denominator,
  target_sheet_key, sheet_key,
  finish_kind, is_foil, allow_duplicates, reveal_chapter,
  pool_spec_json, metadata_json, description
) VALUES (
  'zen_priceless_treasures',
  'ZEN',
  'draft_booster',
  'zen-zendikar-booster-pack',
  'slot_replacement',
  1,
  144,
  'basic',
  'priceless_treasure',
  'nonfoil',
  false,
  false,
  4,
  jsonb_build_object(
    'mode', 'card_names',
    'setCodes', jsonb_build_array('LEA', 'LEB', '2ED', 'ARN', 'ATQ', 'LEG', '3ED', 'DRK', 'ALL'),
    'finish', 'nonfoil',
    'defaultWeight', 4,
    'weights', jsonb_build_object(
      'Black Lotus', 1,
      'Ancestral Recall', 1,
      'Time Walk', 1,
      'Timetwister', 1,
      'Mox Pearl', 1,
      'Mox Sapphire', 1,
      'Mox Jet', 1,
      'Mox Ruby', 1,
      'Mox Emerald', 1,
      'Underground Sea', 3,
      'Volcanic Island', 3,
      'Tropical Island', 3,
      'Tundra', 3,
      'Bayou', 3,
      'Savannah', 3,
      'Scrubland', 3,
      'Badlands', 3,
      'Taiga', 3,
      'Plateau', 3,
      'Library of Alexandria', 2,
      'Bazaar of Baghdad', 2,
      'Mishra''s Workshop', 2,
      'The Tabernacle at Pendrell Vale', 2,
      'Moat', 2,
      'Mana Drain', 2,
      'Candelabra of Tawnos', 2
    ),
    'names', jsonb_build_array(
      'Black Lotus', 'Ancestral Recall', 'Time Walk', 'Timetwister',
      'Mox Pearl', 'Mox Sapphire', 'Mox Jet', 'Mox Ruby', 'Mox Emerald',
      'Underground Sea', 'Volcanic Island', 'Tropical Island', 'Tundra', 'Bayou',
      'Savannah', 'Scrubland', 'Badlands', 'Taiga', 'Plateau',
      'Library of Alexandria', 'Bazaar of Baghdad', 'Mishra''s Workshop',
      'The Tabernacle at Pendrell Vale', 'Moat', 'Mana Drain', 'Candelabra of Tawnos',
      'Demonic Tutor', 'Sol Ring', 'Wheel of Fortune', 'Force of Will',
      'Swords to Plowshares', 'Lightning Bolt', 'Dark Ritual', 'Counterspell',
      'Birds of Paradise', 'Wrath of God', 'Shivan Dragon', 'Serra Angel'
    )
  ),
  jsonb_build_object('rotated180', true, 'label', 'Priceless Treasure'),
  'Original Zendikar first-print-run Priceless Treasures replacing the basic land slot (~1:144 packs).'
)
ON CONFLICT (rule_key) DO NOTHING;

-- (b) The Lord of the Rings (LTR) The One Ring 001 / 001 finite serial pool.
-- Note: Journey into Nyx (JOU) Theros God Packs are already modeled natively in MTGJSON v5
-- (`therosGods` variant) and resolve all 15 THS/BNG/JOU gods via cross-set sync; `variant_injection`
-- remains ready in `app.sealed_collation_augmentation` for any set whose God Pack MTGJSON omits.
-- Resolves printing_id dynamically if present in app.printing; stays ready otherwise.
INSERT INTO app.sealed_serial_pool (
  pool_key,
  set_code,
  product_line,
  printing_id,
  printing_selector_json,
  total_supply,
  serial_pad_width,
  description
)
SELECT
  'ltr_the_one_ring_001',
  'LTR',
  'collector_booster',
  (
    SELECT p.id
    FROM app.printing p
    JOIN app.card_definition cd ON cd.id = p.definition_id
    JOIN app.card_set cs ON cs.id = p.set_id
    WHERE upper(cs.code) = 'LTR'
      AND lower(cd.name) = 'the one ring'
      AND lower(p.finish) <> 'nonfoil'
    ORDER BY p.id ASC
    LIMIT 1
  ),
  jsonb_build_object('setCode', 'LTR', 'cardName', 'The One Ring', 'finish', 'foil'),
  1,
  3,
  'The One Ring (001 / 001) globally unique serialized pull in LTR Collector Boosters.'
WHERE NOT EXISTS (
  SELECT 1 FROM app.sealed_serial_pool WHERE pool_key = 'ltr_the_one_ring_001'
);

-- Re-apply augmentations to any already-collated sealed products matching active rules.
DO $$
DECLARE
  v_sp_id uuid;
BEGIN
  FOR v_sp_id IN
    SELECT DISTINCT sp.id
    FROM app.sealed_product sp
    JOIN app.sealed_collation_augmentation a
      ON a.active AND upper(a.set_code) = upper(sp.set_code)
    WHERE sp.active
      AND NOT sp.is_container
      AND sp.booster_config_json IS NOT NULL
  LOOP
    PERFORM app.apply_sealed_collation_augmentations(v_sp_id);
  END LOOP;
END $$;

COMMIT;
