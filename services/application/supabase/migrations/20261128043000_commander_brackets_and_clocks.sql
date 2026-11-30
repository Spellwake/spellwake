-- Tier 2 Commander Brackets (Hybrid Deterministic Floor + Cached LLM) and
-- Anti-Roping Clocks (bo1-anti-rope-v1 & bo3-overall-bank-v2).
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Commander Bracket Cache & Deck Bracket Assessment
-- ---------------------------------------------------------------------------
CREATE TABLE app.commander_bracket_cache (
  canonical_list_hash text PRIMARY KEY CHECK (canonical_list_hash ~ '^sha256:[0-9a-f]{64}$'),
  deterministic_floor smallint NOT NULL CHECK (deterministic_floor BETWEEN 1 AND 5),
  assessed_bracket smallint NOT NULL CHECK (assessed_bracket BETWEEN 1 AND 5 AND assessed_bracket >= deterministic_floor),
  layer2_source text NOT NULL CHECK (layer2_source IN ('llm_verified', 'floor_only')),
  game_changer_count integer NOT NULL DEFAULT 0 CHECK (game_changer_count >= 0),
  public_tags text[] NOT NULL DEFAULT '{}',
  model_version text NOT NULL CHECK (length(btrim(model_version)) BETWEEN 1 AND 128),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.commander_bracket_cache ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.commander_bracket_cache FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.commander_bracket_cache FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.commander_bracket_cache TO authenticated, service_role;
CREATE POLICY authenticated_bracket_cache_read ON app.commander_bracket_cache
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.deck_bracket_assessment (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  deck_revision_id uuid NOT NULL UNIQUE REFERENCES app.deck_revision(id) ON DELETE RESTRICT,
  owner_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  canonical_list_hash text REFERENCES app.commander_bracket_cache(canonical_list_hash) ON DELETE RESTRICT,
  deterministic_floor smallint NOT NULL CHECK (deterministic_floor BETWEEN 1 AND 5),
  assessed_bracket smallint NOT NULL CHECK (assessed_bracket BETWEEN 1 AND 5 AND assessed_bracket >= deterministic_floor),
  layer2_source text NOT NULL CHECK (layer2_source IN ('llm_verified', 'floor_only')),
  includes_ub boolean NOT NULL DEFAULT false,
  public_tags text[] NOT NULL DEFAULT '{}',
  owner_explanation text CHECK (owner_explanation IS NULL OR length(owner_explanation) <= 2000),
  computed_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX deck_bracket_assessment_owner_idx ON app.deck_bracket_assessment (owner_account_id, computed_at DESC);

ALTER TABLE app.deck_bracket_assessment ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.deck_bracket_assessment FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.deck_bracket_assessment FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
-- owner_explanation is strictly private to the deck owner; opponents read only spoiler-free badges via read_deck_bracket_badge.
GRANT SELECT ON app.deck_bracket_assessment TO authenticated, service_role;
CREATE POLICY own_deck_bracket_assessment_read ON app.deck_bracket_assessment
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = owner_account_id);

-- Service RPC to store a canonical cache entry and deck revision bracket assessment atomically.
CREATE FUNCTION app.upsert_deck_bracket_assessment(
  p_deck_revision uuid,
  p_owner_account uuid,
  p_canonical_hash text,
  p_deterministic_floor smallint,
  p_assessed_bracket smallint,
  p_layer2_source text,
  p_game_changer_count integer,
  p_includes_ub boolean,
  p_public_tags text[],
  p_owner_explanation text,
  p_model_version text
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_id uuid;
BEGIN
  IF p_deck_revision IS NULL OR p_owner_account IS NULL
  OR p_deterministic_floor IS NULL OR p_assessed_bracket IS NULL
  OR p_layer2_source IS NULL OR p_game_changer_count IS NULL
  OR p_deterministic_floor NOT BETWEEN 1 AND 5
  OR p_assessed_bracket NOT BETWEEN 1 AND 5
  OR p_assessed_bracket < p_deterministic_floor
  OR p_layer2_source NOT IN ('llm_verified', 'floor_only')
  OR p_game_changer_count < 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid commander bracket assessment';
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.deck_revision r
    JOIN app.deck d ON d.id = r.deck_id
    WHERE r.id = p_deck_revision AND d.account_id = p_owner_account
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'deck revision does not belong to owner account';
  END IF;

  IF p_canonical_hash IS NOT NULL THEN
    INSERT INTO app.commander_bracket_cache(
      canonical_list_hash, deterministic_floor, assessed_bracket, layer2_source,
      game_changer_count, public_tags, model_version
    ) VALUES (
      p_canonical_hash, p_deterministic_floor, p_assessed_bracket, p_layer2_source,
      p_game_changer_count, coalesce(p_public_tags, '{}'::text[]), coalesce(NULLIF(btrim(p_model_version), ''), 'floor-only-v1')
    )
    ON CONFLICT (canonical_list_hash) DO UPDATE
    SET assessed_bracket = EXCLUDED.assessed_bracket,
        layer2_source = EXCLUDED.layer2_source,
        public_tags = EXCLUDED.public_tags,
        model_version = EXCLUDED.model_version
    WHERE app.commander_bracket_cache.layer2_source = 'floor_only'
      AND EXCLUDED.layer2_source = 'llm_verified';
  END IF;

  INSERT INTO app.deck_bracket_assessment(
    deck_revision_id, owner_account_id, canonical_list_hash, deterministic_floor,
    assessed_bracket, layer2_source, includes_ub, public_tags, owner_explanation, computed_at
  ) VALUES (
    p_deck_revision, p_owner_account, p_canonical_hash, p_deterministic_floor,
    p_assessed_bracket, p_layer2_source, coalesce(p_includes_ub, false),
    coalesce(p_public_tags, '{}'::text[]), p_owner_explanation, clock_timestamp()
  )
  ON CONFLICT (deck_revision_id) DO UPDATE
  SET canonical_list_hash = EXCLUDED.canonical_list_hash,
      deterministic_floor = EXCLUDED.deterministic_floor,
      assessed_bracket = EXCLUDED.assessed_bracket,
      layer2_source = EXCLUDED.layer2_source,
      includes_ub = EXCLUDED.includes_ub,
      public_tags = EXCLUDED.public_tags,
      owner_explanation = EXCLUDED.owner_explanation,
      computed_at = clock_timestamp()
  RETURNING id INTO v_id;

  RETURN v_id;
END $$;

-- Public spoiler-free bracket badge read for lobby / pod table display (never leaks owner_explanation or card names).
-- Enforces relationship authorization: caller must own the deck, see it in a visible room, or co-participate in a readable match.
CREATE FUNCTION app.read_deck_bracket_badge(p_deck_revision uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  row_data app.deck_bracket_assessment;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO row_data FROM app.deck_bracket_assessment WHERE deck_revision_id = p_deck_revision;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('bracket', 'not_assessed'));
  END IF;
  IF row_data.owner_account_id <> actor
  AND NOT EXISTS (
    SELECT 1 FROM app.room_slot s
    WHERE s.retired_at IS NULL AND s.deck_revision_id = p_deck_revision AND app.room_visible(s.room_id)
  )
  AND NOT EXISTS (
    SELECT 1 FROM app.match_seat s
    WHERE s.source_revision_id = p_deck_revision AND app.can_read_match(s.match_id)
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('bracket', 'not_assessed'));
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'deckRevisionId', row_data.deck_revision_id,
      'deterministicFloor', row_data.deterministic_floor,
      'assessedBracket', row_data.assessed_bracket,
      'layer2Source', row_data.layer2_source,
      'includesUb', row_data.includes_ub,
      'publicTags', to_jsonb(row_data.public_tags)
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.upsert_deck_bracket_assessment(uuid, uuid, text, smallint, smallint, text, integer, boolean, text[], text, text),
  app.read_deck_bracket_badge(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.upsert_deck_bracket_assessment(uuid, uuid, text, smallint, smallint, text, integer, boolean, text[], text, text) TO service_role;
GRANT EXECUTE ON FUNCTION app.read_deck_bracket_badge(uuid) TO authenticated;

-- Commander lobby bracket targeting and intent notes
ALTER TABLE app.room
  ADD COLUMN IF NOT EXISTS target_bracket smallint CHECK (target_bracket IS NULL OR target_bracket BETWEEN 1 AND 5),
  ADD COLUMN IF NOT EXISTS bracket_intent_notes text CHECK (bracket_intent_notes IS NULL OR length(bracket_intent_notes) <= 280);

-- ---------------------------------------------------------------------------
-- 2. Anti-Roping Clocks (bo1-anti-rope-v1 & bo3-overall-bank-v2)
-- ---------------------------------------------------------------------------
CREATE TABLE app.match_seat_turn_clock (
  match_seat_id uuid PRIMARY KEY REFERENCES app.match_seat(id) ON DELETE RESTRICT,
  policy_ref text NOT NULL CHECK (policy_ref IN ('bo1-anti-rope-v1', 'bo3-overall-bank-v2')),
  priority_window_ms integer NOT NULL CHECK (priority_window_ms BETWEEN 5000 AND 180000),
  time_bank_ms integer NOT NULL CHECK (time_bank_ms >= 0),
  max_time_bank_ms integer NOT NULL CHECK (max_time_bank_ms > 0 AND time_bank_ms <= max_time_bank_ms),
  turn_regen_ms integer NOT NULL DEFAULT 0 CHECK (turn_regen_ms BETWEEN 0 AND 30000),
  reconnect_grace_ms integer NOT NULL DEFAULT 90000 CHECK (reconnect_grace_ms BETWEEN 0 AND 180000),
  single_decision_cap_ms integer CHECK (single_decision_cap_ms IS NULL OR single_decision_cap_ms = 180000),
  timeout_strikes smallint NOT NULL DEFAULT 0 CHECK (timeout_strikes >= 0),
  max_strikes smallint NOT NULL DEFAULT 2 CHECK (max_strikes BETWEEN 1 AND 5 AND timeout_strikes <= max_strikes),
  last_animation_grace_ms integer NOT NULL DEFAULT 0 CHECK (last_animation_grace_ms BETWEEN 0 AND 4000),
  status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'auto_conceded', 'ejected')),
  clock_revision numeric(78,0) NOT NULL DEFAULT 0 CHECK (clock_revision >= 0 AND scale(clock_revision) = 0),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.match_seat_turn_clock ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.match_seat_turn_clock FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.match_seat_turn_clock FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.match_seat_turn_clock TO authenticated, service_role;
CREATE POLICY match_participant_turn_clock_read ON app.match_seat_turn_clock
  FOR SELECT TO authenticated
  USING (app.can_read_match_seat(match_seat_id));

CREATE FUNCTION app.init_match_turn_clocks(p_match uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  m app.match;
  inserted_count integer := 0;
BEGIN
  SELECT * INTO STRICT m FROM app.match WHERE id = p_match FOR SHARE;
  IF m.structure = 'bo1' THEN
    INSERT INTO app.match_seat_turn_clock(
      match_seat_id, policy_ref, priority_window_ms, time_bank_ms, max_time_bank_ms,
      turn_regen_ms, reconnect_grace_ms, single_decision_cap_ms, timeout_strikes, max_strikes
    )
    SELECT s.id, 'bo1-anti-rope-v1', 25000, 60000, 120000, 15000, 90000, NULL, 0, 2
    FROM app.match_seat s WHERE s.match_id = m.id
    ON CONFLICT (match_seat_id) DO NOTHING;
  ELSE
    INSERT INTO app.match_seat_turn_clock(
      match_seat_id, policy_ref, priority_window_ms, time_bank_ms, max_time_bank_ms,
      turn_regen_ms, reconnect_grace_ms, single_decision_cap_ms, timeout_strikes, max_strikes
    )
    SELECT s.id, 'bo3-overall-bank-v2', 180000, 1800000, 1800000, 0, 90000, 180000, 0, 2
    FROM app.match_seat s WHERE s.match_id = m.id
    ON CONFLICT (match_seat_id) DO NOTHING;
  END IF;
  GET DIAGNOSTICS inserted_count = ROW_COUNT;
  RETURN inserted_count;
END $$;

CREATE FUNCTION app.record_turn_clock_tick(
  p_seat uuid,
  p_expected_revision numeric,
  p_next_time_bank_ms integer,
  p_next_strikes smallint,
  p_animation_grace_ms integer,
  p_next_status text
) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  clk app.match_seat_turn_clock;
BEGIN
  IF p_seat IS NULL OR p_expected_revision IS NULL OR p_next_time_bank_ms IS NULL
  OR p_next_strikes IS NULL OR p_next_status IS NULL
  OR p_next_status NOT IN ('active', 'auto_conceded', 'ejected')
  OR p_animation_grace_ms IS NULL OR p_animation_grace_ms NOT BETWEEN 0 AND 4000 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid turn clock tick inputs or animation grace exceeds 4000ms';
  END IF;
  SELECT * INTO clk FROM app.match_seat_turn_clock WHERE match_seat_id = p_seat FOR UPDATE;
  IF NOT FOUND OR clk.clock_revision IS DISTINCT FROM p_expected_revision OR clk.status <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('clock', 'stale_or_terminal'));
  END IF;
  IF p_next_time_bank_ms < 0 OR p_next_time_bank_ms > clk.max_time_bank_ms
  OR (clk.policy_ref = 'bo1-anti-rope-v1' AND p_next_time_bank_ms > clk.time_bank_ms + clk.turn_regen_ms)
  OR (clk.policy_ref = 'bo3-overall-bank-v2' AND p_next_time_bank_ms > clk.time_bank_ms) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'turn clock bank delta violates policy bounds';
  END IF;
  -- Consecutive zero-action strikes may reset to 0 on action, stay equal, or increment by 1 up to max_strikes.
  IF p_next_strikes < 0 OR p_next_strikes > clk.max_strikes OR p_next_strikes > clk.timeout_strikes + 1 THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'timeout strikes out of valid bounds';
  END IF;
  UPDATE app.match_seat_turn_clock
  SET time_bank_ms = p_next_time_bank_ms,
      timeout_strikes = p_next_strikes,
      last_animation_grace_ms = p_animation_grace_ms,
      status = p_next_status,
      clock_revision = clock_revision + 1,
      updated_at = clock_timestamp()
  WHERE match_seat_id = p_seat
  RETURNING * INTO clk;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'seatId', clk.match_seat_id,
      'timeBankMs', clk.time_bank_ms,
      'timeoutStrikes', clk.timeout_strikes,
      'status', clk.status,
      'clockRevision', clk.clock_revision::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.init_match_turn_clocks(uuid),
  app.record_turn_clock_tick(uuid, numeric, integer, smallint, integer, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.init_match_turn_clocks(uuid),
  app.record_turn_clock_tick(uuid, numeric, integer, smallint, integer, text) TO service_role;

-- Update guard_match_clock_history so bo1-anti-rope-v1 permits bounded +15s/turn regeneration
-- (capped at 120000ms) while legacy bo1-bank-inactive-v1, bo3-overall-bank-v1, and bo3-overall-bank-v2
-- remain strictly non-increasing.
CREATE OR REPLACE FUNCTION app.guard_match_clock_history() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP = 'DELETE'
  OR (NEW.id, NEW.match_seat_id, NEW.policy_ref) IS DISTINCT FROM (OLD.id, OLD.match_seat_id, OLD.policy_ref)
  OR NEW.clock_revision < OLD.clock_revision
  OR (NEW IS DISTINCT FROM OLD AND NEW.clock_revision <= OLD.clock_revision) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'match clock identity and revision cannot be rewritten';
  END IF;
  IF NEW.remaining_ms > OLD.remaining_ms THEN
    IF NEW.policy_ref <> 'bo1-anti-rope-v1' OR NEW.remaining_ms > least(120000, OLD.remaining_ms + 15000) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'match clock identity and spent time cannot be rewritten';
    END IF;
  END IF;
  RETURN NEW;
END $$;

-- Extend guard_selected_clock_bank to recognize bo1-anti-rope-v1 and bo3-overall-bank-v2
-- while keeping legacy bo1-bank-inactive-v1 and bo3-overall-bank-v1 invariants 100% intact.
CREATE OR REPLACE FUNCTION app.guard_selected_clock_bank() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  m app.match;
  expected numeric;
BEGIN
  SELECT m0.* INTO m FROM app.match m0 JOIN app.match_seat s ON s.match_id = m0.id WHERE s.id = NEW.match_seat_id FOR NO KEY UPDATE OF m0;
  IF m.room_id IS NULL OR m.accepted_release_id IS NULL THEN RETURN NEW; END IF;
  IF TG_OP = 'UPDATE' AND NEW.last_accounted_at < OLD.last_accounted_at THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'selected bank accounting boundary cannot move backward';
  END IF;
  IF m.structure = 'bo1' THEN
    IF NEW.policy_ref = 'bo1-bank-inactive-v1' THEN
      IF NEW.remaining_ms <> 0 OR NOT NEW.paused THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO1 overall bank must remain inactive';
      END IF;
    ELSIF NEW.policy_ref = 'bo1-anti-rope-v1' THEN
      IF TG_OP = 'INSERT' THEN
        IF NEW.remaining_ms <> 60000 OR NOT NEW.paused OR NEW.clock_revision <> 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO1 anti-rope bank must start paused at 60000ms';
        END IF;
      ELSE
        IF NEW.remaining_ms < 0 OR NEW.remaining_ms > 120000 OR NEW.remaining_ms > OLD.remaining_ms + 15000 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO1 anti-rope bank exceeded valid regeneration bounds';
        END IF;
      END IF;
    ELSE
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'unsupported BO1 clock policy';
    END IF;
  ELSIF m.structure = 'bo3' THEN
    IF NEW.policy_ref NOT IN ('bo3-overall-bank-v1', 'bo3-overall-bank-v2') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO3 requires its selected overall bank policy';
    END IF;
    IF TG_OP = 'INSERT' THEN
      IF NEW.remaining_ms <> 1800000 OR NOT NEW.paused OR NEW.clock_revision <> 0 THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO3 initial bank must be paused thirty minutes';
      END IF;
    ELSE
      expected := CASE WHEN OLD.paused THEN OLD.remaining_ms ELSE greatest(0, OLD.remaining_ms - app.clock_elapsed_ms(OLD.last_accounted_at, NEW.last_accounted_at)) END;
      IF NEW.remaining_ms <> expected THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'BO3 bank must debit exact eligible elapsed milliseconds';
      END IF;
    END IF;
    IF NEW.remaining_ms = 0 AND NOT NEW.paused THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'exhausted overall bank cannot remain eligible';
    END IF;
  ELSE
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'unsupported admitted clock structure';
  END IF;
  RETURN NEW;
END $$;

COMMIT;
