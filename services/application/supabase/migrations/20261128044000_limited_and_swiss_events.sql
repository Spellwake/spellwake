-- Tier 3 Limited Play (Booster Draft, Sealed, Prerelease / 2HG, Cube),
-- Weekly Swiss Events + Trophy Wall, and Delayed Spectator / Broadcast Policy.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Limited Play Events, Enrollments, Draft Picks, and Sealed/Drafted Pools
-- ---------------------------------------------------------------------------
CREATE TABLE app.limited_event (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 128),
  format_variant text NOT NULL CHECK (format_variant IN ('booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft')),
  match_structure text NOT NULL CHECK (match_structure IN ('pod_swiss', 'async_league')),
  economy_mode text NOT NULL CHECK (economy_mode IN (
    'open_free',
    'new_player_phantom_draft',
    'collection_phantom_draft',
    'collection_phantom_sealed',
    'collection_keeper_draft',
    'collection_keeper_sealed'
  )),
  play_mode text NOT NULL CHECK (play_mode IN ('open', 'collection')),
  set_code text CHECK (set_code IS NULL OR set_code ~ '^[a-z0-9]{2,8}$'),
  pack_recipe_id uuid REFERENCES app.booster_recipe(id) ON DELETE RESTRICT,
  cube_list_hash text CHECK (cube_list_hash IS NULL OR cube_list_hash ~ '^sha256:[0-9a-f]{64}$'),
  max_seats smallint NOT NULL CHECK (max_seats BETWEEN 2 AND 8),
  allow_ai_bots boolean NOT NULL DEFAULT false,
  is_two_headed_giant boolean NOT NULL DEFAULT false,
  entry_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (entry_coins >= 0 AND scale(entry_coins) = 0),
  entry_pack_count smallint NOT NULL DEFAULT 0 CHECK (entry_pack_count IN (0, 3, 6)),
  burn_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (burn_coins >= 0 AND burn_coins <= entry_coins AND scale(burn_coins) = 0),
  state text NOT NULL DEFAULT 'registering' CHECK (state IN ('registering', 'drafting', 'deckbuilding', 'playing', 'completed', 'canceled')),
  created_by uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  completed_at timestamptz,
  CHECK ((play_mode = 'open') = (economy_mode = 'open_free')),
  CHECK (play_mode = 'open' OR NOT allow_ai_bots),
  CHECK (format_variant <> 'cube_draft' OR (play_mode = 'open' AND cube_list_hash IS NOT NULL)),
  CHECK ((entry_pack_count > 0) = (pack_recipe_id IS NOT NULL)),
  CHECK (
    economy_mode NOT IN ('new_player_phantom_draft', 'collection_phantom_draft', 'collection_keeper_draft')
    OR format_variant = 'booster_draft'
  ),
  CHECK (
    economy_mode NOT IN ('collection_phantom_sealed', 'collection_keeper_sealed')
    OR format_variant IN ('sealed_deck', 'prerelease_sealed')
  ),
  CHECK (
    (economy_mode = 'open_free' AND entry_coins = 0 AND entry_pack_count = 0 AND burn_coins = 0)
    OR (economy_mode = 'new_player_phantom_draft' AND entry_coins = 500 AND entry_pack_count = 0 AND burn_coins = 75)
    OR (economy_mode = 'collection_phantom_draft' AND entry_coins = 1500 AND entry_pack_count = 0 AND burn_coins = 225)
    OR (economy_mode = 'collection_phantom_sealed' AND entry_coins = 2000 AND entry_pack_count = 0 AND burn_coins = 300)
    OR (economy_mode = 'collection_keeper_draft' AND entry_coins = 600 AND entry_pack_count = 3 AND burn_coins = 200)
    OR (economy_mode = 'collection_keeper_sealed' AND entry_coins = 600 AND entry_pack_count = 6 AND burn_coins = 200)
  ),
  CHECK (NOT is_two_headed_giant OR (max_seats % 2 = 0 AND max_seats >= 4))
);

ALTER TABLE app.limited_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.limited_event FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.limited_event FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.limited_event TO authenticated, service_role;
CREATE POLICY authenticated_limited_event_read ON app.limited_event
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.limited_enrollment (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.limited_event(id) ON DELETE RESTRICT,
  seat_index smallint NOT NULL CHECK (seat_index BETWEEN 0 AND 7),
  account_id uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  controller_kind text NOT NULL CHECK (controller_kind IN ('human', 'ai')),
  team_index smallint CHECK (team_index IS NULL OR team_index BETWEEN 0 AND 3),
  entry_hold_id uuid UNIQUE REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  entry_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  wins smallint NOT NULL DEFAULT 0 CHECK (wins >= 0),
  losses smallint NOT NULL DEFAULT 0 CHECK (losses >= 0),
  draws smallint NOT NULL DEFAULT 0 CHECK (draws >= 0),
  matches_completed smallint NOT NULL DEFAULT 0 CHECK (matches_completed >= 0),
  dropped boolean NOT NULL DEFAULT false,
  payout_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (payout_coins >= 0 AND scale(payout_coins) = 0),
  payout_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  enrolled_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, id),
  CHECK ((controller_kind = 'human') = (account_id IS NOT NULL))
);

-- Partial unique indexes so pre-start cancellations release their seat and allow re-enrollment.
CREATE UNIQUE INDEX limited_enrollment_active_seat_idx
  ON app.limited_enrollment (event_id, seat_index)
  WHERE NOT dropped;

CREATE UNIQUE INDEX limited_enrollment_unique_human_idx
  ON app.limited_enrollment (event_id, account_id)
  WHERE account_id IS NOT NULL AND NOT dropped;

ALTER TABLE app.limited_enrollment ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.limited_enrollment FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.limited_enrollment FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, event_id, seat_index, account_id, controller_kind, team_index, wins, losses, draws, matches_completed, dropped, payout_coins, enrolled_at)
  ON app.limited_enrollment TO authenticated;
GRANT SELECT ON app.limited_enrollment TO service_role;

-- Non-recursive SECURITY DEFINER RLS helper scoped strictly to app.current_account_id() (no oracle).
CREATE FUNCTION app.is_limited_event_participant(p_event uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT 1 FROM app.limited_enrollment e
    WHERE e.event_id = p_event
      AND e.account_id = app.current_account_id()
      AND NOT e.dropped
  )
$$;
REVOKE ALL ON FUNCTION app.is_limited_event_participant(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.is_limited_event_participant(uuid) TO authenticated;

CREATE POLICY participant_limited_enrollment_read ON app.limited_enrollment
  FOR SELECT TO authenticated
  USING (
    account_id = (SELECT app.current_account_id())
    OR app.is_limited_event_participant(event_id)
  );

CREATE TABLE app.limited_event_pick (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.limited_event(id) ON DELETE RESTRICT,
  enrollment_id uuid NOT NULL,
  pack_number smallint NOT NULL CHECK (pack_number BETWEEN 1 AND 6),
  pick_number smallint NOT NULL CHECK (pick_number BETWEEN 1 AND 20),
  printing_id uuid NOT NULL REFERENCES app.printing(id) ON DELETE RESTRICT,
  picked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (event_id, enrollment_id, pack_number, pick_number),
  FOREIGN KEY (event_id, enrollment_id) REFERENCES app.limited_enrollment(event_id, id) ON DELETE RESTRICT
);

ALTER TABLE app.limited_event_pick ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.limited_event_pick FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.limited_event_pick FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.limited_event_pick TO authenticated, service_role;
-- Strict privacy: a player can only read their own draft picks (opponents cannot snoop picks).
CREATE POLICY own_limited_event_pick_read ON app.limited_event_pick
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.limited_enrollment e
      WHERE e.id = limited_event_pick.enrollment_id
        AND e.account_id = (SELECT app.current_account_id())
    )
  );

CREATE TRIGGER limited_event_pick_immutable
  BEFORE UPDATE OR DELETE ON app.limited_event_pick
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

CREATE TABLE app.limited_event_pool (
  enrollment_id uuid NOT NULL REFERENCES app.limited_enrollment(id) ON DELETE RESTRICT,
  printing_id uuid NOT NULL REFERENCES app.printing(id) ON DELETE RESTRICT,
  quantity smallint NOT NULL CHECK (quantity > 0),
  is_promo boolean NOT NULL DEFAULT false,
  PRIMARY KEY (enrollment_id, printing_id, is_promo)
);

ALTER TABLE app.limited_event_pool ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.limited_event_pool FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.limited_event_pool FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.limited_event_pool TO authenticated, service_role;
-- Strict privacy: sealed/drafted card pools are readable only by their owning seat.
CREATE POLICY own_limited_event_pool_read ON app.limited_event_pool
  FOR SELECT TO authenticated
  USING (
    EXISTS (
      SELECT 1 FROM app.limited_enrollment e
      WHERE e.id = limited_event_pool.enrollment_id
        AND e.account_id = (SELECT app.current_account_id())
    )
  );

-- ---------------------------------------------------------------------------
-- 2. Weekly Swiss Events, Registrations, Pairings, and Trophy Wall
-- ---------------------------------------------------------------------------
CREATE TABLE app.swiss_tournament (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 128),
  format_id uuid NOT NULL REFERENCES app.format(id) ON DELETE RESTRICT,
  play_mode text NOT NULL CHECK (play_mode IN ('open', 'collection')),
  bracket_kind text NOT NULL CHECK (bracket_kind IN ('eight_player_pod', 'open_swiss')),
  entry_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (entry_coins >= 0 AND scale(entry_coins) = 0),
  burn_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (burn_coins >= 0 AND burn_coins <= entry_coins AND scale(burn_coins) = 0),
  total_rounds smallint NOT NULL CHECK (total_rounds BETWEEN 1 AND 9),
  current_round smallint NOT NULL DEFAULT 0 CHECK (current_round >= 0 AND current_round <= total_rounds),
  max_players integer NOT NULL CHECK (max_players BETWEEN 4 AND 256),
  spectator_delay_seconds integer NOT NULL DEFAULT 240,
  organizer_zero_delay boolean NOT NULL DEFAULT false,
  state text NOT NULL DEFAULT 'registering' CHECK (state IN ('registering', 'running', 'completed', 'canceled')),
  created_by uuid REFERENCES app.account(id) ON DELETE RESTRICT,
  starts_at timestamptz NOT NULL,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  completed_at timestamptz,
  CHECK (
    (play_mode = 'open' AND entry_coins = 0 AND burn_coins = 0)
    OR (play_mode = 'collection' AND entry_coins = 500 AND burn_coins = 75)
  ),
  CHECK (
    (spectator_delay_seconds = 0 AND organizer_zero_delay)
    OR spectator_delay_seconds BETWEEN 180 AND 300
  ),
  CHECK (bracket_kind <> 'eight_player_pod' OR max_players = 8)
);

ALTER TABLE app.swiss_tournament ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.swiss_tournament FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.swiss_tournament FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.swiss_tournament TO authenticated, service_role;
CREATE POLICY authenticated_swiss_tournament_read ON app.swiss_tournament
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.swiss_registration (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tournament_id uuid NOT NULL REFERENCES app.swiss_tournament(id) ON DELETE RESTRICT,
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  deck_revision_id uuid NOT NULL REFERENCES app.deck_revision(id) ON DELETE RESTRICT,
  entry_hold_id uuid UNIQUE REFERENCES app.asset_hold(id) ON DELETE RESTRICT,
  entry_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  match_points integer NOT NULL DEFAULT 0 CHECK (match_points >= 0),
  matches_played smallint NOT NULL DEFAULT 0 CHECK (matches_played >= 0),
  game_wins smallint NOT NULL DEFAULT 0 CHECK (game_wins >= 0),
  game_losses smallint NOT NULL DEFAULT 0 CHECK (game_losses >= 0),
  dropped boolean NOT NULL DEFAULT false,
  final_rank integer CHECK (final_rank IS NULL OR final_rank >= 1),
  payout_coins numeric(78,0) NOT NULL DEFAULT 0 CHECK (payout_coins >= 0 AND scale(payout_coins) = 0),
  payout_operation_id uuid REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  registered_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

-- Allow pre-start cancellation & re-registration without burning the account's slot.
CREATE UNIQUE INDEX swiss_registration_active_account_idx
  ON app.swiss_registration (tournament_id, account_id) WHERE NOT dropped;

ALTER TABLE app.swiss_registration ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.swiss_registration FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.swiss_registration FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
-- Never expose deck_revision_id or private hold/operation IDs to opponents via direct SELECT.
GRANT SELECT (id, tournament_id, account_id, match_points, matches_played, game_wins, game_losses, dropped, final_rank, payout_coins, registered_at)
  ON app.swiss_registration TO authenticated;
GRANT SELECT ON app.swiss_registration TO service_role;
CREATE POLICY authenticated_swiss_registration_read ON app.swiss_registration
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.swiss_pairing (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tournament_id uuid NOT NULL REFERENCES app.swiss_tournament(id) ON DELETE RESTRICT,
  round_number smallint NOT NULL CHECK (round_number >= 1),
  table_number integer NOT NULL CHECK (table_number >= 1),
  seat_a_registration_id uuid NOT NULL REFERENCES app.swiss_registration(id) ON DELETE RESTRICT,
  seat_b_registration_id uuid REFERENCES app.swiss_registration(id) ON DELETE RESTRICT,
  match_id uuid REFERENCES app.match(id) ON DELETE RESTRICT,
  winner_registration_id uuid REFERENCES app.swiss_registration(id) ON DELETE RESTRICT,
  is_draw boolean NOT NULL DEFAULT false,
  is_bye boolean NOT NULL DEFAULT false,
  a_game_wins smallint NOT NULL DEFAULT 0 CHECK (a_game_wins BETWEEN 0 AND 3),
  b_game_wins smallint NOT NULL DEFAULT 0 CHECK (b_game_wins BETWEEN 0 AND 3),
  game_draws smallint NOT NULL DEFAULT 0 CHECK (game_draws BETWEEN 0 AND 3),
  state text NOT NULL DEFAULT 'paired' CHECK (state IN ('paired', 'playing', 'reported')),
  UNIQUE (tournament_id, round_number, table_number),
  CHECK (seat_b_registration_id IS NULL OR seat_a_registration_id <> seat_b_registration_id),
  CHECK (is_bye = (seat_b_registration_id IS NULL))
);

CREATE UNIQUE INDEX swiss_pairing_unique_match_idx
  ON app.swiss_pairing (match_id)
  WHERE match_id IS NOT NULL;

ALTER TABLE app.swiss_pairing ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.swiss_pairing FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.swiss_pairing FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.swiss_pairing TO authenticated, service_role;
CREATE POLICY authenticated_swiss_pairing_read ON app.swiss_pairing
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TABLE app.event_trophy (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  event_kind text NOT NULL CHECK (event_kind IN ('limited_league', 'limited_pod', 'weekly_swiss')),
  source_event_id uuid NOT NULL,
  format_key text NOT NULL CHECK (length(btrim(format_key)) BETWEEN 1 AND 64),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 128),
  record_label text NOT NULL CHECK (length(btrim(record_label)) BETWEEN 1 AND 32),
  awarded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (account_id, event_kind, source_event_id)
);

CREATE INDEX event_trophy_account_idx ON app.event_trophy (account_id, awarded_at DESC);

ALTER TABLE app.event_trophy ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.event_trophy FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.event_trophy FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.event_trophy TO authenticated, service_role;
CREATE POLICY authenticated_event_trophy_read ON app.event_trophy
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TRIGGER event_trophy_immutable
  BEFORE UPDATE OR DELETE ON app.event_trophy
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- ---------------------------------------------------------------------------
-- 3. Live Spectator Anti-Snipe Delay & Broadcast Overlay Policy
-- ---------------------------------------------------------------------------
CREATE TABLE app.match_spectator_policy (
  match_id uuid PRIMARY KEY REFERENCES app.match(id) ON DELETE RESTRICT,
  allow_spectators boolean NOT NULL DEFAULT false,
  delay_seconds integer NOT NULL DEFAULT 240,
  organizer_zero_delay boolean NOT NULL DEFAULT false,
  reveal_hands_after_delay boolean NOT NULL DEFAULT false,
  broadcast_overlay_enabled boolean NOT NULL DEFAULT false,
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (
    (delay_seconds = 0 AND organizer_zero_delay)
    OR delay_seconds BETWEEN 180 AND 300
  )
);

ALTER TABLE app.match_spectator_policy ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.match_spectator_policy FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.match_spectator_policy FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.match_spectator_policy TO authenticated, service_role;
CREATE POLICY authenticated_spectator_policy_read ON app.match_spectator_policy
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- ---------------------------------------------------------------------------
-- 4. SECURITY DEFINER RPCs for Enrollment, Registration, Cleanup, & Spectating
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.enroll_limited_event(p_actor uuid, p_event uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  ev app.limited_event;
  next_seat smallint;
  enrollment_id uuid := gen_random_uuid();
  owner uuid;
  coin uuid;
  pack_asset uuid;
  coin_inv uuid;
  pack_inv uuid;
  required_bundle jsonb := '[]'::jsonb;
  inv_ids uuid[] := '{}'::uuid[];
  operation uuid;
  hold uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'limited_enroll', p_event::text, '{}'::jsonb);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  SELECT * INTO ev FROM app.limited_event WHERE id = p_event FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited event not open for registration'));
  END IF;
  IF ev.economy_mode NOT IN ('open_free', 'new_player_phantom_draft') AND app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'collection prize limited pods unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF EXISTS (SELECT 1 FROM app.limited_enrollment WHERE event_id = p_event AND account_id = p_actor AND NOT dropped) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'already enrolled in this event'));
  END IF;

  SELECT gs::smallint INTO next_seat
  FROM generate_series(0, ev.max_seats - 1) gs
  WHERE NOT EXISTS (
    SELECT 1 FROM app.limited_enrollment e
    WHERE e.event_id = p_event AND e.seat_index = gs AND NOT e.dropped
  )
  ORDER BY gs
  LIMIT 1;
  IF next_seat IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'limited pod is full'));
  END IF;

  -- Escrow BOTH entry coins AND owned Supply Shop packs (for Keeper Draft / Keeper Sealed) atomically.
  IF ev.entry_coins > 0 OR ev.entry_pack_count > 0 THEN
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    IF ev.entry_coins > 0 THEN
      SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
      coin_inv := app.ensure_inventory(owner, coin);
      inv_ids := array_append(inv_ids, coin_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', ev.entry_coins::text));
    END IF;
    IF ev.entry_pack_count > 0 THEN
      SELECT id INTO pack_asset FROM app.asset_definition WHERE kind = 'pack' AND recipe_id = ev.pack_recipe_id;
      IF pack_asset IS NULL THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('packs', 'keeper event pack definition unavailable'));
      END IF;
      pack_inv := app.ensure_inventory(owner, pack_asset);
      inv_ids := array_append(inv_ids, pack_inv);
      required_bundle := required_bundle || jsonb_build_array(jsonb_build_object('assetId', pack_asset, 'quantity', ev.entry_pack_count::text));
    END IF;

    PERFORM id FROM app.inventory_asset WHERE id = ANY(inv_ids) ORDER BY id FOR NO KEY UPDATE;
    IF NOT app.bundle_available(owner, required_bundle) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assets', 'not enough available coins or owned packs for limited entry'));
    END IF;

    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry', enrollment_id::text, 'limited_enroll', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (owner, 'event_entry', enrollment_id::text, 'held', operation) RETURNING id INTO hold;
    IF ev.entry_coins > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, ev.entry_coins);
    END IF;
    IF ev.entry_pack_count > 0 THEN
      INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, pack_inv, ev.entry_pack_count);
    END IF;
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  END IF;

  INSERT INTO app.limited_enrollment(
    id, event_id, seat_index, account_id, controller_kind, team_index, entry_hold_id, entry_operation_id
  ) VALUES (
    enrollment_id, p_event, next_seat, p_actor, 'human',
    CASE WHEN ev.is_two_headed_giant THEN (next_seat / 2)::smallint ELSE NULL END,
    hold, operation
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', enrollment_id, 'seatIndex', next_seat));
END $$;

CREATE FUNCTION app.register_swiss_tournament(p_actor uuid, p_tournament uuid, p_deck_revision uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  t app.swiss_tournament;
  reg_id uuid := gen_random_uuid();
  reg_count integer;
  owner uuid;
  coin uuid;
  coin_inv uuid;
  operation uuid;
  hold uuid;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'swiss_register', p_tournament::text, jsonb_build_object('deckRevisionId', p_deck_revision));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  SELECT * INTO t FROM app.swiss_tournament WHERE id = p_tournament FOR UPDATE;
  IF NOT FOUND OR t.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'tournament registration is closed'));
  END IF;
  IF t.play_mode = 'collection' AND app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('restriction', 'collection weekly swiss tournaments unlock at account maturity (7 days and 25 real matchmade PvP games)'));
  END IF;
  IF p_deck_revision IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id
    WHERE r.id = p_deck_revision AND d.account_id = p_actor AND d.format_id = t.format_id
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'valid owned deck matching the tournament format is required'));
  END IF;
  IF EXISTS (SELECT 1 FROM app.swiss_registration WHERE tournament_id = p_tournament AND account_id = p_actor AND NOT dropped) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'already registered in this tournament'));
  END IF;
  SELECT count(*) INTO reg_count FROM app.swiss_registration WHERE tournament_id = p_tournament AND NOT dropped;
  IF reg_count >= t.max_players THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'tournament is full'));
  END IF;

  IF t.entry_coins > 0 THEN
    SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
    SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
    coin_inv := app.ensure_inventory(owner, coin);
    PERFORM id FROM app.inventory_asset WHERE id = coin_inv FOR NO KEY UPDATE;
    IF NOT app.bundle_available(owner, jsonb_build_array(jsonb_build_object('assetId', coin, 'quantity', t.entry_coins::text))) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('coins', 'not enough available coins for swiss entry'));
    END IF;
    INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
    VALUES ('event_entry', reg_id::text, 'swiss_register', p_actor, clock_timestamp(), 'pending') RETURNING id INTO operation;
    INSERT INTO app.asset_hold(owner_id, purpose, commitment_ref, state, operation_id)
    VALUES (owner, 'event_entry', reg_id::text, 'held', operation) RETURNING id INTO hold;
    INSERT INTO app.hold_line(hold_id, inventory_asset_id, quantity) VALUES (hold, coin_inv, t.entry_coins);
    UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
    UPDATE app.command_receipt SET operation_id = operation WHERE id = receipt.id;
  END IF;

  INSERT INTO app.swiss_registration(
    id, tournament_id, account_id, deck_revision_id, entry_hold_id, entry_operation_id
  ) VALUES (
    reg_id, p_tournament, p_actor, p_deck_revision, hold, operation
  );
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', reg_id));
END $$;

-- Read anti-snipe delayed spectator stream window (enforces 180-300s delay unless non-playing authorized organizer zero-delay).
CREATE FUNCTION app.read_spectator_stream_window(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  pol app.match_spectator_policy;
  is_organizer boolean := false;
  tournament_allows_zero_delay boolean := false;
  effective_delay integer;
  visible_through timestamptz;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  -- Block active match participants (including playing organizers or AI sponsors) from spectating their own live match.
  IF EXISTS (
    SELECT 1 FROM app.match m
    JOIN app.match_seat ms ON ms.match_id = m.id
    WHERE m.id = p_match
      AND m.state NOT IN ('completed', 'no_contest')
      AND actor IN (ms.account_id, ms.sponsor_id)
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('spectator', 'active match participants cannot spectate their own live match'));
  END IF;

  SELECT * INTO pol FROM app.match_spectator_policy WHERE match_id = p_match;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('spectator', 'spectating is disabled for this match'));
  END IF;

  SELECT
    true,
    coalesce(st.organizer_zero_delay, false) AND NOT EXISTS (
      SELECT 1 FROM app.swiss_registration sr
      WHERE sr.tournament_id = st.id AND sr.account_id = actor AND NOT sr.dropped
    )
  INTO is_organizer, tournament_allows_zero_delay
  FROM app.swiss_pairing sp
  JOIN app.swiss_tournament st ON st.id = sp.tournament_id
  WHERE sp.match_id = p_match AND st.created_by = actor
  LIMIT 1;
  is_organizer := coalesce(is_organizer, false);
  tournament_allows_zero_delay := coalesce(tournament_allows_zero_delay, false);

  IF NOT pol.allow_spectators AND NOT is_organizer THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('spectator', 'spectating is disabled for this match'));
  END IF;

  effective_delay := CASE
    WHEN pol.organizer_zero_delay AND tournament_allows_zero_delay AND is_organizer THEN 0
    ELSE greatest(pol.delay_seconds, 180)
  END;
  visible_through := clock_timestamp() - make_interval(secs => effective_delay);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'matchId', p_match,
      'delaySeconds', effective_delay,
      'visibleThroughAt', to_char(visible_through AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'revealHandsAfterDelay', pol.reveal_hands_after_delay,
      'broadcastOverlayEnabled', pol.broadcast_overlay_enabled,
      'isOrganizer', is_organizer
    )
  );
END $$;

CREATE FUNCTION app.read_account_trophies(p_account uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', t.id,
    'eventKind', t.event_kind,
    'sourceEventId', t.source_event_id,
    'formatKey', t.format_key,
    'title', t.title,
    'recordLabel', t.record_label,
    'awardedAt', to_char(t.awarded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
  ) ORDER BY t.awarded_at DESC), '[]'::jsonb)
  INTO items
  FROM app.event_trophy t
  WHERE t.account_id = p_account;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('accountId', p_account, 'trophies', items));
END $$;

-- Cancel pre-start Limited or Swiss entries (supports deletion_pending retirement cleanup).
-- Locks parent event/tournament BEFORE child enrollment/registration to preserve strict lock order.
CREATE FUNCTION app.cancel_event_entry_hold(p_actor uuid, p_kind text, p_target uuid, p_request uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  parent_id uuid;
  enr app.limited_enrollment;
  ev_state text;
  reg app.swiss_registration;
  t_state text;
BEGIN
  receipt := app.begin_account_command(p_actor, p_request, 'event_entry_cancel', p_target::text, jsonb_build_object('kind', p_kind));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state IN ('active', 'deletion_pending') FOR NO KEY UPDATE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable')); END IF;

  IF p_kind = 'limited_enrollment' THEN
    SELECT event_id INTO parent_id FROM app.limited_enrollment WHERE id = p_target AND account_id = p_actor;
    IF parent_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'unavailable'));
    END IF;
    SELECT state INTO STRICT ev_state FROM app.limited_event WHERE id = parent_id FOR SHARE;
    SELECT * INTO enr FROM app.limited_enrollment WHERE id = p_target AND event_id = parent_id AND account_id = p_actor FOR UPDATE;
    IF NOT FOUND OR enr.dropped THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('enrollment', 'unavailable'));
    END IF;
    IF ev_state NOT IN ('registering', 'canceled') THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('event', 'cannot cancel entry hold after limited event has started'));
    END IF;
    IF enr.entry_hold_id IS NOT NULL THEN
      UPDATE app.asset_hold SET state = 'released' WHERE id = enr.entry_hold_id AND state = 'held';
    END IF;
    UPDATE app.limited_enrollment SET dropped = true WHERE id = enr.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', enr.id));
  ELSIF p_kind = 'swiss_registration' THEN
    SELECT tournament_id INTO parent_id FROM app.swiss_registration WHERE id = p_target AND account_id = p_actor;
    IF parent_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'unavailable'));
    END IF;
    SELECT state INTO STRICT t_state FROM app.swiss_tournament WHERE id = parent_id FOR SHARE;
    SELECT * INTO reg FROM app.swiss_registration WHERE id = p_target AND tournament_id = parent_id AND account_id = p_actor FOR UPDATE;
    IF NOT FOUND OR reg.dropped THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('registration', 'unavailable'));
    END IF;
    IF t_state NOT IN ('registering', 'canceled') THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'cannot cancel entry hold after tournament has started'));
    END IF;
    IF reg.entry_hold_id IS NOT NULL THEN
      UPDATE app.asset_hold SET state = 'released' WHERE id = reg.entry_hold_id AND state = 'held';
    END IF;
    UPDATE app.swiss_registration SET dropped = true WHERE id = reg.id;
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', reg.id));
  END IF;
  RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('kind', 'unsupported event entry kind'));
END $$;

-- Extend deletion cleanup to release held pre-start Limited/Swiss event entries during account retirement.
CREATE OR REPLACE FUNCTION app.read_deletion_work(p_actor uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion work bounds'; END IF;
  IF NOT EXISTS (SELECT 1 FROM app.account WHERE id = p_actor AND state = 'deletion_pending') OR app.accepted_deletion_intent(p_actor) IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'canonical deletion intent required';
  END IF;
  SELECT coalesce(jsonb_agg(jsonb_build_object('kind', work.kind, 'id', work.id) ORDER BY work.kind, work.id), '[]'::jsonb) INTO result FROM (
    SELECT * FROM (
      SELECT 'trade'::text kind, id FROM app.trade_offer WHERE state = 'offered' AND p_actor IN (sender_id, recipient_id)
      UNION ALL SELECT 'listing', id FROM app.market_listing WHERE state = 'listed' AND seller_id = p_actor
      UNION ALL SELECT 'buy_order', id FROM app.market_buy_order WHERE state = 'open' AND buyer_id = p_actor
      UNION ALL SELECT 'limited_enrollment', e.id FROM app.limited_enrollment e JOIN app.limited_event ev ON ev.id = e.event_id JOIN app.asset_hold h ON h.id = e.entry_hold_id WHERE e.account_id = p_actor AND NOT e.dropped AND h.state = 'held' AND ev.state IN ('registering', 'canceled')
      UNION ALL SELECT 'swiss_registration', r.id FROM app.swiss_registration r JOIN app.swiss_tournament t ON t.id = r.tournament_id JOIN app.asset_hold h ON h.id = r.entry_hold_id WHERE r.account_id = p_actor AND NOT r.dropped AND h.state = 'held' AND t.state IN ('registering', 'canceled')
      UNION ALL SELECT 'prediction', id FROM app.prediction_order WHERE state = 'open' AND account_id = p_actor
      UNION ALL SELECT 'queue', id FROM app.queue_entry WHERE state IN ('queued', 'claimed') AND account_id = p_actor
      UNION ALL SELECT 'invitation', id FROM app.invitation WHERE issuer_id = p_actor AND state = 'active'
      UNION ALL SELECT 'room', r.id FROM app.room r WHERE r.state IN ('lobby', 'countdown') AND (r.host_id = p_actor OR EXISTS (SELECT 1 FROM app.room_slot s WHERE s.room_id = r.id AND s.account_id = p_actor AND s.retired_at IS NULL))
      UNION ALL SELECT 'ai_slot', s.id FROM app.room_slot s JOIN app.room r ON r.id = s.room_id WHERE s.sponsor_id = p_actor AND s.controller_kind = 'ai' AND s.retired_at IS NULL AND r.state IN ('lobby', 'countdown') AND r.queue_claim_receipt_id IS NULL AND NOT EXISTS (SELECT 1 FROM app.ai_runner_binding b WHERE b.room_slot_id = s.id AND b.match_seat_id IS NOT NULL)
      UNION ALL SELECT 'ai_stop', b.id FROM app.ai_runner_binding b JOIN app.room_slot s ON s.id = b.room_slot_id JOIN app.room r ON r.id = s.room_id WHERE b.desired_state = 'running' AND p_actor IN (s.sponsor_id, r.host_id) AND (r.state = 'closed' OR b.match_seat_id IS NOT NULL) AND NOT EXISTS (SELECT 1 FROM app.match m WHERE (m.room_id = r.id OR m.id IN (SELECT match_id FROM app.match_seat WHERE id = b.match_seat_id)) AND m.state NOT IN ('completed', 'no_contest'))
      UNION ALL SELECT 'ante', a.id FROM app.ante_commitment a WHERE a.state = 'offered' AND EXISTS (SELECT 1 FROM app.match_seat s WHERE s.match_id = a.match_id AND p_actor IN (s.account_id, s.sponsor_id))
    ) eligible ORDER BY kind, id LIMIT p_limit
  ) work;
  RETURN result;
END $$;

CREATE OR REPLACE FUNCTION app.cancel_deletion_work(p_actor uuid, p_kind text, p_target uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  intent uuid; request uuid; basis text := ''; receipt app.command_receipt; action text; result jsonb;
  seat uuid; slot app.room_slot; lobby app.room; binding app.ai_runner_binding; actors uuid[]; stopped uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'deletion cleanup requires read committed retry'; END IF;
  IF p_kind IS NULL OR p_kind NOT IN ('trade', 'listing', 'buy_order', 'limited_enrollment', 'swiss_registration', 'prediction', 'queue', 'invitation', 'room', 'ai_slot', 'ai_stop', 'ante') OR p_target IS NULL OR p_target = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deletion cleanup identity';
  END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'deletion_pending' FOR KEY SHARE;
  intent := app.accepted_deletion_intent(p_actor);
  IF NOT FOUND OR intent IS NULL THEN RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'canonical pending deletion required'; END IF;
  IF p_kind = 'room' THEN SELECT revision::text INTO basis FROM app.room WHERE id = p_target;
  ELSIF p_kind = 'ai_slot' THEN SELECT r.revision::text INTO basis FROM app.room_slot s JOIN app.room r ON r.id = s.room_id WHERE s.id = p_target;
  ELSIF p_kind = 'ai_stop' THEN SELECT binding_epoch::text INTO basis FROM app.ai_runner_binding WHERE id = p_target;
  ELSIF p_kind = 'ante' THEN SELECT terms_revision::text INTO basis FROM app.ante_commitment WHERE id = p_target; END IF;
  request := substr(encode(sha256(convert_to('spellwake-deletion-cleanup-v2:' || intent::text || ':' || p_kind || ':' || p_target::text || ':' || coalesce(basis, ''), 'UTF8')), 'hex'), 1, 32)::uuid;
  receipt := app.begin_account_command(p_actor, request, 'deletion_cleanup_v2', p_target::text, jsonb_build_object('intentId', intent, 'kind', p_kind, 'basis', basis));
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  UPDATE app.command_receipt SET normalized_source = jsonb_build_object('version', 'deletion-cleanup-v2', 'intentId', intent, 'kind', p_kind, 'targetId', p_target, 'basis', basis) WHERE id = receipt.id;
  IF p_kind = 'trade' THEN
    SELECT CASE WHEN sender_id = p_actor THEN 'cancel' ELSE 'reject' END INTO action FROM app.trade_offer WHERE id = p_target AND p_actor IN (sender_id, recipient_id);
    IF action IS NOT NULL THEN result := app.respond_trade(p_actor, p_target, action, request); END IF;
  ELSIF p_kind = 'listing' THEN
    IF EXISTS (SELECT 1 FROM app.market_listing WHERE id = p_target AND seller_id = p_actor) THEN result := app.cancel_listing(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'buy_order' THEN
    IF EXISTS (SELECT 1 FROM app.market_buy_order WHERE id = p_target AND buyer_id = p_actor) THEN result := app.cancel_buy_order(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'limited_enrollment' THEN
    IF EXISTS (SELECT 1 FROM app.limited_enrollment WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_event_entry_hold(p_actor, p_kind, p_target, request); END IF;
  ELSIF p_kind = 'swiss_registration' THEN
    IF EXISTS (SELECT 1 FROM app.swiss_registration WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_event_entry_hold(p_actor, p_kind, p_target, request); END IF;
  ELSIF p_kind = 'prediction' THEN
    IF EXISTS (SELECT 1 FROM app.prediction_order WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_prediction_order(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'queue' THEN
    IF EXISTS (SELECT 1 FROM app.queue_entry WHERE id = p_target AND account_id = p_actor) THEN result := app.cancel_matchmaking_claim(p_actor, p_target, request, NULL, NULL); END IF;
  ELSIF p_kind = 'invitation' THEN
    IF EXISTS (SELECT 1 FROM app.invitation WHERE id = p_target AND issuer_id = p_actor) THEN result := app.revoke_room_invitation(p_actor, p_target, request); END IF;
  ELSIF p_kind = 'room' THEN
    result := app.leave_room(p_actor, p_target, basis::numeric, request);
  ELSIF p_kind = 'ai_slot' THEN
    IF EXISTS (SELECT 1 FROM app.room_slot WHERE id = p_target AND sponsor_id = p_actor) THEN result := app.remove_ai_slot(p_actor, p_target, basis::numeric, request); END IF;
  ELSIF p_kind = 'ante' THEN
    SELECT id INTO seat FROM app.match_seat WHERE match_id = (SELECT match_id FROM app.ante_commitment WHERE id = p_target) AND p_actor IN (account_id, sponsor_id) ORDER BY id LIMIT 1;
    IF seat IS NOT NULL THEN result := app.cancel_ante(p_target, seat, basis::numeric, request); END IF;
  ELSE
    SELECT * INTO binding FROM app.ai_runner_binding WHERE id = p_target;
    SELECT * INTO slot FROM app.room_slot WHERE id = binding.room_slot_id;
    SELECT * INTO lobby FROM app.room WHERE id = slot.room_id;
    actors := ARRAY[p_actor, slot.sponsor_id, lobby.host_id];
    PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
    SELECT * INTO lobby FROM app.room WHERE id = slot.room_id FOR NO KEY UPDATE;
    SELECT * INTO binding FROM app.ai_runner_binding WHERE id = p_target FOR NO KEY UPDATE;
    IF binding.room_slot_id IS DISTINCT FROM slot.id OR NOT EXISTS (SELECT 1 FROM app.room_slot s WHERE s.id = slot.id AND s.room_id = lobby.id AND s.sponsor_id IS NOT DISTINCT FROM slot.sponsor_id) OR NOT (lobby.host_id = ANY(actors)) THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'cleanup controller parents changed before fence';
    END IF;
    PERFORM id FROM app.match WHERE room_id = lobby.id OR id IN (SELECT match_id FROM app.match_seat WHERE id = binding.match_seat_id) ORDER BY id FOR SHARE;
    IF p_actor IN (slot.sponsor_id, lobby.host_id) AND binding.binding_epoch::text = basis AND (lobby.state = 'closed' OR binding.match_seat_id IS NOT NULL) AND NOT EXISTS (SELECT 1 FROM app.match m WHERE (m.room_id = lobby.id OR m.id IN (SELECT match_id FROM app.match_seat WHERE id = binding.match_seat_id)) AND m.state NOT IN ('completed', 'no_contest')) THEN
      stopped := app.request_ai_stop(binding.id, receipt.id);
      result := jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', binding.id, 'stopId', stopped, 'disposition', 'stop requested'));
    END IF;
  END IF;
  IF result IS NULL THEN RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'deletion work unavailable'; END IF;
  RETURN app.finish_account_command(receipt.id, result->>'status' = 'success', result->'data');
END $$;

REVOKE ALL ON FUNCTION app.enroll_limited_event(uuid, uuid, uuid),
  app.register_swiss_tournament(uuid, uuid, uuid, uuid),
  app.cancel_event_entry_hold(uuid, text, uuid, uuid),
  app.read_spectator_stream_window(uuid),
  app.read_account_trophies(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.enroll_limited_event(uuid, uuid, uuid),
  app.register_swiss_tournament(uuid, uuid, uuid, uuid),
  app.cancel_event_entry_hold(uuid, text, uuid, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION app.read_spectator_stream_window(uuid),
  app.read_account_trophies(uuid) TO authenticated;

COMMIT;
