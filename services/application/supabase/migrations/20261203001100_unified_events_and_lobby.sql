-- Phase 4: Unified Event & Lobby Backend
--
-- Consolidates player-hosted Open/Collection lobbies, single-match multiplayer tables
-- (Commander, 2HG, FFA, Emperor, Kingdoms, Archenemy), multi-round synchronous
-- tournaments (Swiss, Single Elimination, Round Robin, 4p Multiplayer Pods), and
-- system-scheduled Collection Play events onto one unified `app.event` domain.
--
-- Global lock hierarchy across all event escrow/lifecycle RPCs:
--   1. `app.event` (FOR UPDATE)
--   2. `app.set_supply_pool` (ORDER BY id FOR UPDATE)
--   3. `app.inventory_asset` (ORDER BY id FOR UPDATE)
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Expand `app.asset_hold` purpose constraint to include `'event_prize'`
-- ---------------------------------------------------------------------------
ALTER TABLE app.asset_hold
  DROP CONSTRAINT IF EXISTS asset_hold_purpose_v2;

ALTER TABLE app.asset_hold
  ADD CONSTRAINT asset_hold_purpose_v3
  CHECK (purpose IN (
    'trade', 'listing', 'prediction', 'ante', 'market_buy_order',
    'event_entry', 'event_prize'
  ));

-- Allow both event_entry and event_prize coin escrow holds to back supply reservations.
CREATE OR REPLACE FUNCTION app.reserve_set_supply_units(
  p_pool_id uuid,
  p_sealed_product_id uuid,
  p_event_ref uuid,
  p_owner_account_id uuid,
  p_purpose text,
  p_quantity integer,
  p_coin_hold_id uuid,
  p_expires_at timestamptz
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  pool app.set_supply_pool;
  sp app.sealed_product;
  hold_row app.asset_hold;
  held_coins numeric(78,0);
  committed_coins numeric(78,0);
  units_needed bigint;
  existing_event_units bigint;
  effective_remaining bigint;
  available_unlocked bigint;
  quoted_total numeric(78,0);
  res_id uuid;
BEGIN
  IF p_pool_id IS NULL OR p_sealed_product_id IS NULL OR p_event_ref IS NULL
     OR p_owner_account_id IS NULL OR p_coin_hold_id IS NULL OR p_expires_at IS NULL
     OR p_expires_at <= clock_timestamp()
     OR p_purpose NOT IN ('entry_pack', 'prize_pack')
     OR p_quantity IS NULL OR p_quantity NOT BETWEEN 1 AND 72 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reservation', 'invalid supply reservation parameters'));
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('event_supply_reservation:' || p_event_ref::text, 0));

  SELECT h.* INTO hold_row
  FROM app.asset_hold h
  JOIN app.asset_owner o ON o.id = h.owner_id
  WHERE h.id = p_coin_hold_id
    AND o.account_id = p_owner_account_id
    AND h.purpose IN ('event_entry', 'event_prize')
    AND h.state = 'held'
  FOR NO KEY UPDATE OF h;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('hold', 'active event coin escrow hold is required to reserve supply stock'));
  END IF;

  SELECT coalesce(sum(hl.quantity), 0) INTO held_coins
  FROM app.hold_line hl
  JOIN app.inventory_asset ia ON ia.id = hl.inventory_asset_id
  JOIN app.asset_definition ad ON ad.id = ia.asset_definition_id
  WHERE hl.hold_id = p_coin_hold_id
    AND ad.kind = 'coin'
    AND ad.currency_key = 'coin';

  SELECT coalesce(sum(r.quoted_total_coins), 0) INTO committed_coins
  FROM app.event_supply_reservation r
  WHERE r.coin_hold_id = p_coin_hold_id
    AND r.state IN ('reserved', 'consumed');

  SELECT * INTO pool FROM app.set_supply_pool WHERE id = p_pool_id FOR UPDATE;
  IF NOT FOUND OR pool.state <> 'active' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('pool', 'supply pool unavailable'));
  END IF;

  SELECT * INTO sp FROM app.sealed_product WHERE id = p_sealed_product_id AND active;
  IF NOT FOUND OR upper(sp.set_code) <> upper(pool.set_code) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('product', 'sealed product unavailable in this supply pool'));
  END IF;

  units_needed := sp.pack_equivalent_units::bigint * p_quantity::bigint;

  SELECT coalesce(sum(pack_equivalent_units), 0) INTO existing_event_units
  FROM app.event_supply_reservation
  WHERE event_ref = p_event_ref
    AND purpose = p_purpose
    AND state IN ('reserved', 'consumed');

  IF (p_purpose = 'prize_pack' AND existing_event_units + units_needed > 72)
     OR (p_purpose = 'entry_pack' AND existing_event_units + units_needed > 384) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('limit', 'exceeds practical per-event supply reservation cap'));
  END IF;

  effective_remaining := pool.remaining_pack_units - pool.reserved_pack_units;
  available_unlocked := least(pool.remaining_pack_units, pool.unlocked_pack_units) - pool.reserved_pack_units;

  IF units_needed > available_unlocked OR units_needed > 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock available'));
  END IF;

  quoted_total := app.quote_set_pool_sku_coins(
    sp.base_price_coins,
    sp.pack_equivalent_units,
    p_quantity,
    pool.starting_pack_units,
    effective_remaining
  );
  IF quoted_total IS NULL OR quoted_total <= 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('quote', 'unable to quote supply reservation'));
  END IF;

  IF held_coins < committed_coins + quoted_total THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('hold', 'coin escrow hold is insufficient to cover quoted supply reservation'));
  END IF;

  UPDATE app.set_supply_pool
  SET reserved_pack_units = reserved_pack_units + units_needed,
      updated_at = clock_timestamp()
  WHERE id = p_pool_id;

  INSERT INTO app.event_supply_reservation (
    pool_id, sealed_product_id, event_ref, owner_account_id, purpose,
    quantity, pack_equivalent_units, quoted_total_coins, coin_hold_id, state, expires_at
  ) VALUES (
    p_pool_id, p_sealed_product_id, p_event_ref, p_owner_account_id, p_purpose,
    p_quantity, units_needed, quoted_total, p_coin_hold_id, 'reserved', p_expires_at
  ) RETURNING id INTO res_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'reservationId', res_id,
      'packEquivalentUnits', units_needed,
      'quotedTotalCoins', quoted_total::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.reserve_set_supply_units(uuid, uuid, uuid, uuid, text, integer, uuid, timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 2. Declarative capability columns on `app.table_profile_revision`
-- ---------------------------------------------------------------------------
ALTER TABLE app.table_profile_revision
  ADD COLUMN IF NOT EXISTS entry_unit text NOT NULL DEFAULT 'solo'
    CHECK (entry_unit IN ('solo', 'team_2', 'team_3', 'asymmetric')),
  ADD COLUMN IF NOT EXISTS sides_per_match smallint DEFAULT 2
    CHECK (sides_per_match IS NULL OR sides_per_match = 2),
  ADD COLUMN IF NOT EXISTS min_seats_per_match smallint NOT NULL DEFAULT 2
    CHECK (min_seats_per_match BETWEEN 2 AND 6),
  ADD COLUMN IF NOT EXISTS max_seats_per_match smallint NOT NULL DEFAULT 2
    CHECK (max_seats_per_match BETWEEN 2 AND 6),
  ADD COLUMN IF NOT EXISTS is_asymmetric_roles boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS allows_multi_round boolean NOT NULL DEFAULT true,
  ADD COLUMN IF NOT EXISTS requires_scheme_pool boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS supports_planechase boolean NOT NULL DEFAULT true,
  ADD COLUMN IF NOT EXISTS supports_roi boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS engine_supported boolean NOT NULL DEFAULT true;

ALTER TABLE app.table_profile_revision
  DROP CONSTRAINT IF EXISTS table_profile_revision_seat_bounds_check;

ALTER TABLE app.table_profile_revision
  ADD CONSTRAINT table_profile_revision_seat_bounds_check
  CHECK (min_seats_per_match <= max_seats_per_match);

GRANT SELECT (
  entry_unit, sides_per_match, min_seats_per_match, max_seats_per_match,
  is_asymmetric_roles, allows_multi_round, requires_scheme_pool,
  supports_planechase, supports_roi, engine_supported
) ON app.table_profile_revision TO service_role;

-- ---------------------------------------------------------------------------
-- 3. Unified Event Tables (Strict RLS, Least-Privilege Column Grants, No Circular FKs)
-- ---------------------------------------------------------------------------
CREATE TABLE app.event (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  origin text NOT NULL CHECK (origin IN ('player', 'system_scheduled', 'system_queue')),
  schedule_occurrence_key text UNIQUE,
  host_account_id uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  host_is_spectator boolean NOT NULL DEFAULT false,
  play_mode text NOT NULL CHECK (play_mode IN ('open', 'collection')),
  visibility text NOT NULL DEFAULT 'open' CHECK (visibility IN ('open', 'friends_only', 'invite_only')),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  flight_label text CHECK (flight_label IS NULL OR length(btrim(flight_label)) BETWEEN 1 AND 120),
  card_source text NOT NULL CHECK (card_source IN (
    'constructed', 'booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed'
  )),
  tournament_structure text NOT NULL CHECK (tournament_structure IN (
    'single_match', 'swiss', 'single_elimination', 'round_robin', 'multiplayer_pods'
  )),
  table_profile_revision_id uuid NOT NULL REFERENCES app.table_profile_revision(id) ON DELETE RESTRICT,
  format_id uuid REFERENCES app.format(id) ON DELETE RESTRICT,
  commander_bracket smallint CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5),
  cube_revision_id uuid REFERENCES app.cube_revision(id) ON DELETE RESTRICT,
  limited_ownership text NOT NULL DEFAULT 'open_free'
    CHECK (limited_ownership IN ('keeper', 'host_keeps_all', 'system_phantom', 'open_free')),
  pack_funding_mode text NOT NULL DEFAULT 'none'
    CHECK (pack_funding_mode IN ('none', 'player_funded', 'host_funded')),
  required_sealed_product_id uuid REFERENCES app.sealed_product(id) ON DELETE RESTRICT,
  required_product_qty smallint NOT NULL DEFAULT 0 CHECK (required_product_qty BETWEEN 0 AND 12),
  target_seats smallint NOT NULL CHECK (target_seats BETWEEN 2 AND 128),
  min_seats smallint NOT NULL CHECK (min_seats BETWEEN 2 AND 128),
  total_rounds smallint NOT NULL DEFAULT 1 CHECK (total_rounds BETWEEN 1 AND 16),
  current_round smallint NOT NULL DEFAULT 0 CHECK (current_round >= 0),
  allow_ai_bots boolean NOT NULL DEFAULT false,
  allow_custom_cards boolean NOT NULL DEFAULT false,
  share_host_decks boolean NOT NULL DEFAULT false,
  planechase_enabled boolean NOT NULL DEFAULT false,
  range_of_influence smallint CHECK (range_of_influence IS NULL OR range_of_influence BETWEEN 1 AND 5),
  is_two_headed_giant boolean NOT NULL DEFAULT false,
  is_ranked boolean NOT NULL DEFAULT false,
  entry_product_unit_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (entry_product_unit_coins >= 0 AND scale(entry_product_unit_coins) = 0),
  prize_fee_per_player_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (prize_fee_per_player_coins >= 0 AND scale(prize_fee_per_player_coins) = 0),
  host_extra_fee_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (host_extra_fee_coins >= 0 AND scale(host_extra_fee_coins) = 0),
  system_entry_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (system_entry_coins >= 0 AND scale(system_entry_coins) = 0),
  system_burn_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (system_burn_coins >= 0 AND scale(system_burn_coins) = 0),
  spectator_delay_seconds integer NOT NULL DEFAULT 240 CHECK (spectator_delay_seconds BETWEEN 0 AND 900),
  organizer_zero_delay boolean NOT NULL DEFAULT false,
  state text NOT NULL DEFAULT 'lobby' CHECK (state IN (
    'scheduled', 'lobby', 'drafting', 'deckbuilding', 'running', 'completed', 'canceled'
  )),
  starts_at timestamptz,
  lobby_expires_at timestamptz,
  invite_code text CHECK (invite_code IS NULL OR length(btrim(invite_code)) BETWEEN 6 AND 64),
  host_funding_hold_id uuid REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  trophy_title text CHECK (trophy_title IS NULL OR length(btrim(trophy_title)) BETWEEN 1 AND 120),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  started_at timestamptz,
  completed_at timestamptz,
  CHECK ((origin = 'player' AND host_account_id IS NOT NULL) OR (origin <> 'player' AND host_account_id IS NULL)),
  CHECK (min_seats <= target_seats),
  CHECK (NOT (play_mode = 'open' AND host_extra_fee_coins > 0)),
  CHECK (NOT (play_mode = 'collection' AND (allow_custom_cards OR share_host_decks))),
  CHECK (NOT (is_ranked AND (origin = 'player' OR play_mode <> 'collection'))),
  CHECK (NOT (origin <> 'player' AND allow_ai_bots)),
  CHECK (NOT (card_source IN ('cube_draft', 'cube_sealed') AND cube_revision_id IS NULL)),
  CHECK (NOT (card_source = 'constructed' AND format_id IS NULL))
);

CREATE UNIQUE INDEX event_active_spectator_host_uniq
  ON app.event (host_account_id)
  WHERE host_account_id IS NOT NULL
    AND host_is_spectator
    AND state IN ('lobby', 'drafting', 'deckbuilding', 'running');

CREATE INDEX event_lobby_expiry_idx
  ON app.event (lobby_expires_at)
  WHERE state = 'lobby' AND lobby_expires_at IS NOT NULL;

CREATE INDEX event_state_created_idx
  ON app.event (state, created_at DESC);

CREATE TABLE app.event_participant (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  seat_index smallint NOT NULL CHECK (seat_index >= 0),
  pod_index smallint NOT NULL DEFAULT 0 CHECK (pod_index >= 0),
  team_ref text CHECK (team_ref IS NULL OR length(btrim(team_ref)) BETWEEN 1 AND 32),
  account_id uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  controller_kind text NOT NULL CHECK (controller_kind IN ('human', 'ai')),
  sponsor_account_id uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  ai_tier text CHECK (ai_tier IS NULL OR ai_tier IN ('normal', 'advanced')),
  deck_revision_id uuid REFERENCES app.deck_revision(id) ON DELETE RESTRICT,
  owned_packs_used smallint NOT NULL DEFAULT 0 CHECK (owned_packs_used >= 0),
  entry_hold_id uuid REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  match_points integer NOT NULL DEFAULT 0 CHECK (match_points >= 0),
  matches_played smallint NOT NULL DEFAULT 0 CHECK (matches_played >= 0),
  game_wins smallint NOT NULL DEFAULT 0 CHECK (game_wins >= 0),
  game_losses smallint NOT NULL DEFAULT 0 CHECK (game_losses >= 0),
  consecutive_no_shows smallint NOT NULL DEFAULT 0 CHECK (consecutive_no_shows >= 0),
  auto_pick_mode boolean NOT NULL DEFAULT false,
  dropped boolean NOT NULL DEFAULT false,
  active_commitment boolean NOT NULL DEFAULT true,
  final_rank smallint CHECK (final_rank IS NULL OR final_rank >= 1),
  payout_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  joined_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, seat_index),
  CHECK (
    (controller_kind = 'human' AND account_id IS NOT NULL AND ai_tier IS NULL)
    OR (controller_kind = 'ai' AND account_id IS NULL AND sponsor_account_id IS NOT NULL AND ai_tier IS NOT NULL)
  ),
  CHECK (NOT (dropped AND active_commitment))
);

CREATE UNIQUE INDEX event_participant_event_account_uniq
  ON app.event_participant (event_id, account_id)
  WHERE account_id IS NOT NULL;

CREATE UNIQUE INDEX event_participant_one_active_event_uniq
  ON app.event_participant (account_id)
  WHERE account_id IS NOT NULL AND active_commitment AND NOT dropped;

CREATE UNIQUE INDEX event_participant_final_rank_uniq
  ON app.event_participant (event_id, final_rank)
  WHERE final_rank IS NOT NULL;

CREATE TABLE app.event_prize_slot (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  target_rank smallint NOT NULL CHECK (target_rank >= 1),
  source_kind text NOT NULL CHECK (source_kind IN ('host_asset', 'supply_purchase', 'system_coin_pool')),
  asset_definition_id uuid REFERENCES app.asset_definition(id) ON DELETE RESTRICT,
  sealed_product_id uuid REFERENCES app.sealed_product(id) ON DELETE RESTRICT,
  quantity integer NOT NULL CHECK (quantity >= 1),
  host_hold_id uuid REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  supply_reservation_id uuid REFERENCES app.event_supply_reservation(id) ON DELETE RESTRICT,
  awarded_participant_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  disposition text NOT NULL DEFAULT 'pending' CHECK (disposition IN (
    'pending', 'awarded_to_human', 'eaten_by_bot', 'forfeited_retired', 'released'
  )),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  resolved_at timestamptz,
  CHECK (
    (source_kind = 'host_asset' AND asset_definition_id IS NOT NULL)
    OR (source_kind = 'supply_purchase' AND sealed_product_id IS NOT NULL)
    OR (source_kind = 'system_coin_pool')
  )
);

CREATE INDEX event_prize_slot_event_rank_idx
  ON app.event_prize_slot (event_id, target_rank);

CREATE TABLE app.event_draft_pick (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  participant_id uuid NOT NULL REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  pack_number smallint NOT NULL CHECK (pack_number >= 1),
  pick_number smallint NOT NULL CHECK (pick_number >= 1),
  card_definition_id uuid REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  custom_card_revision_id uuid REFERENCES app.custom_card_revision(id) ON DELETE RESTRICT,
  was_auto_picked boolean NOT NULL DEFAULT false,
  was_burned boolean NOT NULL DEFAULT false,
  picked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, participant_id, pack_number, pick_number),
  CHECK ((card_definition_id IS NOT NULL) <> (custom_card_revision_id IS NOT NULL))
);

CREATE TABLE app.event_card_pool (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  participant_id uuid NOT NULL REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  card_definition_id uuid REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  printing_id uuid REFERENCES app.printing(id) ON DELETE RESTRICT,
  custom_card_revision_id uuid REFERENCES app.custom_card_revision(id) ON DELETE RESTRICT,
  quantity smallint NOT NULL DEFAULT 1 CHECK (quantity BETWEEN 1 AND 99),
  source_kind text NOT NULL DEFAULT 'draft' CHECK (source_kind IN ('draft', 'sealed', 'cube')),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK ((card_definition_id IS NOT NULL) <> (custom_card_revision_id IS NOT NULL))
);

CREATE INDEX event_card_pool_participant_idx
  ON app.event_card_pool (event_id, participant_id);

CREATE TABLE app.event_pairing (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  round_number smallint NOT NULL CHECK (round_number >= 1),
  table_number smallint NOT NULL CHECK (table_number >= 1),
  participant_a_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  participant_b_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  team_a_ref text,
  team_b_ref text,
  is_bye boolean NOT NULL DEFAULT false,
  match_id uuid REFERENCES app.match(id) ON DELETE RESTRICT,
  checkin_deadline_at timestamptz,
  a_checked_in_at timestamptz,
  b_checked_in_at timestamptz,
  state text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'checkin', 'active', 'completed', 'canceled')),
  winner_participant_id uuid REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  winner_team_ref text,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  completed_at timestamptz,
  UNIQUE (event_id, round_number, table_number)
);

CREATE TABLE app.event_pod_seat (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE RESTRICT,
  round_number smallint NOT NULL CHECK (round_number >= 1),
  pod_number smallint NOT NULL CHECK (pod_number >= 1),
  seat_position smallint NOT NULL CHECK (seat_position BETWEEN 0 AND 5),
  participant_id uuid NOT NULL REFERENCES app.event_participant(id) ON DELETE RESTRICT,
  match_id uuid REFERENCES app.match(id) ON DELETE RESTRICT,
  points_awarded smallint NOT NULL DEFAULT 0 CHECK (points_awarded IN (0, 1, 5)),
  is_final_pod boolean NOT NULL DEFAULT false,
  checked_in_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, round_number, pod_number, seat_position),
  UNIQUE (event_id, round_number, participant_id)
);

-- Link app.match to unified event / pairing without creating circular non-null FKs.
ALTER TABLE app.match
  ADD COLUMN IF NOT EXISTS event_id uuid REFERENCES app.event(id) ON DELETE RESTRICT,
  ADD COLUMN IF NOT EXISTS event_pairing_id uuid REFERENCES app.event_pairing(id) ON DELETE RESTRICT;

GRANT SELECT (event_id, event_pairing_id) ON app.match TO authenticated, service_role;

-- ---------------------------------------------------------------------------
-- 4. RLS Helper Functions & Strict Policies (Including Blind Pod Protection)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.is_event_participant(p_event_id uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id
      AND ep.account_id = app.current_account_id()
  )
$$;

CREATE OR REPLACE FUNCTION app.is_blind_event_draft(p_event_id uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.id = p_event_id
      AND e.play_mode = 'collection'
      AND e.card_source IN ('booster_draft', 'cube_draft')
      AND (e.origin <> 'player' OR e.visibility = 'open')
      AND e.state IN ('scheduled', 'lobby', 'drafting', 'canceled')
  )
$$;

REVOKE ALL ON FUNCTION app.is_event_participant(uuid), app.is_blind_event_draft(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.is_event_participant(uuid), app.is_blind_event_draft(uuid) TO authenticated;

-- RLS on app.event
ALTER TABLE app.event ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, origin, schedule_occurrence_key, host_account_id, host_is_spectator,
  play_mode, visibility, title, flight_label, card_source, tournament_structure,
  table_profile_revision_id, format_id, commander_bracket, cube_revision_id,
  limited_ownership, pack_funding_mode, required_sealed_product_id, required_product_qty,
  target_seats, min_seats, total_rounds, current_round,
  allow_ai_bots, allow_custom_cards, share_host_decks, planechase_enabled,
  range_of_influence, is_two_headed_giant, is_ranked,
  entry_product_unit_coins, prize_fee_per_player_coins, host_extra_fee_coins,
  system_entry_coins, system_burn_coins, spectator_delay_seconds, organizer_zero_delay,
  state, starts_at, lobby_expires_at, trophy_title, created_at, started_at, completed_at
) ON app.event TO authenticated;
GRANT SELECT ON app.event TO service_role;

CREATE POLICY event_read ON app.event
  FOR SELECT TO authenticated
  USING (
    visibility = 'open'
    OR host_account_id = (SELECT app.current_account_id())
    OR app.is_event_participant(id)
  );

-- RLS on app.event_participant (preserves blind pods for open/scheduled Collection drafts)
ALTER TABLE app.event_participant ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_participant FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_participant FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, seat_index, pod_index, team_ref, account_id, controller_kind,
  sponsor_account_id, ai_tier, deck_revision_id, owned_packs_used,
  match_points, matches_played, game_wins, game_losses, consecutive_no_shows,
  auto_pick_mode, dropped, active_commitment, final_rank, joined_at
) ON app.event_participant TO authenticated;
GRANT SELECT ON app.event_participant TO service_role;

CREATE POLICY event_participant_read ON app.event_participant
  FOR SELECT TO authenticated
  USING (
    account_id = (SELECT app.current_account_id())
    OR (
      NOT app.is_blind_event_draft(event_id)
      AND EXISTS (
        SELECT 1 FROM app.event e
        WHERE e.id = event_participant.event_id
          AND (
            e.visibility = 'open'
            OR e.host_account_id = (SELECT app.current_account_id())
            OR app.is_event_participant(e.id)
          )
      )
    )
  );

-- RLS on app.event_prize_slot
ALTER TABLE app.event_prize_slot ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_prize_slot FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_prize_slot FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, target_rank, source_kind, asset_definition_id, sealed_product_id,
  quantity, awarded_participant_id, disposition, created_at, resolved_at
) ON app.event_prize_slot TO authenticated;
GRANT SELECT ON app.event_prize_slot TO service_role;

CREATE POLICY event_prize_slot_read ON app.event_prize_slot
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.id = event_prize_slot.event_id
      AND (
        e.visibility = 'open'
        OR e.host_account_id = (SELECT app.current_account_id())
        OR app.is_event_participant(e.id)
      )
  ));

-- RLS on app.event_draft_pick (strictly own picks only)
ALTER TABLE app.event_draft_pick ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_draft_pick FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_draft_pick FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, participant_id, pack_number, pick_number,
  card_definition_id, printing_id, custom_card_revision_id,
  was_auto_picked, was_burned, picked_at
) ON app.event_draft_pick TO authenticated;
GRANT SELECT ON app.event_draft_pick TO service_role;

CREATE POLICY own_event_draft_pick_read ON app.event_draft_pick
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.id = event_draft_pick.participant_id
      AND ep.account_id = (SELECT app.current_account_id())
  ));

-- RLS on app.event_card_pool (strictly own pool only)
ALTER TABLE app.event_card_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_card_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_card_pool FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, participant_id, card_definition_id, printing_id,
  custom_card_revision_id, quantity, source_kind, created_at
) ON app.event_card_pool TO authenticated;
GRANT SELECT ON app.event_card_pool TO service_role;

CREATE POLICY own_event_card_pool_read ON app.event_card_pool
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.id = event_card_pool.participant_id
      AND ep.account_id = (SELECT app.current_account_id())
  ));

-- RLS on app.event_pairing
ALTER TABLE app.event_pairing ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_pairing FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_pairing FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, round_number, table_number, participant_a_id, participant_b_id,
  team_a_ref, team_b_ref, is_bye, match_id, checkin_deadline_at,
  a_checked_in_at, b_checked_in_at, state, winner_participant_id, winner_team_ref,
  created_at, completed_at
) ON app.event_pairing TO authenticated;
GRANT SELECT ON app.event_pairing TO service_role;

CREATE POLICY event_pairing_read ON app.event_pairing
  FOR SELECT TO authenticated
  USING (EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.id = event_pairing.event_id
      AND (
        e.visibility = 'open'
        OR e.host_account_id = (SELECT app.current_account_id())
        OR app.is_event_participant(e.id)
      )
  ));

-- RLS on app.event_pod_seat
ALTER TABLE app.event_pod_seat ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_pod_seat FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_pod_seat FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, event_id, round_number, pod_number, seat_position, participant_id,
  match_id, points_awarded, is_final_pod, checked_in_at, created_at
) ON app.event_pod_seat TO authenticated;
GRANT SELECT ON app.event_pod_seat TO service_role;

CREATE POLICY event_pod_seat_read ON app.event_pod_seat
  FOR SELECT TO authenticated
  USING (
    NOT app.is_blind_event_draft(event_id)
    AND EXISTS (
      SELECT 1 FROM app.event e
      WHERE e.id = event_pod_seat.event_id
        AND (
          e.visibility = 'open'
          OR e.host_account_id = (SELECT app.current_account_id())
          OR app.is_event_participant(e.id)
        )
    )
  );

-- ---------------------------------------------------------------------------
-- 5. Internal Helper: Account 1-Active-Event Check & 6 Orthogonal Matrix Rules
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.account_has_active_sync_event(p_account uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1 FROM app.event_participant ep
    JOIN app.event e ON e.id = ep.event_id
    WHERE ep.account_id = p_account
      AND ep.active_commitment
      AND NOT ep.dropped
      AND e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
  )
  OR EXISTS (
    SELECT 1 FROM app.event e
    WHERE e.host_account_id = p_account
      AND e.host_is_spectator
      AND e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
  )
$$;

REVOKE ALL ON FUNCTION app.account_has_active_sync_event(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- ---------------------------------------------------------------------------
-- 6. Canonical Atomic RPCs (Fixed Global Lock Hierarchy)
-- ---------------------------------------------------------------------------

-- 6.1 Create Event Lobby
CREATE OR REPLACE FUNCTION app.create_event_lobby(p_params jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_play_mode text;
  v_visibility text;
  v_title text;
  v_card_source text;
  v_structure text;
  v_profile_id uuid;
  v_profile app.table_profile_revision;
  v_format_id uuid;
  v_commander_bracket smallint;
  v_cube_rev_id uuid;
  v_cube_mode text;
  v_cube_cards integer;
  v_cube_custom boolean;
  v_cube_sealed timestamptz;
  v_limited_ownership text;
  v_pack_funding_mode text;
  v_req_prod_id uuid;
  v_req_prod_qty smallint;
  v_target_seats smallint;
  v_total_rounds smallint;
  v_allow_ai boolean;
  v_allow_custom boolean;
  v_share_decks boolean;
  v_planechase boolean;
  v_roi smallint;
  v_is_2hg boolean;
  v_host_is_spectator boolean;
  v_host_team_ref text;
  v_host_deck_rev_id uuid;
  v_host_owned_packs smallint := 0;
  v_entry_pool_id uuid;
  v_entry_unit_coins numeric(78,0);
  v_prize_fee_coins numeric(78,0);
  v_host_extra_fee numeric(78,0);
  v_spectator_delay integer;
  v_org_zero_delay boolean;
  v_is_restricted boolean;
  v_event_id uuid;
  v_invite_code text := NULL;
  v_expires_at timestamptz := clock_timestamp() + interval '30 minutes';
  v_prize_slots jsonb;
  v_slot jsonb;
  v_slot_rank smallint;
  v_slot_kind text;
  v_slot_asset_def uuid;
  v_slot_sealed_id uuid;
  v_slot_pool_id uuid;
  v_slot_qty integer;
  v_slot_res jsonb;
  v_slot_res_id uuid;
  v_slot_quote numeric(78,0);
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  v_all_pool_ids uuid[] := ARRAY[]::uuid[];
  v_all_inv_ids uuid[] := ARRAY[]::uuid[];
  v_host_owner_id uuid;
  v_coin_def uuid;
  v_coin_inv uuid;
  v_pack_def uuid;
  v_pack_inv uuid;
  v_inv_id uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_host_part_id uuid;
  v_host_entry_hold_id uuid;
  v_host_funding_hold_id uuid;
  v_host_seat_owned smallint := 0;
  v_host_seat_missing smallint := 0;
  v_host_seat_entry_coins numeric(78,0) := 0;
  v_host_seat_total_coins numeric(78,0) := 0;
  v_funded_total_req integer := 0;
  v_funded_owned integer := 0;
  v_funded_missing integer := 0;
  v_funded_coins numeric(78,0) := 0;
  v_rem integer;
  v_chunk integer;
  v_res jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_params IS NULL OR jsonb_typeof(p_params) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'event payload must be an object'));
  END IF;

  -- Serialize per-account active-event check cleanly.
  PERFORM pg_advisory_xact_lock(hashtextextended('active_event_account:' || actor::text, 0));
  IF app.account_has_active_sync_event(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event'));
  END IF;

  BEGIN
    v_play_mode := coalesce(p_params->>'playMode', 'open');
    v_visibility := coalesce(p_params->>'visibility', 'open');
    v_title := btrim(coalesce(p_params->>'title', ''));
    v_card_source := coalesce(p_params->>'cardSource', 'constructed');
    v_structure := coalesce(p_params->>'tournamentStructure', 'single_match');
    v_profile_id := (p_params->>'tableProfileRevisionId')::uuid;
    v_format_id := NULLIF(p_params->>'formatId', '')::uuid;
    v_commander_bracket := NULLIF(p_params->>'commanderBracket', '')::smallint;
    v_cube_rev_id := NULLIF(p_params->>'cubeRevisionId', '')::uuid;
    v_limited_ownership := coalesce(
      p_params->>'limitedOwnership',
      CASE WHEN v_play_mode = 'open' THEN 'open_free' ELSE 'keeper' END
    );
    v_pack_funding_mode := coalesce(p_params->>'packFundingMode', 'none');
    v_req_prod_id := NULLIF(p_params->>'requiredSealedProductId', '')::uuid;
    v_req_prod_qty := coalesce((p_params->>'requiredProductQty')::smallint, 0);
    v_target_seats := coalesce((p_params->>'targetSeats')::smallint, 2);
    v_total_rounds := coalesce((p_params->>'totalRounds')::smallint, 1);
    v_allow_ai := coalesce((p_params->>'allowAiBots')::boolean, false);
    v_allow_custom := coalesce((p_params->>'allowCustomCards')::boolean, false);
    v_share_decks := coalesce((p_params->>'shareHostDecks')::boolean, false);
    v_planechase := coalesce((p_params->>'planechaseEnabled')::boolean, false);
    v_roi := NULLIF(p_params->>'rangeOfInfluence', '')::smallint;
    v_host_is_spectator := coalesce((p_params->>'hostIsSpectator')::boolean, false);
    v_host_team_ref := NULLIF(btrim(coalesce(p_params->>'hostTeamRef', '')), '');
    v_host_deck_rev_id := NULLIF(p_params->>'hostDeckRevisionId', '')::uuid;
    v_host_owned_packs := greatest(0, coalesce((p_params->>'hostOwnedPacksToUse')::smallint, 0));
    v_entry_pool_id := NULLIF(p_params->>'poolId', '')::uuid;
    v_entry_unit_coins := coalesce((p_params->>'entryProductUnitCoins')::numeric(78,0), 0);
    v_prize_fee_coins := coalesce((p_params->>'prizeFeePerPlayerCoins')::numeric(78,0), 0);
    v_host_extra_fee := coalesce((p_params->>'hostExtraFeeCoins')::numeric(78,0), 0);
    v_spectator_delay := coalesce((p_params->>'spectatorDelaySeconds')::integer, 240);
    v_org_zero_delay := coalesce((p_params->>'organizerZeroDelay')::boolean, false);
    v_prize_slots := coalesce(p_params->'prizeSlots', '[]'::jsonb);
  EXCEPTION
    WHEN invalid_text_representation OR numeric_value_out_of_range THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event parameter type'));
  END;

  IF v_play_mode NOT IN ('open', 'collection')
     OR v_visibility NOT IN ('open', 'friends_only', 'invite_only')
     OR length(v_title) NOT BETWEEN 1 AND 160
     OR v_card_source NOT IN ('constructed', 'booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed')
     OR v_structure NOT IN ('single_match', 'swiss', 'single_elimination', 'round_robin', 'multiplayer_pods')
     OR v_profile_id IS NULL
     OR v_target_seats NOT BETWEEN 2 AND 128
     OR v_total_rounds NOT BETWEEN 1 AND 16
     OR v_entry_unit_coins < 0 OR v_prize_fee_coins < 0 OR v_host_extra_fee < 0
     OR jsonb_typeof(v_prize_slots) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('params', 'invalid event configuration'));
  END IF;

  IF v_play_mode = 'open' AND (v_host_extra_fee > 0 OR v_prize_fee_coins > 0 OR v_entry_unit_coins > 0) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('fees', 'open play events must be free to enter'));
  END IF;

  -- Enforce 6 orthogonal matrix rules from declarative table_profile_revision capabilities.
  SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile unavailable'));
  END IF;

  -- Rule 1: Hard runtime gate.
  IF NOT v_profile.engine_supported THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'table profile is not supported by the rules engine'));
  END IF;

  -- Rule 2: Structure x Profile.
  IF v_structure = 'single_match' THEN
    IF v_target_seats < v_profile.min_seats_per_match OR v_target_seats > v_profile.max_seats_per_match THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats outside profile seat bounds'));
    END IF;
    IF (v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0)
       OR (v_profile.entry_unit = 'team_3' AND (v_target_seats % 3) <> 0) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'targetSeats must be divisible by team size'));
    END IF;
  ELSIF v_structure IN ('swiss', 'single_elimination', 'round_robin') THEN
    IF NOT v_profile.allows_multi_round OR v_profile.sides_per_match IS DISTINCT FROM 2 OR v_profile.is_asymmetric_roles THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'table profile does not support two-sided multi-round tournaments'));
    END IF;
    IF v_profile.entry_unit = 'team_2' AND (v_target_seats % 2) <> 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', '2HG tournament seats must be even'));
    END IF;
  ELSIF v_structure = 'multiplayer_pods' THEN
    IF NOT v_profile.allows_multi_round OR v_profile.entry_unit <> 'solo' OR v_profile.sides_per_match IS NOT NULL OR v_profile.is_asymmetric_roles OR v_target_seats < 4 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('structure', 'multiplayer_pods requires a solo FFA profile with at least 4 seats'));
    END IF;
  END IF;

  v_is_2hg := (v_profile.entry_unit = 'team_2');

  -- Rule 3: Team ref required for team profiles when host is seated.
  IF NOT v_host_is_spectator AND v_profile.entry_unit IN ('team_2', 'team_3') AND v_host_team_ref IS NULL THEN
    v_host_team_ref := 'team_a';
  END IF;

  -- Rule 4 & 5: Modifiers and Card Source gating.
  IF v_planechase AND NOT v_profile.supports_planechase THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('planechase', 'table profile does not support planechase'));
  END IF;
  IF v_roi IS NOT NULL AND (NOT v_profile.supports_roi OR v_target_seats < 4) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rangeOfInfluence', 'range of influence requires a supported 4+ seat profile'));
  END IF;
  IF (v_allow_custom OR v_share_decks) THEN
    IF v_play_mode <> 'open' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('customCards', 'custom cards and shared host decks require open play'));
    END IF;
    IF NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  IF v_card_source = 'constructed' AND v_format_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('formatId', 'constructed events require a formatId'));
  END IF;

  IF v_card_source IN ('cube_draft', 'cube_sealed') THEN
    IF v_cube_rev_id IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube events require a sealed cubeRevisionId'));
    END IF;
    SELECT c.mode, r.card_count, r.has_custom_cards, r.sealed_at
    INTO v_cube_mode, v_cube_cards, v_cube_custom, v_cube_sealed
    FROM app.cube_revision r
    JOIN app.cube c ON c.id = r.cube_id
    WHERE r.id = v_cube_rev_id AND c.account_id = actor AND c.archived_at IS NULL;
    IF v_cube_mode IS NULL OR v_cube_sealed IS NULL OR v_cube_mode <> v_play_mode OR v_cube_cards < 180 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('cubeRevisionId', 'cube revision must be owned, sealed, mode-matched, and at least 180 cards'));
    END IF;
    IF v_cube_custom AND NOT app.account_has_custom_cards_access(actor) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  -- Enforce trade_restricted host rules (A4): no host_asset prizes, host_extra_fee_coins = 0.
  v_is_restricted := app.account_trade_restricted(actor);
  IF v_is_restricted AND v_host_extra_fee > 0 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('tradeRestricted', 'trade_restricted hosts cannot charge an extra coin fee'));
  END IF;

  FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
    v_slot_kind := v_slot->>'sourceKind';
    IF v_slot_kind = 'system_coin_pool' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'player-hosted events cannot pay coin prizes'));
    END IF;
    IF v_slot_kind NOT IN ('host_asset', 'supply_purchase') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'invalid prize slot sourceKind'));
    END IF;
    IF v_is_restricted AND v_slot_kind = 'host_asset' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('tradeRestricted', 'trade_restricted hosts cannot fund prizes from host inventory'));
    END IF;
    IF v_play_mode = 'open' AND v_slot_kind = 'supply_purchase' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'open play events only support host_asset prizes'));
    END IF;
    IF v_slot_kind = 'supply_purchase' THEN
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      IF v_slot_pool_id IS NULL OR v_slot_sealed_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('prizeSlots', 'supply_purchase prize slots require poolId and sealedProductId'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_slot_pool_id);
    END IF;
  END LOOP;

  -- Resolve entry supply pool if host_funded or seated player_funded needs Supply packs.
  IF v_play_mode = 'collection' AND v_req_prod_qty > 0 AND v_req_prod_id IS NOT NULL THEN
    IF v_pack_funding_mode = 'host_funded' THEN
      v_funded_total_req := v_target_seats::integer * v_req_prod_qty::integer;
      v_funded_owned := least(v_funded_total_req, v_host_owned_packs::integer);
      v_funded_missing := v_funded_total_req - v_funded_owned;
    ELSIF v_pack_funding_mode = 'player_funded' AND NOT v_host_is_spectator THEN
      v_host_seat_owned := least(v_req_prod_qty, v_host_owned_packs);
      v_host_seat_missing := v_req_prod_qty - v_host_seat_owned;
    END IF;

    IF v_funded_missing > 0 OR v_host_seat_missing > 0 THEN
      IF v_entry_pool_id IS NULL THEN
        SELECT p.id INTO v_entry_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = v_req_prod_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_entry_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for required pack'));
      END IF;
      v_all_pool_ids := array_append(v_all_pool_ids, v_entry_pool_id);
    END IF;
  END IF;

  IF v_visibility = 'invite_only' THEN
    v_invite_code := substr(md5(gen_random_uuid()::text || ':' || actor::text), 1, 12);
  END IF;

  INSERT INTO app.event (
    origin, host_account_id, host_is_spectator, play_mode, visibility, title,
    card_source, tournament_structure, table_profile_revision_id,
    format_id, commander_bracket, cube_revision_id,
    limited_ownership, pack_funding_mode, required_sealed_product_id, required_product_qty,
    target_seats, min_seats, total_rounds,
    allow_ai_bots, allow_custom_cards, share_host_decks,
    planechase_enabled, range_of_influence, is_two_headed_giant, is_ranked,
    entry_product_unit_coins, prize_fee_per_player_coins, host_extra_fee_coins,
    spectator_delay_seconds, organizer_zero_delay,
    state, lobby_expires_at, invite_code
  ) VALUES (
    'player', actor, v_host_is_spectator, v_play_mode, v_visibility, v_title,
    v_card_source, v_structure, v_profile_id,
    v_format_id, v_commander_bracket, v_cube_rev_id,
    v_limited_ownership, v_pack_funding_mode, v_req_prod_id, v_req_prod_qty,
    v_target_seats, v_target_seats, v_total_rounds,
    v_allow_ai, v_allow_custom, v_share_decks,
    v_planechase, v_roi, v_is_2hg, false,
    v_entry_unit_coins, v_prize_fee_coins, v_host_extra_fee,
    v_spectator_delay, v_org_zero_delay,
    'lobby', v_expires_at, v_invite_code
  ) RETURNING id INTO v_event_id;

  -- Lock 2: Lock all affected set_supply_pool rows strictly ORDER BY id before any inventory_asset.
  IF cardinality(v_all_pool_ids) > 0 THEN
    PERFORM id FROM app.set_supply_pool
    WHERE id = ANY(v_all_pool_ids)
    ORDER BY id FOR UPDATE;
  END IF;

  -- Ensure all required host inventory_asset rows exist, then lock ALL strictly ORDER BY id (Lock 3).
  SELECT id INTO v_host_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  SELECT id INTO v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';

  IF v_host_owner_id IS NOT NULL THEN
    IF v_coin_def IS NOT NULL AND (
      v_prize_fee_coins > 0 OR v_funded_missing > 0 OR v_host_seat_missing > 0
      OR EXISTS (SELECT 1 FROM jsonb_array_elements(v_prize_slots) el WHERE el->>'sourceKind' = 'supply_purchase')
    ) THEN
      v_coin_inv := app.ensure_inventory(v_host_owner_id, v_coin_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_coin_inv);
    END IF;

    IF (v_funded_owned > 0 OR v_host_seat_owned > 0) AND v_req_prod_id IS NOT NULL THEN
      v_pack_def := app.ensure_sealed_product_asset(v_req_prod_id);
      v_pack_inv := app.ensure_inventory(v_host_owner_id, v_pack_def);
      v_all_inv_ids := array_append(v_all_inv_ids, v_pack_inv);
    END IF;

    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      IF v_slot->>'sourceKind' = 'host_asset' THEN
        v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
        IF v_slot_asset_def IS NOT NULL THEN
          v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
          v_all_inv_ids := array_append(v_all_inv_ids, v_inv_id);
        END IF;
      END IF;
    END LOOP;

    IF cardinality(v_all_inv_ids) > 0 THEN
      PERFORM id FROM app.inventory_asset
      WHERE id = ANY(v_all_inv_ids)
      ORDER BY id FOR UPDATE;
    END IF;
  END IF;

  -- Escrow prize slots (`host_asset` and escrow-backed `supply_purchase`).
  IF jsonb_array_length(v_prize_slots) > 0 THEN
    FOR v_slot IN SELECT * FROM jsonb_array_elements(v_prize_slots) LOOP
      v_slot_rank := (v_slot->>'targetRank')::smallint;
      v_slot_kind := v_slot->>'sourceKind';
      v_slot_asset_def := NULLIF(v_slot->>'assetDefinitionId', '')::uuid;
      v_slot_sealed_id := NULLIF(v_slot->>'sealedProductId', '')::uuid;
      v_slot_pool_id := NULLIF(v_slot->>'poolId', '')::uuid;
      v_slot_qty := (v_slot->>'quantity')::integer;
      v_hold_id := NULL;
      v_slot_res_id := NULL;

      IF v_slot_rank IS NULL OR v_slot_rank < 1 OR v_slot_rank > v_target_seats
         OR v_slot_qty IS NULL OR v_slot_qty < 1 THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid prize slot rank or quantity';
      END IF;

      IF v_slot_kind = 'host_asset' THEN
        IF v_host_owner_id IS NULL OR v_slot_asset_def IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'host_asset prize requires active owner and assetDefinitionId';
        END IF;
        v_inv_id := app.ensure_inventory(v_host_owner_id, v_slot_asset_def);
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_slot_asset_def, 'quantity', v_slot_qty::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient host inventory for prize slot';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_inv_id, v_slot_qty);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      ELSIF v_slot_kind = 'supply_purchase' THEN
        IF v_host_owner_id IS NULL OR v_coin_inv IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'active host coin inventory required for supply_purchase prize';
        END IF;
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_slot_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_slot_sealed_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool or sealed product unavailable for prize slot';
        END IF;
        v_slot_quote := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_slot_qty,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_slot_quote IS NULL OR v_slot_quote <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for prize slot';
        END IF;
        IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_slot_quote::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins to escrow supply_purchase prize';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_prize_hold', v_event_id::text || ':supply_rank:' || v_slot_rank::text || ':' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_prize', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_hold_id;

        INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
        VALUES (v_hold_id, v_coin_inv, v_slot_quote);

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        v_slot_res := app.reserve_set_supply_units(
          v_slot_pool_id, v_slot_sealed_id, v_event_id, actor, 'prize_pack',
          v_slot_qty, v_hold_id, v_expires_at
        );
        IF v_slot_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_slot_res->'data'->>'stock', v_slot_res->'data'->>'limit', v_slot_res->'data'->>'hold', 'supply prize reservation failed');
        END IF;
        v_slot_res_id := (v_slot_res->'data'->>'reservationId')::uuid;
      END IF;

      INSERT INTO app.event_prize_slot (
        event_id, target_rank, source_kind, asset_definition_id, sealed_product_id,
        quantity, host_hold_id, supply_reservation_id
      ) VALUES (
        v_event_id, v_slot_rank, v_slot_kind, v_slot_asset_def, v_slot_sealed_id,
        v_slot_qty, v_hold_id, v_slot_res_id
      );
    END LOOP;
  END IF;

  -- Escrow host_funded packs upfront for all target_seats (owned packs + Supply reservations).
  IF v_play_mode = 'collection' AND v_pack_funding_mode = 'host_funded' AND v_funded_total_req > 0 THEN
    IF v_host_owner_id IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for host_funded packs';
    END IF;
    IF v_funded_missing > 0 THEN
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host_funded packs';
      END IF;
      v_funded_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        v_funded_missing,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF v_funded_coins IS NULL OR v_funded_coins <= 0 THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host_funded packs';
      END IF;
      IF NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_funded_coins::text))) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available coins for host_funded packs';
      END IF;
    END IF;
    IF v_funded_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_funded_owned::text))) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'not enough available owned packs for host_funded event';
    END IF;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry_hold', v_event_id::text || ':host_funded:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
    RETURNING id INTO v_hold_op;

    INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
    RETURNING id INTO v_host_funding_hold_id;

    IF v_funded_coins > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_coin_inv, v_funded_coins);
    END IF;
    IF v_funded_owned > 0 THEN
      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_host_funding_hold_id, v_pack_inv, v_funded_owned);
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;
    UPDATE app.event SET host_funding_hold_id = v_host_funding_hold_id WHERE id = v_event_id;

    v_rem := v_funded_missing;
    WHILE v_rem > 0 LOOP
      v_chunk := least(v_rem, 72);
      v_res := app.reserve_set_supply_units(
        v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
        v_chunk, v_host_funding_hold_id, v_expires_at
      );
      IF v_res->>'status' <> 'success' THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'limit', v_res->'data'->>'hold', 'host_funded supply reservation failed');
      END IF;
      v_rem := v_rem - v_chunk;
    END LOOP;
  END IF;

  -- Seat the host at seat_index 0 unless host chose non-playing spectator mode.
  -- In Collection Play, escrow host's seat 0 entry packs + prize fee (excluding host_extra_fee_coins).
  IF NOT v_host_is_spectator THEN
    IF v_play_mode = 'collection' THEN
      IF v_host_seat_missing > 0 THEN
        SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_entry_pool_id;
        SELECT * INTO v_sp FROM app.sealed_product WHERE id = v_req_prod_id AND active;
        IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply pool unavailable for host entry packs';
        END IF;
        v_host_seat_entry_coins := app.quote_set_pool_sku_coins(
          v_sp.base_price_coins,
          v_sp.pack_equivalent_units,
          v_host_seat_missing,
          v_pool.starting_pack_units,
          v_pool.remaining_pack_units - v_pool.reserved_pack_units
        );
        IF v_host_seat_entry_coins IS NULL OR v_host_seat_entry_coins <= 0 THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'insufficient supply stock for host entry packs';
        END IF;
      END IF;

      v_host_seat_total_coins := v_host_seat_entry_coins + v_prize_fee_coins;

      IF v_host_seat_total_coins > 0 OR v_host_seat_owned > 0 THEN
        IF v_host_owner_id IS NULL THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'active host asset owner required for seat entry escrow';
        END IF;
        IF v_host_seat_total_coins > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', v_host_seat_total_coins::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available coins for seat entry';
        END IF;
        IF v_host_seat_owned > 0 AND NOT app.bundle_available(v_host_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_pack_def, 'quantity', v_host_seat_owned::text))) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'host does not have enough available owned packs for seat entry';
        END IF;

        INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
        VALUES ('event_entry_hold', v_event_id::text || ':host_seat:' || gen_random_uuid()::text, 'unified_event_create_v1', actor, clock_timestamp(), 'pending')
        RETURNING id INTO v_hold_op;

        INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
        VALUES (v_host_owner_id, 'event_entry', v_event_id::text, 'held', v_hold_op)
        RETURNING id INTO v_host_entry_hold_id;

        IF v_host_seat_total_coins > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_coin_inv, v_host_seat_total_coins);
        END IF;
        IF v_host_seat_owned > 0 THEN
          INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
          VALUES (v_host_entry_hold_id, v_pack_inv, v_host_seat_owned);
        END IF;

        UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

        IF v_host_seat_missing > 0 THEN
          v_res := app.reserve_set_supply_units(
            v_entry_pool_id, v_req_prod_id, v_event_id, actor, 'entry_pack',
            v_host_seat_missing, v_host_entry_hold_id, v_expires_at
          );
          IF v_res->>'status' <> 'success' THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'host entry supply reservation failed');
          END IF;
        END IF;
      END IF;
    END IF;

    INSERT INTO app.event_participant (
      event_id, seat_index, team_ref, account_id, controller_kind,
      deck_revision_id, owned_packs_used, entry_hold_id
    ) VALUES (
      v_event_id, 0, v_host_team_ref, actor, 'human',
      v_host_deck_rev_id, v_host_seat_owned, v_host_entry_hold_id
    ) RETURNING id INTO v_host_part_id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', v_event_id,
      'hostParticipantId', v_host_part_id,
      'inviteCode', v_invite_code,
      'lobbyExpiresAt', to_char(v_expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
EXCEPTION
  WHEN check_violation OR foreign_key_violation OR invalid_parameter_value THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $$;

-- 6.2 Join Event Lobby
CREATE OR REPLACE FUNCTION app.join_event_lobby(
  p_event_id uuid,
  p_team_ref text DEFAULT NULL,
  p_deck_revision_id uuid DEFAULT NULL,
  p_owned_packs_to_use smallint DEFAULT 0,
  p_pool_id uuid DEFAULT NULL,
  p_invite_code text DEFAULT NULL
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
  team_count integer;
  team_cap integer;
  owned_packs smallint := greatest(0, coalesce(p_owned_packs_to_use, 0));
  missing_packs smallint := 0;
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
BEGIN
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

  SELECT * INTO STRICT prof FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count >= ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'event lobby is full'));
  END IF;

  IF prof.entry_unit IN ('team_2', 'team_3') THEN
    IF clean_team IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'teamRef is required for team events'));
    END IF;
    team_cap := CASE WHEN prof.entry_unit = 'team_2' THEN 2 ELSE 3 END;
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

  -- Compute entry packs + prize fee + host extra fee for Collection Play.
  IF ev.play_mode = 'collection' THEN
    IF ev.pack_funding_mode = 'player_funded' AND ev.required_product_qty > 0 AND ev.required_sealed_product_id IS NOT NULL THEN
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

    total_coins := entry_coins + ev.prize_fee_per_player_coins + ev.host_extra_fee_coins;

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
      VALUES (v_owner_id, 'event_entry', p_event_id::text, 'held', v_hold_op)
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
        'missingPacks', missing_packs,
        'entryCoins', entry_coins::text,
        'prizeFeeCoins', ev.prize_fee_per_player_coins::text,
        'hostExtraFeeCoins', ev.host_extra_fee_coins::text,
        'totalCoins', total_coins::text
      )
    )
  );
EXCEPTION
  WHEN unique_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'account already has an active event or seat conflict'));
  WHEN check_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $$;

-- 6.3 Leave Event Lobby (pre-start 100% release)
CREATE OR REPLACE FUNCTION app.leave_event_lobby(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable'));
  END IF;

  IF ev.host_account_id = actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('host', 'host must cancel the lobby instead of leaving'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE event_id = p_event_id AND account_id = actor
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'not seated in this lobby'));
  END IF;

  -- Lock 2: Release supply reservations for this participant
  PERFORM app.release_event_supply_reservations(p_event_id, actor);

  -- Lock 3: Release participant's asset hold (hold_terminal trigger locks inventory_asset ORDER BY id)
  IF part.entry_hold_id IS NOT NULL THEN
    UPDATE app.asset_hold SET state = 'released' WHERE id = part.entry_hold_id AND state = 'held';
  END IF;

  DELETE FROM app.event_participant WHERE id = part.id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('eventId', p_event_id, 'left', true));
END $$;

-- 6.4 Cancel Event Lobby (host pre-start 100% release)
CREATE OR REPLACE FUNCTION app.cancel_event_lobby(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable or caller is not host'));
  END IF;

  -- Lock 2: Release all supply reservations for this event (ordered by pool_id)
  PERFORM app.release_event_supply_reservations(p_event_id, NULL);

  -- Lock 3: Pre-lock all affected inventory_asset rows strictly ORDER BY id
  PERFORM i.id
  FROM app.inventory_asset i
  WHERE EXISTS (
    SELECT 1 FROM app.hold_line hl
    WHERE hl.inventory_asset_id = i.id
      AND hl.hold_id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.host_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
      )
  )
  ORDER BY i.id FOR UPDATE;

  UPDATE app.asset_hold
  SET state = 'released'
  WHERE state = 'held'
    AND id IN (
      SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
      UNION
      SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.host_hold_id IS NOT NULL
      UNION
      SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
    );

  UPDATE app.event_prize_slot
  SET disposition = 'released',
      resolved_at = clock_timestamp()
  WHERE event_id = p_event_id AND disposition = 'pending';

  UPDATE app.event_participant
  SET active_commitment = false
  WHERE event_id = p_event_id AND active_commitment;

  UPDATE app.event
  SET state = 'canceled',
      completed_at = clock_timestamp()
  WHERE id = p_event_id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('eventId', p_event_id, 'state', 'canceled'));
END $$;

-- 6.5 Add AI Bot Seat (Host pays refundable hold for bot's packs/prize share)
CREATE OR REPLACE FUNCTION app.add_event_ai_bot_seat(
  p_event_id uuid,
  p_ai_tier text DEFAULT 'normal',
  p_team_ref text DEFAULT NULL,
  p_pool_id uuid DEFAULT NULL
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
  team_count integer;
  team_cap integer;
  v_pool_id uuid := p_pool_id;
  v_pool app.set_supply_pool;
  v_sp app.sealed_product;
  pack_coins numeric(78,0) := 0;
  bot_total_coins numeric(78,0) := 0;
  v_owner_id uuid;
  v_coin_def uuid;
  v_coin_inv uuid;
  v_hold_op uuid;
  v_hold_id uuid;
  v_res jsonb;
  v_part_id uuid;
  v_quota_limit integer;
  v_quota_unlim boolean;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_ai_tier IS NULL OR p_ai_tier NOT IN ('normal', 'advanced') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('aiTier', 'aiTier must be normal or advanced'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable or caller is not host'));
  END IF;
  IF NOT ev.allow_ai_bots THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ai', 'AI bots are not enabled for this event'));
  END IF;

  IF p_ai_tier = 'advanced' THEN
    SELECT daily_limit, display_unlimited INTO v_quota_limit, v_quota_unlim
    FROM app.ai_daily_quota_for_account(actor);
    IF NOT coalesce(v_quota_unlim, false) AND coalesce(v_quota_limit, 0) <= 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('aiTier', 'advanced AI quota unavailable'));
    END IF;
  END IF;

  SELECT * INTO STRICT prof FROM app.table_profile_revision WHERE id = ev.table_profile_revision_id;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count >= ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'event lobby is full'));
  END IF;

  IF prof.entry_unit IN ('team_2', 'team_3') THEN
    IF clean_team IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'teamRef is required for team events'));
    END IF;
    team_cap := CASE WHEN prof.entry_unit = 'team_2' THEN 2 ELSE 3 END;
    SELECT count(*)::integer INTO team_count
    FROM app.event_participant
    WHERE event_id = p_event_id AND team_ref = clean_team;
    IF team_count >= team_cap THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('teamRef', 'selected team is full'));
    END IF;
  END IF;

  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.target_seats - 1) AS gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.event_participant ep
    WHERE ep.event_id = p_event_id AND ep.seat_index = gs
  )
  ORDER BY gs ASC
  LIMIT 1;

  -- Host covers bot's packs + prize share (host does not pay host_extra_fee_coins to themselves).
  IF ev.play_mode = 'collection' THEN
    IF ev.pack_funding_mode = 'player_funded' AND ev.required_product_qty > 0 AND ev.required_sealed_product_id IS NOT NULL THEN
      IF v_pool_id IS NULL THEN
        SELECT p.id INTO v_pool_id
        FROM app.set_supply_pool p
        JOIN app.sealed_product sp ON upper(sp.set_code) = upper(p.set_code)
        WHERE sp.id = ev.required_sealed_product_id AND p.state = 'active'
        ORDER BY p.created_at DESC
        LIMIT 1;
      END IF;
      IF v_pool_id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'no active supply pool for bot entry packs'));
      END IF;

      -- Lock 2: Supply pool
      SELECT * INTO v_pool FROM app.set_supply_pool WHERE id = v_pool_id FOR UPDATE;
      SELECT * INTO v_sp FROM app.sealed_product WHERE id = ev.required_sealed_product_id AND active;
      IF v_pool.id IS NULL OR v_pool.state <> 'active' OR v_sp.id IS NULL THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'supply pool or sealed product unavailable'));
      END IF;

      pack_coins := app.quote_set_pool_sku_coins(
        v_sp.base_price_coins,
        v_sp.pack_equivalent_units,
        ev.required_product_qty,
        v_pool.starting_pack_units,
        v_pool.remaining_pack_units - v_pool.reserved_pack_units
      );
      IF pack_coins IS NULL OR pack_coins <= 0 THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('stock', 'insufficient supply stock for bot packs'));
      END IF;
    END IF;

    bot_total_coins := pack_coins + ev.prize_fee_per_player_coins;

    IF bot_total_coins > 0 THEN
      SELECT id INTO v_owner_id FROM app.asset_owner WHERE account_id = actor AND state = 'active';
      SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
      v_coin_inv := app.ensure_inventory(v_owner_id, v_coin_def);

      -- Lock 3: Inventory asset
      PERFORM id FROM app.inventory_asset WHERE id = v_coin_inv FOR UPDATE;
      IF NOT app.bundle_available(v_owner_id, jsonb_build_array(jsonb_build_object('assetId', v_coin_def, 'quantity', bot_total_coins::text))) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('coins', 'host does not have enough available coins for AI bot seat'));
      END IF;

      INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES ('event_bot_hold', p_event_id::text || ':bot:' || next_seat::text || ':' || gen_random_uuid()::text, 'unified_event_bot_v1', actor, clock_timestamp(), 'pending')
      RETURNING id INTO v_hold_op;

      INSERT INTO app.asset_hold (owner_id, purpose, commitment_ref, state, operation_id)
      VALUES (v_owner_id, 'event_entry', p_event_id::text, 'held', v_hold_op)
      RETURNING id INTO v_hold_id;

      INSERT INTO app.hold_line (hold_id, inventory_asset_id, quantity)
      VALUES (v_hold_id, v_coin_inv, bot_total_coins);

      UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_hold_op;

      IF pack_coins > 0 THEN
        v_res := app.reserve_set_supply_units(
          v_pool_id,
          ev.required_sealed_product_id,
          p_event_id,
          actor,
          'entry_pack',
          ev.required_product_qty,
          v_hold_id,
          coalesce(ev.lobby_expires_at, clock_timestamp() + interval '30 minutes')
        );
        IF v_res->>'status' <> 'success' THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = coalesce(v_res->'data'->>'stock', v_res->'data'->>'hold', 'bot supply reservation failed');
        END IF;
      END IF;
    END IF;
  END IF;

  INSERT INTO app.event_participant (
    event_id, seat_index, team_ref, account_id, controller_kind,
    sponsor_account_id, ai_tier, entry_hold_id
  ) VALUES (
    p_event_id, next_seat, clean_team, NULL, 'ai',
    actor, p_ai_tier, v_hold_id
  ) RETURNING id INTO v_part_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'participantId', v_part_id,
      'seatIndex', next_seat,
      'aiTier', p_ai_tier,
      'hostHoldCoins', bot_total_coins::text
    )
  );
EXCEPTION
  WHEN check_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', SQLERRM));
END $$;

-- 6.6 Start Event (Atomic consume holds + Supply decrement + 100% host extra fee credit)
CREATE OR REPLACE FUNCTION app.start_event(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  seat_count integer;
  non_host_humans integer;
  host_fee_credit numeric(78,0) := 0;
  v_host_owner_id uuid;
  v_coin_def uuid;
  v_host_coin_inv uuid;
  v_op_id uuid;
  v_line record;
  v_next_state text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable or caller is not host'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id;
  IF seat_count < ev.target_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'all target seats must be filled before starting'));
  END IF;

  -- Lock 2: Consume all Supply reservations for this event (locks set_supply_pool ORDER BY id)
  PERFORM app.consume_event_supply_reservations(p_event_id);

  SELECT count(*)::integer INTO non_host_humans
  FROM app.event_participant
  WHERE event_id = p_event_id
    AND controller_kind = 'human'
    AND account_id IS DISTINCT FROM ev.host_account_id;

  host_fee_credit := ev.host_extra_fee_coins * non_host_humans::numeric;
  IF host_fee_credit > 0 THEN
    SELECT id INTO v_host_owner_id FROM app.asset_owner WHERE account_id = ev.host_account_id AND state = 'active';
    SELECT id INTO STRICT v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    IF v_host_owner_id IS NOT NULL THEN
      v_host_coin_inv := app.ensure_inventory(v_host_owner_id, v_coin_def);
    END IF;
  END IF;

  -- Lock 3: Pre-lock ALL affected inventory_asset rows strictly ORDER BY id
  -- (entry holds + host_funded hold + supply_purchase prize coin holds + host fee credit).
  PERFORM i.id
  FROM app.inventory_asset i
  WHERE i.id = v_host_coin_inv
     OR EXISTS (
       SELECT 1 FROM app.hold_line hl
       WHERE hl.inventory_asset_id = i.id
         AND hl.hold_id IN (
           SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
           UNION
           SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
           UNION
           SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
         )
     )
  ORDER BY i.id FOR UPDATE;

  -- Consume entry holds, host_funded hold, and supply_purchase coin holds
  -- (host_asset prize holds stay 'held' until completion!).
  IF EXISTS (
    SELECT 1 FROM app.asset_hold h
    WHERE h.state = 'held'
      AND h.id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      )
  ) OR host_fee_credit > 0 THEN
    UPDATE app.asset_hold
    SET state = 'consumed'
    WHERE state = 'held'
      AND id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      );

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_start', p_event_id::text, 'unified_event_start_v1', actor, clock_timestamp(), 'pending')
    RETURNING id INTO v_op_id;

    FOR v_line IN
      SELECT hl.inventory_asset_id, sum(hl.quantity) AS qty
      FROM app.hold_line hl
      WHERE hl.hold_id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ev.host_funding_hold_id WHERE ev.host_funding_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = p_event_id AND ps.source_kind = 'supply_purchase' AND ps.host_hold_id IS NOT NULL
      )
      GROUP BY hl.inventory_asset_id
      ORDER BY hl.inventory_asset_id ASC
    LOOP
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (v_op_id, v_line.inventory_asset_id, 'debit', v_line.qty, 'event_start', p_event_id::text);
    END LOOP;

    -- Credit 100% of host_extra_fee_coins to host (0% platform burn).
    IF host_fee_credit > 0 AND v_host_coin_inv IS NOT NULL THEN
      INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (v_op_id, v_host_coin_inv, 'credit', host_fee_credit, 'event_host_fee', p_event_id::text);
    END IF;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_op_id;
  END IF;

  v_next_state := CASE
    WHEN ev.card_source IN ('booster_draft', 'cube_draft') THEN 'drafting'
    WHEN ev.card_source IN ('sealed_deck', 'prerelease_sealed', 'cube_sealed') THEN 'deckbuilding'
    ELSE 'running'
  END;

  UPDATE app.event
  SET state = v_next_state,
      current_round = CASE WHEN v_next_state = 'running' THEN 1 ELSE 0 END,
      started_at = clock_timestamp()
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'state', v_next_state,
      'hostFeeCreditedCoins', host_fee_credit::text
    )
  );
END $$;

-- 6.7 Drop From Active Event (post-start non-refundable; releases sync lock immediately)
CREATE OR REPLACE FUNCTION app.drop_from_event(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state NOT IN ('drafting', 'deckbuilding', 'running') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'active event unavailable'));
  END IF;

  SELECT * INTO part FROM app.event_participant
  WHERE event_id = p_event_id AND account_id = actor AND NOT dropped
  FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('participant', 'active participant seat not found'));
  END IF;

  UPDATE app.event_participant
  SET dropped = true,
      active_commitment = false,
      auto_pick_mode = (ev.state = 'drafting')
  WHERE id = part.id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('eventId', p_event_id, 'dropped', true)
  );
END $$;

-- 6.8 Complete Event Payouts (Human Award vs. Bot Eats Prize vs. Retired-Account Safe Forfeit)
CREATE OR REPLACE FUNCTION app.complete_event_payouts(
  p_event_id uuid,
  p_rankings jsonb DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  v_rank_el jsonb;
  v_slot app.event_prize_slot;
  v_winner app.event_participant;
  v_winner_owner_id uuid;
  v_asset_def uuid;
  v_winner_inv uuid;
  v_hold_line record;
  v_op_id uuid := NULL;
  v_coin_def uuid;
  v_pending_slots integer := 0;
BEGIN
  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state NOT IN ('drafting', 'deckbuilding', 'running') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event not in active state'));
  END IF;

  -- Apply explicit unique rankings if provided.
  IF p_rankings IS NOT NULL THEN
    IF jsonb_typeof(p_rankings) <> 'array' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rankings', 'rankings must be an array'));
    END IF;
    FOR v_rank_el IN SELECT * FROM jsonb_array_elements(p_rankings) LOOP
      UPDATE app.event_participant
      SET final_rank = (v_rank_el->>'finalRank')::smallint
      WHERE id = (v_rank_el->>'participantId')::uuid
        AND event_id = p_event_id;
    END LOOP;
  END IF;

  SELECT count(*)::integer INTO v_pending_slots
  FROM app.event_prize_slot
  WHERE event_id = p_event_id AND disposition = 'pending';

  IF v_pending_slots > 0 THEN
    SELECT id INTO v_coin_def FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';

    -- Ensure all recipient inventories exist before locking ORDER BY id.
    FOR v_slot IN
      SELECT * FROM app.event_prize_slot
      WHERE event_id = p_event_id AND disposition = 'pending'
      ORDER BY target_rank ASC, id ASC
    LOOP
      SELECT * INTO v_winner
      FROM app.event_participant
      WHERE event_id = p_event_id AND final_rank = v_slot.target_rank;

      IF FOUND AND v_winner.controller_kind = 'human' THEN
        -- Safe lookup (NEVER INTO STRICT) matching guard_asset_write_lifecycle().
        v_winner_owner_id := NULL;
        SELECT ao.id INTO v_winner_owner_id
        FROM app.asset_owner ao
        JOIN app.account a ON a.id = ao.account_id
        WHERE ao.account_id = v_winner.account_id
          AND ao.state = 'active'
          AND a.state IN ('active', 'deletion_pending');

        IF v_winner_owner_id IS NOT NULL THEN
          IF v_slot.source_kind = 'host_asset' THEN
            PERFORM app.ensure_inventory(v_winner_owner_id, v_slot.asset_definition_id);
          ELSIF v_slot.source_kind = 'supply_purchase' THEN
            v_asset_def := app.ensure_sealed_product_asset(v_slot.sealed_product_id);
            PERFORM app.ensure_inventory(v_winner_owner_id, v_asset_def);
          ELSIF v_slot.source_kind = 'system_coin_pool' AND v_coin_def IS NOT NULL THEN
            PERFORM app.ensure_inventory(v_winner_owner_id, v_coin_def);
          END IF;
        END IF;
      END IF;
    END LOOP;

    -- Lock 3: Pre-lock all held host prize inventories and active recipient inventories strictly ORDER BY id
    PERFORM i.id
    FROM app.inventory_asset i
    WHERE EXISTS (
      SELECT 1 FROM app.event_prize_slot ps
      JOIN app.hold_line hl ON hl.hold_id = ps.host_hold_id
      WHERE ps.event_id = p_event_id AND hl.inventory_asset_id = i.id
    )
    OR EXISTS (
      SELECT 1 FROM app.event_participant ep
      JOIN app.asset_owner ao ON ao.account_id = ep.account_id AND ao.state = 'active'
      JOIN app.account a ON a.id = ao.account_id AND a.state IN ('active', 'deletion_pending')
      WHERE ep.event_id = p_event_id AND i.owner_id = ao.id
    )
    ORDER BY i.id FOR UPDATE;

    INSERT INTO app.ledger_operation (kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_payout', p_event_id::text, 'unified_event_payout_v1', ev.host_account_id, clock_timestamp(), 'pending')
    RETURNING id INTO v_op_id;

    FOR v_slot IN
      SELECT * FROM app.event_prize_slot
      WHERE event_id = p_event_id AND disposition = 'pending'
      ORDER BY target_rank ASC, id ASC
    LOOP
      SELECT * INTO v_winner
      FROM app.event_participant
      WHERE event_id = p_event_id AND final_rank = v_slot.target_rank;

      IF NOT FOUND THEN
        -- Unclaimed rank: release host hold if still held.
        IF v_slot.host_hold_id IS NOT NULL THEN
          UPDATE app.asset_hold SET state = 'released' WHERE id = v_slot.host_hold_id AND state = 'held';
        END IF;
        UPDATE app.event_prize_slot
        SET disposition = 'released', resolved_at = clock_timestamp()
        WHERE id = v_slot.id;
        CONTINUE;
      END IF;

      IF v_winner.controller_kind = 'ai' THEN
        -- Bot eats prize: consume host_asset hold and debit/burn from circulation (never rolled down or refunded).
        IF v_slot.source_kind = 'host_asset' AND v_slot.host_hold_id IS NOT NULL THEN
          UPDATE app.asset_hold SET state = 'consumed' WHERE id = v_slot.host_hold_id AND state = 'held';
          FOR v_hold_line IN
            SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = v_slot.host_hold_id ORDER BY inventory_asset_id ASC
          LOOP
            INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
            VALUES (v_op_id, v_hold_line.inventory_asset_id, 'debit', v_hold_line.quantity, 'event_prize_bot_burn', v_slot.id::text);
          END LOOP;
        END IF;
        UPDATE app.event_prize_slot
        SET awarded_participant_id = v_winner.id,
            disposition = 'eaten_by_bot',
            resolved_at = clock_timestamp()
        WHERE id = v_slot.id;
        CONTINUE;
      END IF;

      -- Human winner: check active asset_owner + account lifecycle safely (no INTO STRICT!).
      v_winner_owner_id := NULL;
      SELECT ao.id INTO v_winner_owner_id
      FROM app.asset_owner ao
      JOIN app.account a ON a.id = ao.account_id
      WHERE ao.account_id = v_winner.account_id
        AND ao.state = 'active'
        AND a.state IN ('active', 'deletion_pending');

      IF v_winner_owner_id IS NULL THEN
        -- Retired participant safe forfeit: consume/burn host_asset hold cleanly instead of aborting tournament.
        IF v_slot.source_kind = 'host_asset' AND v_slot.host_hold_id IS NOT NULL THEN
          UPDATE app.asset_hold SET state = 'consumed' WHERE id = v_slot.host_hold_id AND state = 'held';
          FOR v_hold_line IN
            SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = v_slot.host_hold_id ORDER BY inventory_asset_id ASC
          LOOP
            INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
            VALUES (v_op_id, v_hold_line.inventory_asset_id, 'debit', v_hold_line.quantity, 'event_prize_retired_forfeit', v_slot.id::text);
          END LOOP;
        END IF;
        UPDATE app.event_prize_slot
        SET awarded_participant_id = v_winner.id,
            disposition = 'forfeited_retired',
            resolved_at = clock_timestamp()
        WHERE id = v_slot.id;
        CONTINUE;
      END IF;

      -- Active human winner: deliver prize!
      IF v_slot.source_kind = 'host_asset' THEN
        IF v_slot.host_hold_id IS NOT NULL THEN
          UPDATE app.asset_hold SET state = 'consumed' WHERE id = v_slot.host_hold_id AND state = 'held';
          FOR v_hold_line IN
            SELECT inventory_asset_id, quantity FROM app.hold_line WHERE hold_id = v_slot.host_hold_id ORDER BY inventory_asset_id ASC
          LOOP
            INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
            VALUES (v_op_id, v_hold_line.inventory_asset_id, 'debit', v_hold_line.quantity, 'event_prize_payout', v_slot.id::text);
          END LOOP;
        END IF;
        v_winner_inv := app.ensure_inventory(v_winner_owner_id, v_slot.asset_definition_id);
        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (v_op_id, v_winner_inv, 'credit', v_slot.quantity, 'event_prize_payout', v_slot.id::text);
      ELSIF v_slot.source_kind = 'supply_purchase' THEN
        -- Never mint supply_purchase prizes without a verified consumed event_supply_reservation.
        IF v_slot.supply_reservation_id IS NULL OR NOT EXISTS (
          SELECT 1 FROM app.event_supply_reservation r
          WHERE r.id = v_slot.supply_reservation_id
            AND r.event_ref = p_event_id
            AND r.sealed_product_id = v_slot.sealed_product_id
            AND r.purpose = 'prize_pack'
            AND r.state = 'consumed'
        ) THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply_purchase prize slot lacks consumed supply reservation';
        END IF;
        v_asset_def := app.ensure_sealed_product_asset(v_slot.sealed_product_id);
        v_winner_inv := app.ensure_inventory(v_winner_owner_id, v_asset_def);
        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (v_op_id, v_winner_inv, 'credit', v_slot.quantity, 'event_supply_prize_payout', v_slot.id::text);
      ELSIF v_slot.source_kind = 'system_coin_pool' AND v_coin_def IS NOT NULL THEN
        v_winner_inv := app.ensure_inventory(v_winner_owner_id, v_coin_def);
        INSERT INTO app.ledger_posting (operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (v_op_id, v_winner_inv, 'credit', v_slot.quantity, 'event_coin_prize_payout', v_slot.id::text);
      END IF;

      UPDATE app.event_prize_slot
      SET awarded_participant_id = v_winner.id,
          disposition = 'awarded_to_human',
          resolved_at = clock_timestamp()
      WHERE id = v_slot.id;
    END LOOP;

    UPDATE app.ledger_operation SET state = 'committed' WHERE id = v_op_id;
  END IF;

  UPDATE app.event_participant
  SET payout_operation_id = v_op_id,
      active_commitment = false
  WHERE event_id = p_event_id;

  UPDATE app.event
  SET state = 'completed',
      completed_at = clock_timestamp()
  WHERE id = p_event_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'eventId', p_event_id,
      'operationId', v_op_id
    )
  );
EXCEPTION
  WHEN unique_violation THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rankings', 'final ranks must be strictly unique'));
END $$;

-- 6.9 Boot-Time Active Session Resume (`GET /v1/me/active-session`)
CREATE OR REPLACE FUNCTION app.read_my_active_session() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_match jsonb := NULL;
  v_event jsonb := NULL;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT jsonb_build_object(
    'matchId', m.id,
    'state', m.state,
    'mode', m.mode,
    'structure', m.structure,
    'eventId', m.event_id,
    'eventPairingId', m.event_pairing_id
  )
  INTO v_match
  FROM app.match m
  JOIN app.match_seat ms ON ms.match_id = m.id
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.state NOT IN ('completed', 'canceled', 'abandoned', 'voided')
    AND NOT EXISTS (SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id)
  ORDER BY m.started_at DESC NULLS LAST, m.id DESC
  LIMIT 1;

  SELECT jsonb_build_object(
    'eventId', e.id,
    'title', e.title,
    'state', e.state,
    'playMode', e.play_mode,
    'cardSource', e.card_source,
    'tournamentStructure', e.tournament_structure,
    'currentRound', e.current_round,
    'totalRounds', e.total_rounds,
    'isHost', coalesce(e.host_account_id = actor, false),
    'hostIsSpectator', coalesce(e.host_account_id = actor AND e.host_is_spectator, false),
    'participantId', ep.id,
    'seatIndex', ep.seat_index
  )
  INTO v_event
  FROM app.event e
  LEFT JOIN app.event_participant ep
    ON ep.event_id = e.id AND ep.account_id = actor AND ep.active_commitment AND NOT ep.dropped
  WHERE e.state IN ('lobby', 'drafting', 'deckbuilding', 'running')
    AND (
      ep.id IS NOT NULL
      OR (e.host_account_id = actor AND e.host_is_spectator)
    )
  ORDER BY e.created_at DESC
  LIMIT 1;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'activeMatch', v_match,
      'activeSyncEvent', v_event
    )
  );
END $$;

-- 6.10 30-Minute Lobby Timeout Auto-Cancel Sweep
CREATE OR REPLACE FUNCTION app.sweep_unified_event_lifecycle() RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_event_id uuid;
  v_canceled integer := 0;
BEGIN
  FOR v_event_id IN
    SELECT id FROM app.event
    WHERE state = 'lobby'
      AND lobby_expires_at IS NOT NULL
      AND lobby_expires_at <= clock_timestamp()
    ORDER BY lobby_expires_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    PERFORM app.release_event_supply_reservations(v_event_id, NULL);

    PERFORM i.id
    FROM app.inventory_asset i
    WHERE EXISTS (
      SELECT 1 FROM app.hold_line hl
      WHERE hl.inventory_asset_id = i.id
        AND hl.hold_id IN (
          SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
          UNION
          SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
          UNION
          SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
        )
    )
    ORDER BY i.id FOR UPDATE;

    UPDATE app.asset_hold
    SET state = 'released'
    WHERE state = 'held'
      AND id IN (
        SELECT ep.entry_hold_id FROM app.event_participant ep WHERE ep.event_id = v_event_id AND ep.entry_hold_id IS NOT NULL
        UNION
        SELECT ps.host_hold_id FROM app.event_prize_slot ps WHERE ps.event_id = v_event_id AND ps.host_hold_id IS NOT NULL
        UNION
        SELECT e.host_funding_hold_id FROM app.event e WHERE e.id = v_event_id AND e.host_funding_hold_id IS NOT NULL
      );

    UPDATE app.event_prize_slot
    SET disposition = 'released',
        resolved_at = clock_timestamp()
    WHERE event_id = v_event_id AND disposition = 'pending';

    UPDATE app.event_participant
    SET active_commitment = false
    WHERE event_id = v_event_id AND active_commitment;

    UPDATE app.event
    SET state = 'canceled',
        completed_at = clock_timestamp()
    WHERE id = v_event_id;

    v_canceled := v_canceled + 1;
  END LOOP;

  RETURN v_canceled;
END $$;

-- 6.11 Retirement PII Minimization for Host Events
CREATE OR REPLACE FUNCTION app.minimize_retired_events(p_account uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  cnt integer;
BEGIN
  UPDATE app.event
  SET title = 'Retired Event',
      flight_label = NULL
  WHERE host_account_id = p_account;
  GET DIAGNOSTICS cnt = ROW_COUNT;
  RETURN cnt;
END $$;

-- Explicit Function Privilege Grants
REVOKE ALL ON FUNCTION
  app.create_event_lobby(jsonb),
  app.join_event_lobby(uuid, text, uuid, smallint, uuid, text),
  app.leave_event_lobby(uuid),
  app.cancel_event_lobby(uuid),
  app.add_event_ai_bot_seat(uuid, text, text, uuid),
  app.start_event(uuid),
  app.drop_from_event(uuid),
  app.complete_event_payouts(uuid, jsonb),
  app.read_my_active_session(),
  app.sweep_unified_event_lifecycle(),
  app.minimize_retired_events(uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.create_event_lobby(jsonb),
  app.join_event_lobby(uuid, text, uuid, smallint, uuid, text),
  app.leave_event_lobby(uuid),
  app.cancel_event_lobby(uuid),
  app.add_event_ai_bot_seat(uuid, text, text, uuid),
  app.start_event(uuid),
  app.drop_from_event(uuid),
  app.read_my_active_session()
TO authenticated;

GRANT EXECUTE ON FUNCTION
  app.complete_event_payouts(uuid, jsonb)
TO service_role;

-- ---------------------------------------------------------------------------
-- 7. Wire Unified Event Lifecycle Sweep into Background Reconciler Cron
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.enqueue_background_reconcile_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  due_domains text[] := ARRAY[]::text[];
  secret_value text;
BEGIN
  PERFORM app.sweep_prediction_maintenance(50);
  PERFORM app.sweep_collection_event_lifecycle(120);
  PERFORM app.sweep_unified_event_lifecycle();
  PERFORM app.sweep_expired_supply_reservations();

  IF jsonb_array_length(app.read_stripe_work('purchase', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('event', NULL, 1, 'spellwake-payment-evidence')) > 0
     OR jsonb_array_length(app.read_stripe_work('evidence', NULL, 1, 'spellwake-payment-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'stripe');
  END IF;

  IF jsonb_array_length(app.read_patreon_work('evidence', NULL, 1, 'spellwake-patreon-evidence')) > 0 THEN
    due_domains := array_append(due_domains, 'patreon');
  END IF;

  IF jsonb_array_length(COALESCE(app.read_deletion_account_page(NULL, 1)->'items', '[]'::jsonb)) > 0 THEN
    due_domains := array_append(due_domains, 'deletion');
  END IF;

  IF cardinality(due_domains) = 0 THEN
    RETURN NULL;
  END IF;

  SELECT decrypted_secret INTO secret_value
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_reconcile_secret'
  LIMIT 1;

  IF secret_value IS NULL OR length(secret_value) < 32 THEN
    RETURN NULL;
  END IF;

  RETURN net.http_post(
    url := 'https://spellwake-api.fly.dev/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(due_domains)),
    timeout_milliseconds := 25000
  );
END $$;

REVOKE ALL ON FUNCTION app.enqueue_background_reconcile_wake()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
