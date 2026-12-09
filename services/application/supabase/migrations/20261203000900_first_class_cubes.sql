-- Phase 2: First-Class Cube System (`app.cube`, `app.cube_revision`,
-- `app.cube_entry`, `app.cube_custom_entry`) + Showcase Card + Optional Tags +
-- Random / Tagged-Slot Collation + Commander Cube + Adept+ Custom Cards in Open Play.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Core Cube Tables (mirroring `app.deck` + `app.deck_revision` + entries)
-- ---------------------------------------------------------------------------
CREATE TABLE app.cube (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  mode text NOT NULL CHECK (mode IN ('open', 'collection')),
  name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 128),
  description text CHECK (description IS NULL OR length(description) <= 2000),
  face_definition_id uuid REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  face_custom_card_revision_id uuid REFERENCES app.custom_card_revision(id) ON DELETE RESTRICT,
  current_revision_id uuid,
  default_draft_method text NOT NULL DEFAULT 'booster_draft'
    CHECK (default_draft_method IN ('booster_draft', 'sealed')),
  default_pack_count smallint NOT NULL DEFAULT 3
    CHECK (default_pack_count BETWEEN 1 AND 12),
  default_pack_size smallint NOT NULL DEFAULT 15
    CHECK (default_pack_size BETWEEN 5 AND 30),
  default_picks_per_pass smallint NOT NULL DEFAULT 1
    CHECK (default_picks_per_pass BETWEEN 1 AND 4),
  default_burns_per_pass smallint NOT NULL DEFAULT 0
    CHECK (default_burns_per_pass BETWEEN 0 AND 4),
  collation_mode text NOT NULL DEFAULT 'random'
    CHECK (collation_mode IN ('random', 'tagged_slots')),
  collation_slots jsonb CHECK (collation_slots IS NULL OR jsonb_typeof(collation_slots) = 'array'),
  is_commander_cube boolean NOT NULL DEFAULT false,
  min_deck_size smallint NOT NULL DEFAULT 40
    CHECK (min_deck_size BETWEEN 30 AND 100),
  starting_life smallint NOT NULL DEFAULT 20
    CHECK (starting_life BETWEEN 10 AND 60),
  unlimited_basic_lands boolean NOT NULL DEFAULT true,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  archived_at timestamptz,
  CHECK (NOT (face_definition_id IS NOT NULL AND face_custom_card_revision_id IS NOT NULL)),
  CHECK (mode = 'open' OR face_custom_card_revision_id IS NULL),
  CHECK (default_picks_per_pass + default_burns_per_pass <= default_pack_size)
);

CREATE INDEX cube_account_active_idx
  ON app.cube (account_id, updated_at DESC)
  WHERE archived_at IS NULL;

CREATE TABLE app.cube_revision (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  cube_id uuid NOT NULL REFERENCES app.cube(id) ON DELETE RESTRICT,
  revision_number integer NOT NULL CHECK (revision_number >= 1),
  card_count integer NOT NULL DEFAULT 0 CHECK (card_count >= 0),
  has_custom_cards boolean NOT NULL DEFAULT false,
  list_sha256 text NOT NULL CHECK (list_sha256 ~ '^sha256:[0-9a-f]{64}$'),
  rules_snapshot jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(rules_snapshot) = 'object'),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  sealed_at timestamptz,
  UNIQUE (cube_id, revision_number)
);

ALTER TABLE app.cube
  ADD CONSTRAINT cube_current_revision_fkey
  FOREIGN KEY (current_revision_id) REFERENCES app.cube_revision(id) ON DELETE RESTRICT;

CREATE TABLE app.cube_entry (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  revision_id uuid NOT NULL REFERENCES app.cube_revision(id) ON DELETE RESTRICT,
  definition_id uuid NOT NULL REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  quantity smallint NOT NULL DEFAULT 1 CHECK (quantity BETWEEN 1 AND 99),
  tags text[] NOT NULL DEFAULT ARRAY[]::text[],
  UNIQUE NULLS NOT DISTINCT (revision_id, definition_id, printing_id)
);

CREATE INDEX cube_entry_revision_idx ON app.cube_entry (revision_id);

CREATE TABLE app.cube_custom_entry (
  revision_id uuid NOT NULL REFERENCES app.cube_revision(id) ON DELETE RESTRICT,
  custom_card_revision_id uuid NOT NULL REFERENCES app.custom_card_revision(id) ON DELETE RESTRICT,
  quantity smallint NOT NULL DEFAULT 1 CHECK (quantity BETWEEN 1 AND 99),
  tags text[] NOT NULL DEFAULT ARRAY[]::text[],
  PRIMARY KEY (revision_id, custom_card_revision_id)
);

-- ---------------------------------------------------------------------------
-- 2. Strict RLS, History Immutability, & Ownership Guards
-- ---------------------------------------------------------------------------
ALTER TABLE app.cube ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.cube FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.cube FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.cube TO authenticated, service_role;
CREATE POLICY own_cube_read ON app.cube
  FOR SELECT TO authenticated
  USING (account_id = (SELECT app.current_account_id()));

ALTER TABLE app.cube_revision ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.cube_revision FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.cube_revision FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.cube_revision TO authenticated, service_role;
CREATE POLICY own_cube_revision_read ON app.cube_revision
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.cube c
    WHERE c.id = cube_revision.cube_id
      AND c.account_id = (SELECT app.current_account_id())
  ));

ALTER TABLE app.cube_entry ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.cube_entry FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.cube_entry FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.cube_entry TO authenticated, service_role;
CREATE POLICY own_cube_entry_read ON app.cube_entry
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.cube_revision r
    JOIN app.cube c ON c.id = r.cube_id
    WHERE r.id = cube_entry.revision_id
      AND c.account_id = (SELECT app.current_account_id())
  ));

ALTER TABLE app.cube_custom_entry ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.cube_custom_entry FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.cube_custom_entry FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.cube_custom_entry TO authenticated, service_role;
CREATE POLICY own_cube_custom_entry_read ON app.cube_custom_entry
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.cube_revision r
    JOIN app.cube c ON c.id = r.cube_id
    WHERE r.id = cube_custom_entry.revision_id
      AND c.account_id = (SELECT app.current_account_id())
  ));

-- Guard: cube identity (account_id, mode) is immutable; current_revision_id belongs to cube and is sealed;
-- custom showcase card requires open mode, owner match, and Adept+ supporter tier.
CREATE OR REPLACE FUNCTION app.guard_cube_identity_and_face() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  card_owner uuid;
BEGIN
  IF TG_OP = 'UPDATE' AND (NEW.id, NEW.account_id, NEW.mode) IS DISTINCT FROM (OLD.id, OLD.account_id, OLD.mode) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube identity and mode are immutable';
  END IF;

  IF NEW.current_revision_id IS NOT NULL THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.cube_revision r
      WHERE r.id = NEW.current_revision_id
        AND r.cube_id = NEW.id
        AND r.sealed_at IS NOT NULL
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'current_revision_id must reference a sealed revision of this cube';
    END IF;
  END IF;

  IF NEW.face_custom_card_revision_id IS NOT NULL THEN
    IF NEW.mode <> 'open' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom showcase card requires open play cube';
    END IF;
    IF NOT app.account_has_custom_cards_access(NEW.account_id) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supporter_required';
    END IF;
    SELECT cc.account_id INTO card_owner
    FROM app.custom_card_revision ccr
    JOIN app.custom_card cc ON cc.id = ccr.custom_card_id
    WHERE ccr.id = NEW.face_custom_card_revision_id;
    IF card_owner IS NULL OR card_owner <> NEW.account_id THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom showcase card must belong to cube owner';
    END IF;
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.guard_cube_identity_and_face()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER cube_identity_and_face_guard
  BEFORE INSERT OR UPDATE ON app.cube
  FOR EACH ROW EXECUTE FUNCTION app.guard_cube_identity_and_face();

-- Guard: sealed cube_revision is strictly immutable and non-deletable; must be sealed before commit.
CREATE OR REPLACE FUNCTION app.guard_cube_revision() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube revision history cannot be deleted';
  END IF;
  IF TG_OP = 'UPDATE' THEN
    IF OLD.sealed_at IS NOT NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'sealed cube revision is immutable';
    END IF;
    IF (NEW.id, NEW.cube_id, NEW.revision_number, NEW.list_sha256, NEW.rules_snapshot, NEW.created_at)
       IS DISTINCT FROM
       (OLD.id, OLD.cube_id, OLD.revision_number, OLD.list_sha256, OLD.rules_snapshot, OLD.created_at) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube revision identity cannot change';
    END IF;
  END IF;
  RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION app.check_cube_revision_sealed() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM app.cube_revision WHERE id = NEW.id AND sealed_at IS NOT NULL) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube revision must be sealed before commit';
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.guard_cube_revision(), app.check_cube_revision_sealed()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER cube_revision_guard
  BEFORE UPDATE OR DELETE ON app.cube_revision
  FOR EACH ROW EXECUTE FUNCTION app.guard_cube_revision();

CREATE CONSTRAINT TRIGGER cube_revision_sealed_check
  AFTER INSERT ON app.cube_revision
  DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW EXECUTE FUNCTION app.check_cube_revision_sealed();

-- Guard: cube_entry is append-only into unsealed revisions and printing_id must match definition_id.
CREATE OR REPLACE FUNCTION app.guard_cube_entry() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube entries are immutable';
  END IF;
  IF EXISTS (SELECT 1 FROM app.cube_revision WHERE id = NEW.revision_id AND sealed_at IS NOT NULL) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cannot insert into sealed cube revision';
  END IF;
  IF NEW.printing_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM app.printing WHERE id = NEW.printing_id AND definition_id = NEW.definition_id
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'printing_id does not match definition_id';
  END IF;
  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.guard_cube_entry()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER cube_entry_guard
  BEFORE INSERT OR UPDATE OR DELETE ON app.cube_entry
  FOR EACH ROW EXECUTE FUNCTION app.guard_cube_entry();

-- Guard: cube_custom_entry is append-only into unsealed open-play cubes owned by an Adept+ supporter.
CREATE OR REPLACE FUNCTION app.guard_cube_custom_entry() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rev_row app.cube_revision;
  cube_row app.cube;
  card_owner uuid;
BEGIN
  IF TG_OP IN ('UPDATE', 'DELETE') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cube custom entries are immutable';
  END IF;

  SELECT r.* INTO STRICT rev_row FROM app.cube_revision r WHERE r.id = NEW.revision_id;
  IF rev_row.sealed_at IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cannot insert into sealed cube revision';
  END IF;

  SELECT c.* INTO STRICT cube_row FROM app.cube c WHERE c.id = rev_row.cube_id;
  IF cube_row.mode <> 'open' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom cards are only allowed in open play cubes';
  END IF;
  IF NOT app.account_has_custom_cards_access(cube_row.account_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supporter_required';
  END IF;

  SELECT cc.account_id INTO card_owner
  FROM app.custom_card_revision ccr
  JOIN app.custom_card cc ON cc.id = ccr.custom_card_id
  WHERE ccr.id = NEW.custom_card_revision_id;

  IF card_owner IS NULL OR card_owner <> cube_row.account_id THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom card must belong to the cube owner';
  END IF;

  RETURN NEW;
END $$;

REVOKE ALL ON FUNCTION app.guard_cube_custom_entry()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER cube_custom_entry_guard
  BEFORE INSERT OR UPDATE OR DELETE ON app.cube_custom_entry
  FOR EACH ROW EXECUTE FUNCTION app.guard_cube_custom_entry();

-- ---------------------------------------------------------------------------
-- 3. Authenticated Cube CRUD RPCs + Internal Sealed Custom-Card Loader
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.create_cube(
  p_mode text,
  p_name text,
  p_description text DEFAULT NULL,
  p_is_commander_cube boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  clean_name text := btrim(coalesce(p_name, ''));
  clean_desc text := NULLIF(btrim(coalesce(p_description, '')), '');
  v_cube_id uuid;
  v_rev_id uuid;
  v_pack_size smallint := CASE WHEN coalesce(p_is_commander_cube, false) THEN 20 ELSE 15 END;
  v_picks smallint := CASE WHEN coalesce(p_is_commander_cube, false) THEN 2 ELSE 1 END;
  v_min_deck smallint := CASE WHEN coalesce(p_is_commander_cube, false) THEN 60 ELSE 40 END;
  v_life smallint := CASE WHEN coalesce(p_is_commander_cube, false) THEN 40 ELSE 20 END;
  v_rules jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_mode IS NULL OR p_mode NOT IN ('open', 'collection') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('mode', 'mode must be open or collection'));
  END IF;
  IF length(clean_name) NOT BETWEEN 1 AND 128 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('name', 'cube name must be 1 to 128 characters'));
  END IF;
  IF clean_desc IS NOT NULL AND length(clean_desc) > 2000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('description', 'description must be at most 2000 characters'));
  END IF;

  v_rules := jsonb_build_object(
    'draftMethod', 'booster_draft',
    'packCount', 3,
    'packSize', v_pack_size,
    'picksPerPass', v_picks,
    'burnsPerPass', 0,
    'collationMode', 'random',
    'collationSlots', NULL,
    'isCommanderCube', coalesce(p_is_commander_cube, false),
    'minDeckSize', v_min_deck,
    'startingLife', v_life,
    'unlimitedBasicLands', true
  );

  INSERT INTO app.cube (
    account_id, mode, name, description,
    default_pack_size, default_picks_per_pass,
    is_commander_cube, min_deck_size, starting_life
  ) VALUES (
    actor, p_mode, clean_name, clean_desc,
    v_pack_size, v_picks,
    coalesce(p_is_commander_cube, false), v_min_deck, v_life
  ) RETURNING id INTO v_cube_id;

  INSERT INTO app.cube_revision (
    cube_id, revision_number, card_count, has_custom_cards, list_sha256, rules_snapshot, sealed_at
  ) VALUES (
    v_cube_id, 1, 0, false,
    'sha256:' || encode(sha256(convert_to('empty-cube-v1:' || v_cube_id::text, 'UTF8')), 'hex'),
    v_rules, clock_timestamp()
  ) RETURNING id INTO v_rev_id;

  UPDATE app.cube SET current_revision_id = v_rev_id WHERE id = v_cube_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'cubeId', v_cube_id,
      'revisionId', v_rev_id
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.save_cube_revision(
  p_cube_id uuid,
  p_entries jsonb,
  p_custom_entries jsonb DEFAULT '[]'::jsonb,
  p_rules jsonb DEFAULT NULL,
  p_face_definition_id uuid DEFAULT NULL,
  p_face_custom_card_revision_id uuid DEFAULT NULL,
  p_name text DEFAULT NULL,
  p_description text DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  c app.cube;
  next_rev_num integer;
  v_rev_id uuid;
  v_card_count integer := 0;
  v_has_custom boolean := false;
  v_hash text;
  v_draft_method text;
  v_pack_count smallint;
  v_pack_size smallint;
  v_picks smallint;
  v_burns smallint;
  v_collation_mode text;
  v_collation_slots jsonb;
  v_slot_el jsonb;
  v_slot_sum integer := 0;
  v_slot_cnt integer;
  v_is_commander boolean;
  v_min_deck smallint;
  v_life smallint;
  v_basics boolean;
  v_rules_snapshot jsonb;
  v_clean_name text;
  v_clean_desc text;
  entry_el jsonb;
  custom_el jsonb;
  v_qty integer;
  v_tags text[];
  v_tags_json jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array'
     OR p_custom_entries IS NULL OR jsonb_typeof(p_custom_entries) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'entries must be JSON arrays'));
  END IF;

  IF p_rules IS NOT NULL AND jsonb_typeof(p_rules) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'rules must be a JSON object'));
  END IF;

  IF p_face_definition_id IS NOT NULL AND p_face_custom_card_revision_id IS NOT NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('faceCard', 'cannot set both standard and custom showcase cards'));
  END IF;

  IF p_name IS NOT NULL THEN
    v_clean_name := btrim(p_name);
    IF length(v_clean_name) NOT BETWEEN 1 AND 128 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('name', 'cube name must be 1 to 128 characters'));
    END IF;
  END IF;

  IF p_description IS NOT NULL THEN
    v_clean_desc := NULLIF(btrim(p_description), '');
    IF v_clean_desc IS NOT NULL AND length(v_clean_desc) > 2000 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('description', 'description must be at most 2000 characters'));
    END IF;
  END IF;

  SELECT * INTO c FROM app.cube WHERE id = p_cube_id AND account_id = actor AND archived_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', 'cube unavailable'));
  END IF;

  IF jsonb_array_length(p_custom_entries) > 0 THEN
    IF c.mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('customEntries', 'custom cards are only allowed in open play cubes'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  IF p_face_custom_card_revision_id IS NOT NULL THEN
    IF c.mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('faceCard', 'custom showcase card requires open play cube'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  BEGIN
    v_draft_method := coalesce(p_rules->>'draftMethod', c.default_draft_method);
    v_pack_count := coalesce((p_rules->>'packCount')::smallint, c.default_pack_count);
    v_pack_size := coalesce((p_rules->>'packSize')::smallint, c.default_pack_size);
    v_picks := coalesce((p_rules->>'picksPerPass')::smallint, c.default_picks_per_pass);
    v_burns := coalesce((p_rules->>'burnsPerPass')::smallint, c.default_burns_per_pass);
    v_collation_mode := coalesce(p_rules->>'collationMode', c.collation_mode);
    v_collation_slots := CASE
      WHEN p_rules IS NOT NULL AND p_rules ? 'collationSlots' THEN
        CASE WHEN jsonb_typeof(p_rules->'collationSlots') = 'null' THEN NULL ELSE p_rules->'collationSlots' END
      ELSE c.collation_slots
    END;
    v_is_commander := coalesce((p_rules->>'isCommanderCube')::boolean, c.is_commander_cube);
    v_min_deck := coalesce((p_rules->>'minDeckSize')::smallint, c.min_deck_size);
    v_life := coalesce((p_rules->>'startingLife')::smallint, c.starting_life);
    v_basics := coalesce((p_rules->>'unlimitedBasicLands')::boolean, c.unlimited_basic_lands);
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'invalid cube rule field type'));
  END;

  IF v_draft_method NOT IN ('booster_draft', 'sealed')
     OR v_pack_count NOT BETWEEN 1 AND 12
     OR v_pack_size NOT BETWEEN 5 AND 30
     OR v_picks NOT BETWEEN 1 AND 4
     OR v_burns NOT BETWEEN 0 AND 4
     OR v_picks + v_burns > v_pack_size
     OR v_collation_mode NOT IN ('random', 'tagged_slots')
     OR v_min_deck NOT BETWEEN 30 AND 100
     OR v_life NOT BETWEEN 10 AND 60 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rules', 'invalid cube draft or deckbuilding rules'));
  END IF;

  IF v_collation_slots IS NOT NULL AND jsonb_typeof(v_collation_slots) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'collationSlots must be an array or null'));
  END IF;

  IF v_collation_mode = 'tagged_slots' THEN
    IF v_collation_slots IS NULL OR jsonb_array_length(v_collation_slots) = 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'tagged_slots requires non-empty collationSlots'));
    END IF;
    FOR v_slot_el IN SELECT * FROM jsonb_array_elements(v_collation_slots) LOOP
      IF jsonb_typeof(v_slot_el) <> 'object' THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'each slot must be an object'));
      END IF;
      BEGIN
        v_slot_cnt := (v_slot_el->>'count')::integer;
      EXCEPTION
        WHEN invalid_text_representation OR numeric_value_out_of_range THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'invalid slot count'));
      END;
      IF v_slot_cnt IS NULL OR v_slot_cnt NOT BETWEEN 1 AND 30 THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot count must be between 1 and 30'));
      END IF;
      IF v_slot_el ? 'tag' AND jsonb_typeof(v_slot_el->'tag') <> 'null' THEN
        IF jsonb_typeof(v_slot_el->'tag') <> 'string' OR length(btrim(v_slot_el->>'tag')) NOT BETWEEN 1 AND 32 THEN
          RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot tag must be null or 1 to 32 characters'));
        END IF;
      END IF;
      v_slot_sum := v_slot_sum + v_slot_cnt;
    END LOOP;
    IF v_slot_sum <> v_pack_size THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('collationSlots', 'slot counts must sum to packSize'));
    END IF;
  END IF;

  v_rules_snapshot := jsonb_build_object(
    'draftMethod', v_draft_method,
    'packCount', v_pack_count,
    'packSize', v_pack_size,
    'picksPerPass', v_picks,
    'burnsPerPass', v_burns,
    'collationMode', v_collation_mode,
    'collationSlots', v_collation_slots,
    'isCommanderCube', v_is_commander,
    'minDeckSize', v_min_deck,
    'startingLife', v_life,
    'unlimitedBasicLands', v_basics
  );

  SELECT coalesce(max(revision_number), 0) + 1 INTO next_rev_num
  FROM app.cube_revision WHERE cube_id = p_cube_id;

  v_hash := 'sha256:' || encode(
    sha256(convert_to(p_cube_id::text || ':' || next_rev_num::text || ':' || p_entries::text || ':' || p_custom_entries::text, 'UTF8')),
    'hex'
  );

  BEGIN
    INSERT INTO app.cube_revision (
      cube_id, revision_number, card_count, has_custom_cards, list_sha256, rules_snapshot
    ) VALUES (
      p_cube_id, next_rev_num, 0, false, v_hash, v_rules_snapshot
    ) RETURNING id INTO v_rev_id;

    FOR entry_el IN SELECT * FROM jsonb_array_elements(p_entries) LOOP
      IF jsonb_typeof(entry_el) <> 'object' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'each entry must be an object';
      END IF;
      v_qty := coalesce((entry_el->>'quantity')::integer, 1);
      IF v_qty NOT BETWEEN 1 AND 99 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid cube entry quantity';
      END IF;
      v_tags_json := entry_el->'tags';
      IF v_tags_json IS NULL OR jsonb_typeof(v_tags_json) = 'null' THEN
        v_tags := ARRAY[]::text[];
      ELSIF jsonb_typeof(v_tags_json) <> 'array' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'entry tags must be an array';
      ELSE
        SELECT coalesce(array_agg(DISTINCT lower(btrim(t)) ORDER BY lower(btrim(t))), ARRAY[]::text[])
        INTO v_tags
        FROM jsonb_array_elements_text(v_tags_json) AS t
        WHERE length(btrim(t)) BETWEEN 1 AND 32;
      END IF;

      INSERT INTO app.cube_entry (revision_id, definition_id, printing_id, quantity, tags)
      VALUES (
        v_rev_id,
        (entry_el->>'definitionId')::uuid,
        NULLIF(entry_el->>'printingId', '')::uuid,
        v_qty::smallint,
        v_tags
      );
      v_card_count := v_card_count + v_qty;
    END LOOP;

    FOR custom_el IN SELECT * FROM jsonb_array_elements(p_custom_entries) LOOP
      IF jsonb_typeof(custom_el) <> 'object' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'each custom entry must be an object';
      END IF;
      v_qty := coalesce((custom_el->>'quantity')::integer, 1);
      IF v_qty NOT BETWEEN 1 AND 99 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid cube custom entry quantity';
      END IF;
      v_tags_json := custom_el->'tags';
      IF v_tags_json IS NULL OR jsonb_typeof(v_tags_json) = 'null' THEN
        v_tags := ARRAY[]::text[];
      ELSIF jsonb_typeof(v_tags_json) <> 'array' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'custom entry tags must be an array';
      ELSE
        SELECT coalesce(array_agg(DISTINCT lower(btrim(t)) ORDER BY lower(btrim(t))), ARRAY[]::text[])
        INTO v_tags
        FROM jsonb_array_elements_text(v_tags_json) AS t
        WHERE length(btrim(t)) BETWEEN 1 AND 32;
      END IF;

      INSERT INTO app.cube_custom_entry (revision_id, custom_card_revision_id, quantity, tags)
      VALUES (
        v_rev_id,
        (custom_el->>'customCardRevisionId')::uuid,
        v_qty::smallint,
        v_tags
      );
      v_card_count := v_card_count + v_qty;
      v_has_custom := true;
    END LOOP;

    UPDATE app.cube_revision
    SET card_count = v_card_count,
        has_custom_cards = v_has_custom,
        sealed_at = clock_timestamp()
    WHERE id = v_rev_id;

    UPDATE app.cube
    SET name = coalesce(v_clean_name, name),
        description = CASE WHEN p_description IS NOT NULL THEN v_clean_desc ELSE description END,
        face_definition_id = CASE
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN NULL
          WHEN p_face_definition_id IS NOT NULL THEN p_face_definition_id
          ELSE face_definition_id
        END,
        face_custom_card_revision_id = CASE
          WHEN p_face_definition_id IS NOT NULL THEN NULL
          WHEN p_face_custom_card_revision_id IS NOT NULL THEN p_face_custom_card_revision_id
          ELSE face_custom_card_revision_id
        END,
        current_revision_id = v_rev_id,
        default_draft_method = v_draft_method,
        default_pack_count = v_pack_count,
        default_pack_size = v_pack_size,
        default_picks_per_pass = v_picks,
        default_burns_per_pass = v_burns,
        collation_mode = v_collation_mode,
        collation_slots = v_collation_slots,
        is_commander_cube = v_is_commander,
        min_deck_size = v_min_deck,
        starting_life = v_life,
        unlimited_basic_lands = v_basics,
        updated_at = clock_timestamp()
    WHERE id = p_cube_id;
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range OR invalid_parameter_value OR not_null_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'invalid cube entry payload'));
    WHEN unique_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('entries', 'duplicate card entry in cube revision'));
    WHEN foreign_key_violation OR check_violation THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', SQLERRM));
  END;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'cubeId', p_cube_id,
      'revisionId', v_rev_id,
      'revisionNumber', next_rev_num,
      'cardCount', v_card_count,
      'hasCustomCards', v_has_custom,
      'playable', v_card_count >= 180
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_my_cubes(p_mode text DEFAULT NULL) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', c.id,
    'mode', c.mode,
    'name', c.name,
    'description', c.description,
    'faceDefinitionId', c.face_definition_id,
    'faceCustomCardRevisionId', c.face_custom_card_revision_id,
    'currentRevisionId', c.current_revision_id,
    'cardCount', coalesce(r.card_count, 0),
    'hasCustomCards', coalesce(r.has_custom_cards, false),
    'playable', coalesce(r.card_count, 0) >= 180,
    'isCommanderCube', c.is_commander_cube,
    'defaultDraftMethod', c.default_draft_method,
    'defaultPackCount', c.default_pack_count,
    'defaultPackSize', c.default_pack_size,
    'updatedAt', to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
  ) ORDER BY c.updated_at DESC, c.id ASC), '[]'::jsonb)
  INTO items
  FROM app.cube c
  LEFT JOIN app.cube_revision r ON r.id = c.current_revision_id
  WHERE c.account_id = actor
    AND c.archived_at IS NULL
    AND (p_mode IS NULL OR c.mode = p_mode);

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cubes', items));
END $$;

CREATE OR REPLACE FUNCTION app.archive_cube(p_cube_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  updated_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  UPDATE app.cube
  SET archived_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE id = p_cube_id
    AND account_id = actor
    AND archived_at IS NULL
  RETURNING id INTO updated_id;

  IF updated_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', 'cube unavailable'));
  END IF;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('cubeId', updated_id));
END $$;

-- Internal sealed open-play custom-card loader for event draft materialization.
-- Enforces sealed_at IS NOT NULL, open mode, and Adept+ owner entitlement;
-- Phase 4 event RPCs enforce event_participant membership before exposing to drafters.
CREATE OR REPLACE FUNCTION app.read_sealed_open_cube_custom_cards(p_cube_revision_id uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  cube_row app.cube;
  rev_sealed timestamptz;
  items jsonb;
BEGIN
  SELECT c.* INTO cube_row
  FROM app.cube_revision r
  JOIN app.cube c ON c.id = r.cube_id
  WHERE r.id = p_cube_revision_id;

  SELECT r.sealed_at INTO rev_sealed
  FROM app.cube_revision r
  WHERE r.id = p_cube_revision_id;

  IF cube_row.id IS NULL OR rev_sealed IS NULL OR cube_row.mode <> 'open' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cube', 'sealed open play cube revision unavailable'));
  END IF;

  IF NOT app.account_has_custom_cards_access(cube_row.account_id) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'customCardRevisionId', ccr.id,
    'quantity', cce.quantity,
    'tags', to_jsonb(cce.tags),
    'card', app.custom_card_revision_json(ccr)
  ) ORDER BY ccr.id ASC), '[]'::jsonb)
  INTO items
  FROM app.cube_custom_entry cce
  JOIN app.custom_card_revision ccr ON ccr.id = cce.custom_card_revision_id
  WHERE cce.revision_id = p_cube_revision_id
    AND ccr.stage2_playable;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('customCards', items));
END $$;

-- Retirement PII minimization helper for cubes.
CREATE OR REPLACE FUNCTION app.minimize_retired_cubes(p_account uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  cnt integer;
BEGIN
  UPDATE app.cube
  SET name = 'Retired Cube',
      description = NULL,
      archived_at = coalesce(archived_at, clock_timestamp()),
      updated_at = clock_timestamp()
  WHERE account_id = p_account;
  GET DIAGNOSTICS cnt = ROW_COUNT;
  RETURN cnt;
END $$;

REVOKE ALL ON FUNCTION
  app.create_cube(text, text, text, boolean),
  app.save_cube_revision(uuid, jsonb, jsonb, jsonb, uuid, uuid, text, text),
  app.read_my_cubes(text),
  app.archive_cube(uuid),
  app.read_sealed_open_cube_custom_cards(uuid),
  app.minimize_retired_cubes(uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.create_cube(text, text, text, boolean),
  app.save_cube_revision(uuid, jsonb, jsonb, jsonb, uuid, uuid, text, text),
  app.read_my_cubes(text),
  app.archive_cube(uuid)
TO authenticated;

GRANT EXECUTE ON FUNCTION
  app.read_sealed_open_cube_custom_cards(uuid)
TO service_role;

COMMIT;
