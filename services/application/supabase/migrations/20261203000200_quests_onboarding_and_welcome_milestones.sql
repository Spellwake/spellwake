BEGIN;

-- ============================================================================
-- 1. Remove Salvage Forge completely (pure Marketplace bulk circulation only)
-- ============================================================================
DROP TABLE IF EXISTS app.salvage_forge_burn CASCADE;

-- ============================================================================
-- 2. Quest System: 5-quest bank cap, full engine-backed pool, 3 starter quests
--    on signup, 1 new daily quest per UTC day, and automatic activity drain
-- ============================================================================
CREATE OR REPLACE FUNCTION app.check_quest_bank_capacity() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF (
    SELECT count(*)
    FROM app.quest_assignment
    WHERE account_id = NEW.account_id
      AND completed_at IS NULL
      AND replaced_by_id IS NULL
  ) > 5 THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quest bank holds at most 5 active quests';
  END IF;
  RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION app.generate_daily_quest(
  p_actor uuid,
  p_definition uuid,
  p_day text,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  daily app.daily_quest_state;
  assignment_id uuid;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'quest_generate',
    p_actor::text,
    jsonb_build_object('definition', p_definition, 'day', p_day)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  IF app.valid_utc_day(p_day) IS DISTINCT FROM true
     OR p_day <> to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('day', 'not current UTC day'));
  END IF;

  SELECT * INTO daily
  FROM app.daily_quest_state
  WHERE account_id = p_actor AND utc_day = p_day
  FOR NO KEY UPDATE;

  IF daily.generated_assignment_id IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', daily.generated_assignment_id));
  END IF;

  PERFORM id
  FROM app.quest_definition_revision
  WHERE id = p_definition
    AND fact_kind IS NOT NULL
    AND fact_schema_revision IS NOT NULL
    AND objective_qualification_ref IS NOT NULL;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('definition', 'unavailable'));
  END IF;

  IF (
    SELECT count(*)
    FROM app.quest_assignment
    WHERE account_id = p_actor
      AND completed_at IS NULL
      AND replaced_by_id IS NULL
  ) >= 5 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('bank', 'full'));
  END IF;

  INSERT INTO app.quest_assignment(account_id, definition_id, source_day, assignment_ref, progress)
  VALUES (p_actor, p_definition, p_day, 'daily:' || p_day, 0)
  RETURNING id INTO assignment_id;

  INSERT INTO app.daily_quest_state(account_id, utc_day, generated_assignment_id, rerolls_used, revision)
  VALUES (p_actor, p_day, assignment_id, 0, 0)
  ON CONFLICT (account_id, utc_day) DO UPDATE
    SET generated_assignment_id = EXCLUDED.generated_assignment_id,
        revision = app.daily_quest_state.revision + 1;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', assignment_id));
END $$;

-- Seed color-neutral land-play and additional cast quest definitions backed by
-- live native activity facts (75/25 weighted between 500 and 750 coin rewards).
INSERT INTO app.quest_definition_revision
  (id, definition_key, revision, objective_ref, target, reward_coins,
   fact_kind, fact_schema_revision, objective_qualification_ref, reroll_enabled)
VALUES
  ('10a4d2c7-6f12-5c43-8a74-100000000001', 'play-lands-25', 'v1', 'native:land-play', 25, 500,
   'native:land-play', 'native-land-play-v1', 'collection-land-v1/play-lands-25', true),
  ('10a4d2c7-6f12-5c43-8a74-100000000002', 'play-lands-40', 'v1', 'native:land-play', 40, 750,
   'native:land-play', 'native-land-play-v1', 'collection-land-v1/play-lands-40', true),
  ('10a4d2c7-6f12-5c43-8a74-100000000003', 'cast-black-or-green-30', 'v1', 'native:cast-black-or-green', 30, 750,
   'native:cast-black-or-green', 'native-cast-colors-v1', 'collection-cast-v1/cast-black-or-green-30', true),
  ('10a4d2c7-6f12-5c43-8a74-100000000004', 'play-lands-15', 'v1', 'native:land-play', 15, 500,
   'native:land-play', 'native-land-play-v1', 'collection-land-v1/play-lands-15', true)
ON CONFLICT (id) DO NOTHING;

-- Select a random active quest definition not currently held by p_actor,
-- weighted 75% toward 500-coin quests and 25% toward 750-coin quests.
CREATE OR REPLACE FUNCTION app.pick_daily_quest_definition(
  p_actor uuid,
  p_exclude_ids uuid[] DEFAULT '{}'::uuid[]
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  desired_reward numeric;
  picked uuid;
BEGIN
  desired_reward := CASE WHEN random() < 0.75 THEN 500 ELSE 750 END;

  SELECT d.id INTO picked
  FROM app.quest_definition_revision d
  WHERE d.reroll_enabled = true
    AND d.fact_kind IS NOT NULL
    AND d.fact_schema_revision IS NOT NULL
    AND d.objective_qualification_ref IS NOT NULL
    AND d.reward_coins = desired_reward
    AND NOT (d.id = ANY(coalesce(p_exclude_ids, '{}'::uuid[])))
    AND NOT EXISTS (
      SELECT 1
      FROM app.quest_assignment q
      WHERE q.account_id = p_actor
        AND q.definition_id = d.id
        AND q.completed_at IS NULL
        AND q.replaced_by_id IS NULL
    )
  ORDER BY gen_random_uuid()
  LIMIT 1;

  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
      AND NOT (d.id = ANY(coalesce(p_exclude_ids, '{}'::uuid[])))
      AND NOT EXISTS (
        SELECT 1
        FROM app.quest_assignment q
        WHERE q.account_id = p_actor
          AND q.definition_id = d.id
          AND q.completed_at IS NULL
          AND q.replaced_by_id IS NULL
      )
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  RETURN picked;
END $$;

-- Ensure an active account has:
--   1. 3 starter quests on first initialization (never had any quest before).
--   2. 1 new daily quest per UTC day up to the 5-quest bank cap.
CREATE OR REPLACE FUNCTION app.ensure_account_quests(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  today text := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');
  active_count integer;
  has_any boolean;
  daily_row app.daily_quest_state;
  picked uuid;
  picked_ids uuid[] := '{}'::uuid[];
  created_id uuid;
  i integer;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('ensure_quests:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN;
  END IF;

  SELECT EXISTS (
    SELECT 1 FROM app.quest_assignment WHERE account_id = p_actor
  ) INTO has_any;

  IF NOT has_any THEN
    FOR i IN 1..3 LOOP
      picked := app.pick_daily_quest_definition(p_actor, picked_ids);
      EXIT WHEN picked IS NULL;
      picked_ids := array_append(picked_ids, picked);
      INSERT INTO app.quest_assignment(
        account_id, definition_id, source_day, assignment_ref, progress
      )
      VALUES (
        p_actor, picked, today, 'starter:' || i::text, 0
      )
      ON CONFLICT (account_id, assignment_ref) DO NOTHING
      RETURNING id INTO created_id;
    END LOOP;

    IF created_id IS NOT NULL THEN
      INSERT INTO app.daily_quest_state(account_id, utc_day, generated_assignment_id, rerolls_used, revision)
      VALUES (p_actor, today, created_id, 0, 0)
      ON CONFLICT (account_id, utc_day) DO NOTHING;
    END IF;
    RETURN;
  END IF;

  SELECT * INTO daily_row
  FROM app.daily_quest_state
  WHERE account_id = p_actor AND utc_day = today
  FOR NO KEY UPDATE;

  IF daily_row.generated_assignment_id IS NOT NULL THEN
    RETURN;
  END IF;

  SELECT count(*) INTO active_count
  FROM app.quest_assignment
  WHERE account_id = p_actor
    AND completed_at IS NULL
    AND replaced_by_id IS NULL;

  IF active_count >= 5 THEN
    RETURN;
  END IF;

  picked := app.pick_daily_quest_definition(p_actor);
  IF picked IS NULL THEN
    RETURN;
  END IF;

  PERFORM app.generate_daily_quest(p_actor, picked, today, gen_random_uuid());
END $$;

-- Drain pending Collection Play game activity facts for an account's games.
CREATE OR REPLACE FUNCTION app.drain_actor_quest_activity(p_actor uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rec record;
BEGIN
  IF p_actor IS NULL THEN
    RETURN;
  END IF;

  FOR rec IN
    SELECT DISTINCT g.id AS game_id
    FROM app.match_seat ms
    JOIN app.match m ON m.id = ms.match_id
    JOIN app.game g ON g.match_id = m.id
    WHERE ms.account_id = p_actor
      AND ms.controller_kind = 'human'
      AND m.mode = 'collection'
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ai
        WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
      )
      AND EXISTS (
        SELECT 1
        FROM app.game_event e
        LEFT JOIN app.activity_consumer_cursor c
          ON c.consumer_key = 'quests-v1' AND c.game_id = g.id
        WHERE e.game_id = g.id
          AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
      )
    LIMIT 20
  LOOP
    PERFORM app.consume_quest_game_activity(rec.game_id, 500);
  END LOOP;
END $$;

-- Authenticated entry point used by GET /v1/quests: ensures starter/daily
-- quests exist, drains pending Collection Play activity, then returns the
-- canonical read_my_quests payload.
CREATE OR REPLACE FUNCTION app.sync_and_read_my_quests(
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_quests(actor);
  PERFORM app.drain_actor_quest_activity(actor);
  RETURN app.read_my_quests(p_after, p_limit);
END $$;

-- ============================================================================
-- 3. Onboarding, Foundations Welcome Half-Decks, and Welcome Milestones
-- ============================================================================
CREATE TABLE IF NOT EXISTS app.account_onboarding (
  account_id uuid PRIMARY KEY REFERENCES app.account(id) ON DELETE RESTRICT,
  completed_at timestamptz,
  how_heard text CHECK (
    how_heard IS NULL OR how_heard IN (
      'friend', 'reddit', 'youtube', 'discord', 'twitch', 'search', 'other'
    )
  ),
  how_heard_detail text CHECK (
    how_heard_detail IS NULL OR char_length(how_heard_detail) <= 160
  ),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.account_onboarding ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_onboarding FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_onboarding FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.account_onboarding TO service_role, authenticated;
DROP POLICY IF EXISTS own_account_onboarding_read ON app.account_onboarding;
CREATE POLICY own_account_onboarding_read ON app.account_onboarding
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

CREATE TABLE IF NOT EXISTS app.welcome_milestone_payout (
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  milestone_games integer NOT NULL CHECK (milestone_games IN (1, 3, 6, 10, 15)),
  reward_coins numeric(78, 0) NOT NULL CHECK (reward_coins IN (1000, 1500, 2000, 2500, 3000)),
  operation_id uuid NOT NULL UNIQUE REFERENCES app.ledger_operation(id) ON DELETE RESTRICT,
  awarded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (account_id, milestone_games)
);

ALTER TABLE app.welcome_milestone_payout ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.welcome_milestone_payout FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.welcome_milestone_payout FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.welcome_milestone_payout TO service_role, authenticated;
DROP POLICY IF EXISTS own_welcome_milestone_payout_read ON app.welcome_milestone_payout;
CREATE POLICY own_welcome_milestone_payout_read ON app.welcome_milestone_payout
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) = account_id);

DROP TRIGGER IF EXISTS welcome_milestone_payout_immutable ON app.welcome_milestone_payout;
CREATE TRIGGER welcome_milestone_payout_immutable
  BEFORE UPDATE OR DELETE ON app.welcome_milestone_payout
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

-- Evaluate and award any newly reached Welcome Milestones for p_actor
-- (1 -> 1,000; 3 -> 1,500; 6 -> 2,000; 10 -> 2,500; 15 -> 3,000 = 10,000 total).
CREATE OR REPLACE FUNCTION app.evaluate_account_welcome_milestones(p_actor uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  qualifying_games integer;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  step record;
  awarded integer := 0;
BEGIN
  IF p_actor IS NULL THEN
    RETURN 0;
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('welcome_milestones:' || p_actor::text, 0));

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN 0;
  END IF;

  SELECT coalesce(count(DISTINCT g.id), 0)::integer INTO qualifying_games
  FROM app.match_seat ms
  JOIN app.match m ON m.id = ms.match_id
  JOIN app.room r ON r.id = m.room_id
  JOIN app.game g ON g.match_id = m.id
  JOIN app.game_result gr ON gr.game_id = g.id
  WHERE ms.account_id = p_actor
    AND ms.controller_kind = 'human'
    AND m.mode = 'collection'
    AND r.queue_claim_receipt_id IS NOT NULL
    AND NOT EXISTS (
      SELECT 1 FROM app.match_seat ai
      WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
    );

  IF qualifying_games < 1 THEN
    RETURN 0;
  END IF;

  SELECT id INTO owner FROM app.asset_owner WHERE account_id = p_actor AND state = 'active';
  IF owner IS NULL THEN
    RETURN 0;
  END IF;

  PERFORM app.lock_asset_account_for_write(owner);
  SELECT id INTO STRICT coin FROM app.asset_definition WHERE kind = 'coin' AND currency_key = 'coin';
  inventory := app.ensure_inventory(owner, coin);

  FOR step IN
    SELECT * FROM (VALUES (1, 1000::numeric), (3, 1500::numeric), (6, 2000::numeric), (10, 2500::numeric), (15, 3000::numeric)) AS t(games_req, coins)
  LOOP
    IF qualifying_games >= step.games_req AND NOT EXISTS (
      SELECT 1 FROM app.welcome_milestone_payout
      WHERE account_id = p_actor AND milestone_games = step.games_req
    ) THEN
      INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES (
        'welcome_milestone',
        p_actor::text || ':' || step.games_req::text,
        'welcome_milestone_v1',
        p_actor,
        clock_timestamp(),
        'pending'
      )
      RETURNING id INTO operation;

      INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
      VALUES (
        operation,
        inventory,
        'credit',
        step.coins,
        'welcome_milestone_v1',
        p_actor::text || ':' || step.games_req::text
      );

      UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

      INSERT INTO app.welcome_milestone_payout(account_id, milestone_games, reward_coins, operation_id)
      VALUES (p_actor, step.games_req, step.coins, operation);

      awarded := awarded + 1;
    END IF;
  END LOOP;

  RETURN awarded;
END $$;

-- Update register_account: grant Day-0 signup coins (4,500) + 3 starter quests.
CREATE OR REPLACE FUNCTION app.register_account(
  p_subject uuid,
  p_session uuid,
  p_username text,
  p_back uuid,
  p_sleeve uuid,
  p_dice uuid
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  result uuid;
  existing_method text;
  existing_state text;
  authority jsonb;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
BEGIN
  PERFORM id FROM auth.users WHERE id = p_subject FOR KEY SHARE;
  IF NOT FOUND THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'Auth subject unavailable';
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('signup:' || p_subject::text, 0));

  SELECT id, sign_in_method, state INTO result, existing_method, existing_state
  FROM app.account
  WHERE auth_subject = p_subject
  FOR UPDATE;

  authority := app.read_auth_session_authority(p_subject, p_session);
  IF authority IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'verified live Auth authority required';
  END IF;

  IF result IS NOT NULL THEN
    IF existing_method IS DISTINCT FROM authority->>'method' OR existing_state <> 'active' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'account method or lifecycle does not permit registration';
    END IF;
    RETURN result;
  END IF;

  IF NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_back AND kind = 'back' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_sleeve AND kind = 'sleeve' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_dice AND kind = 'dice' AND state = 'active' AND is_free) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified free cosmetics are not configured';
  END IF;

  INSERT INTO app.account(auth_subject, username, sign_in_method, created_at, state)
  VALUES (p_subject, p_username, authority->>'method', clock_timestamp(), 'active')
  RETURNING id INTO result;

  INSERT INTO app.profile(account_id, default_back_id, default_sleeve_id, default_dice_id)
  VALUES (result, p_back, p_sleeve, p_dice);

  INSERT INTO app.asset_owner(account_id, state)
  VALUES (result, 'active')
  RETURNING id INTO owner;

  INSERT INTO app.asset_definition(kind, currency_key)
  VALUES ('coin', 'coin')
  ON CONFLICT (currency_key) DO NOTHING;

  SELECT id INTO STRICT coin
  FROM app.asset_definition
  WHERE kind = 'coin' AND currency_key = 'coin';

  inventory := app.ensure_inventory(owner, coin);

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('signup', result::text, 'signup', result, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  -- Staged signup coins: 4,500 on Day 0 + 10,000 across the 5 Welcome Milestones.
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (operation, inventory, 'credit', 4500, 'signup', result::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

  INSERT INTO app.cosmetic_grant(account_id, cosmetic_id, source_kind, state)
  SELECT result, id, 'free', 'active'
  FROM app.cosmetic
  WHERE is_free AND state = 'active';

  -- Grant 3 starter daily quests immediately on registration.
  PERFORM app.ensure_account_quests(result);

  RETURN result;
END $$;

-- Claim Pick-2-of-5 Foundations (FDN) Welcome Half-Decks, mint the 34 cards
-- into Collection Play inventory, and assemble a ready-to-play 60-card deck.
CREATE OR REPLACE FUNCTION app.claim_starter_welcome_decks(p_colors text[]) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  c1 text;
  c2 text;
  code1 text;
  code2 text;
  existing_claim app.starter_welcome_claim;
  owner uuid;
  prof app.profile;
  standard_format_id uuid;
  operation uuid;
  deck_id uuid;
  rev_id uuid;
  deck_name text;
  cards_granted integer := 0;
  card_row record;
  chosen_printing uuid;
  chosen_def uuid;
  asset_def_id uuid;
  inv_id uuid;
  basic_name text;
  color_item text;
  pretty1 text;
  pretty2 text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_colors IS NULL OR cardinality(p_colors) <> 2 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('colors', 'select exactly two distinct colors'));
  END IF;

  c1 := lower(trim(p_colors[1]));
  c2 := lower(trim(p_colors[2]));

  IF c1 = c2
     OR NOT (c1 = ANY(ARRAY['white', 'blue', 'black', 'red', 'green']))
     OR NOT (c2 = ANY(ARRAY['white', 'blue', 'black', 'red', 'green'])) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('colors', 'invalid color selection'));
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('starter_welcome:' || actor::text, 0));

  SELECT * INTO existing_claim FROM app.starter_welcome_claim WHERE account_id = actor;
  IF existing_claim.account_id IS NOT NULL THEN
    SELECT d.id, d.name INTO deck_id, deck_name
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;

    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'alreadyClaimed', true,
        'deckCodes', to_jsonb(existing_claim.deck_codes),
        'deckId', deck_id,
        'deckName', deck_name,
        'cardsGranted', 34
      )
    );
  END IF;

  code1 := 'fdn_welcome_' || c1;
  code2 := 'fdn_welcome_' || c2;
  pretty1 := initcap(c1);
  pretty2 := initcap(c2);
  deck_name := pretty1 || ' & ' || pretty2 || ' Foundations';

  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  SELECT * INTO STRICT prof FROM app.profile WHERE account_id = actor;

  PERFORM app.lock_asset_account_for_write(owner);

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('starter_welcome', actor::text, 'starter_welcome_v1', actor, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  -- Resolve Standard format (fallback to any seeded format if Standard isn't present in a test DB).
  SELECT id INTO standard_format_id FROM app.format WHERE key = 'standard' LIMIT 1;
  IF standard_format_id IS NULL THEN
    SELECT id INTO standard_format_id FROM app.format ORDER BY key LIMIT 1;
  END IF;

  IF standard_format_id IS NOT NULL THEN
    INSERT INTO app.deck(
      account_id, source_kind, mode, format_id, name,
      back_id, sleeve_id, dice_id, playmat_id
    )
    VALUES (
      actor, 'account', 'collection', standard_format_id, deck_name,
      prof.default_back_id, prof.default_sleeve_id, prof.default_dice_id, prof.default_playmat_id
    )
    RETURNING id INTO deck_id;

    INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
    VALUES (deck_id, 1, clock_timestamp())
    RETURNING id INTO rev_id;
  END IF;

  -- Canonical 17 non-land FDN cards per chosen half-deck (mirrors onboarding.rs).
  FOR card_row IN
    WITH half_cards(color, card_name, qty) AS (
      VALUES
        -- White
        ('white', 'Savannah Lions', 2),
        ('white', 'Healer''s Hawk', 2),
        ('white', 'Leonin Vanguard', 2),
        ('white', 'Ajani''s Pridemate', 2),
        ('white', 'Dazzling Angel', 2),
        ('white', 'Serra Angel', 2),
        ('white', 'Banishing Light', 2),
        ('white', 'Moment of Triumph', 2),
        ('white', 'Valkyrie''s Call', 1),
        -- Blue
        ('blue', 'Opt', 2),
        ('blue', 'Unsummon', 2),
        ('blue', 'Spectral Sailor', 2),
        ('blue', 'Brineborn Cutthroat', 2),
        ('blue', 'Essence Scatter', 2),
        ('blue', 'Refute', 2),
        ('blue', 'Aetherize', 2),
        ('blue', 'Air Elemental', 2),
        ('blue', 'Sphinx of Forgotten Lore', 1),
        -- Black
        ('black', 'Typhoid Rats', 2),
        ('black', 'Infestation Sage', 2),
        ('black', 'Vampire Nighthawk', 2),
        ('black', 'Burglar Rat', 2),
        ('black', 'Eaten Alive', 2),
        ('black', 'Hero''s Downfall', 2),
        ('black', 'Phyrexian Rager', 2),
        ('black', 'Sanguine Syphoner', 2),
        ('black', 'Bloodthirsty Conqueror', 1),
        -- Red
        ('red', 'Burst Lightning', 2),
        ('red', 'Fanatical Firebrand', 2),
        ('red', 'Goblin Boarders', 2),
        ('red', 'Viashino Pyromancer', 2),
        ('red', 'Searslicer Goblin', 2),
        ('red', 'Volcanic Geyser', 2),
        ('red', 'Involuntary Employment', 2),
        ('red', 'Shivan Dragon', 2),
        ('red', 'Drakuseth, Maw of Flames', 1),
        -- Green
        ('green', 'Llanowar Elves', 2),
        ('green', 'Giant Growth', 2),
        ('green', 'Elvish Regrower', 2),
        ('green', 'Reclamation Sage', 2),
        ('green', 'Garruk''s Uprising', 2),
        ('green', 'Bite Down', 2),
        ('green', 'Nessian Hornbeetle', 2),
        ('green', 'Gnarlid Colony', 2),
        ('green', 'Ghalta, Primal Hunger', 1)
    )
    SELECT hc.card_name, hc.qty
    FROM half_cards hc
    WHERE hc.color IN (c1, c2)
  LOOP
    chosen_printing := NULL;
    chosen_def := NULL;

    -- Prefer Foundations (fdn) nonfoil printing, falling back to any printing by exact name.
    SELECT p.id, p.definition_id INTO chosen_printing, chosen_def
    FROM app.card_definition cd
    JOIN app.printing p ON p.definition_id = cd.id
    LEFT JOIN app.card_set cs ON cs.id = p.set_id
    WHERE lower(cd.name) = lower(card_row.card_name)
    ORDER BY
      (CASE WHEN lower(coalesce(cs.external_set_ref, '')) = 'fdn' THEN 0 ELSE 1 END),
      (CASE WHEN p.finish = 'nonfoil' THEN 0 ELSE 1 END),
      p.id
    LIMIT 1;

    IF chosen_printing IS NOT NULL THEN
      INSERT INTO app.asset_definition(kind, printing_id)
      VALUES ('card', chosen_printing)
      ON CONFLICT (printing_id) DO NOTHING;

      SELECT id INTO STRICT asset_def_id
      FROM app.asset_definition
      WHERE printing_id = chosen_printing;

      inv_id := app.ensure_inventory(owner, asset_def_id);

      INSERT INTO app.ledger_posting(
        operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref
      )
      VALUES (
        operation, inv_id, 'credit', card_row.qty, 'starter_welcome_v1', actor::text
      );

      cards_granted := cards_granted + card_row.qty;

      IF rev_id IS NOT NULL THEN
        INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
        VALUES (rev_id, chosen_def, chosen_printing, 'main', card_row.qty);
      END IF;
    END IF;
  END LOOP;

  -- Add 13 unlimited basic lands per chosen color (26 total) to the 60-card deck.
  IF rev_id IS NOT NULL THEN
    FOREACH color_item IN ARRAY ARRAY[c1, c2] LOOP
      basic_name := CASE color_item
        WHEN 'white' THEN 'Plains'
        WHEN 'blue' THEN 'Island'
        WHEN 'black' THEN 'Swamp'
        WHEN 'red' THEN 'Mountain'
        WHEN 'green' THEN 'Forest'
      END;

      chosen_printing := NULL;
      chosen_def := NULL;
      SELECT p.id, p.definition_id INTO chosen_printing, chosen_def
      FROM app.card_definition cd
      JOIN app.printing p ON p.definition_id = cd.id
      LEFT JOIN app.card_set cs ON cs.id = p.set_id
      WHERE lower(cd.name) = lower(basic_name)
      ORDER BY
        (CASE WHEN lower(coalesce(cs.external_set_ref, '')) = 'fdn' THEN 0 ELSE 1 END),
        (CASE WHEN p.finish = 'nonfoil' THEN 0 ELSE 1 END),
        p.id
      LIMIT 1;

      IF chosen_def IS NOT NULL THEN
        INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
        VALUES (rev_id, chosen_def, chosen_printing, 'main', 13);
      END IF;
    END LOOP;

    UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = rev_id;
    UPDATE app.deck SET current_revision_id = rev_id WHERE id = deck_id;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

  INSERT INTO app.starter_welcome_claim(account_id, deck_codes, origin, grant_operation_id)
  VALUES (actor, ARRAY[code1, code2], 'starter_welcome', operation);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'alreadyClaimed', false,
      'deckCodes', jsonb_build_array(code1, code2),
      'deckId', deck_id,
      'deckName', deck_name,
      'cardsGranted', cards_granted
    )
  );
END $$;

-- Save optional "how did you hear about Spellwake?" response and mark onboarding done.
CREATE OR REPLACE FUNCTION app.save_onboarding_referral(
  p_how_heard text DEFAULT NULL,
  p_detail text DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  clean_heard text := NULLIF(lower(trim(coalesce(p_how_heard, ''))), '');
  clean_detail text := NULLIF(left(trim(coalesce(p_detail, '')), 160), '');
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF clean_heard IS NOT NULL
     AND NOT (clean_heard = ANY(ARRAY['friend', 'reddit', 'youtube', 'discord', 'twitch', 'search', 'other'])) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('howHeard', 'invalid'));
  END IF;

  INSERT INTO app.account_onboarding(account_id, completed_at, how_heard, how_heard_detail, updated_at)
  VALUES (actor, clock_timestamp(), clean_heard, clean_detail, clock_timestamp())
  ON CONFLICT (account_id) DO UPDATE
    SET completed_at = coalesce(app.account_onboarding.completed_at, clock_timestamp()),
        how_heard = EXCLUDED.how_heard,
        how_heard_detail = EXCLUDED.how_heard_detail,
        updated_at = clock_timestamp();

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'completed', true,
      'howHeard', clean_heard,
      'howHeardDetail', clean_detail
    )
  );
END $$;

-- Read complete onboarding state + Welcome Milestone progress for the current account.
CREATE OR REPLACE FUNCTION app.read_my_onboarding() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  claim_row app.starter_welcome_claim;
  ob_row app.account_onboarding;
  deck_id uuid;
  qualifying_games integer;
  steps_json jsonb;
  total_earned numeric := 0;
  all_claimed boolean := false;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_quests(actor);
  PERFORM app.drain_actor_quest_activity(actor);
  PERFORM app.evaluate_account_welcome_milestones(actor);

  SELECT * INTO claim_row FROM app.starter_welcome_claim WHERE account_id = actor;
  SELECT * INTO ob_row FROM app.account_onboarding WHERE account_id = actor;

  IF claim_row.account_id IS NOT NULL THEN
    SELECT d.id INTO deck_id
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;
  END IF;

  SELECT coalesce(count(DISTINCT g.id), 0)::integer INTO qualifying_games
  FROM app.match_seat ms
  JOIN app.match m ON m.id = ms.match_id
  JOIN app.room r ON r.id = m.room_id
  JOIN app.game g ON g.match_id = m.id
  JOIN app.game_result gr ON gr.game_id = g.id
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.mode = 'collection'
    AND r.queue_claim_receipt_id IS NOT NULL
    AND NOT EXISTS (
      SELECT 1 FROM app.match_seat ai
      WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
    );

  SELECT
    coalesce(jsonb_agg(
      jsonb_build_object(
        'gamesRequired', s.games_req,
        'rewardCoins', s.coins::integer,
        'claimed', (p.account_id IS NOT NULL),
        'awardedAt', p.awarded_at
      )
      ORDER BY s.games_req
    ), '[]'::jsonb),
    coalesce(sum(CASE WHEN p.account_id IS NOT NULL THEN s.coins ELSE 0 END), 0),
    (count(*) FILTER (WHERE p.account_id IS NOT NULL) = 5)
  INTO steps_json, total_earned, all_claimed
  FROM (VALUES (1, 1000::numeric), (3, 1500::numeric), (6, 2000::numeric), (10, 2500::numeric), (15, 3000::numeric)) AS s(games_req, coins)
  LEFT JOIN app.welcome_milestone_payout p
    ON p.account_id = actor AND p.milestone_games = s.games_req;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'completed', (ob_row.completed_at IS NOT NULL),
      'starterDeckClaim', CASE
        WHEN claim_row.account_id IS NOT NULL THEN jsonb_build_object(
          'deckCodes', to_jsonb(claim_row.deck_codes),
          'deckId', deck_id,
          'claimedAt', claim_row.claimed_at
        )
        ELSE NULL
      END,
      'howHeard', ob_row.how_heard,
      'howHeardDetail', ob_row.how_heard_detail,
      'welcomeMilestones', jsonb_build_object(
        'qualifyingGames', qualifying_games,
        'totalEarnedCoins', total_earned::integer,
        'totalPossibleCoins', 10000,
        'allClaimed', all_claimed,
        'steps', steps_json
      )
    )
  );
END $$;

-- Permissions
REVOKE ALL ON FUNCTION
  app.pick_daily_quest_definition(uuid, uuid[]),
  app.ensure_account_quests(uuid),
  app.drain_actor_quest_activity(uuid),
  app.evaluate_account_welcome_milestones(uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.pick_daily_quest_definition(uuid, uuid[]),
  app.ensure_account_quests(uuid),
  app.drain_actor_quest_activity(uuid),
  app.evaluate_account_welcome_milestones(uuid)
TO service_role;

REVOKE ALL ON FUNCTION
  app.sync_and_read_my_quests(uuid, integer),
  app.claim_starter_welcome_decks(text[]),
  app.save_onboarding_referral(text, text),
  app.read_my_onboarding()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.sync_and_read_my_quests(uuid, integer),
  app.claim_starter_welcome_decks(text[]),
  app.save_onboarding_referral(text, text),
  app.read_my_onboarding()
TO authenticated, service_role;

-- Optional pg_cron background sweep for finished Collection Play games
DO $$
BEGIN
  IF to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake_quest_activity_sweep',
      '*/2 * * * *',
      $cron$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT DISTINCT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            WHERE m.mode = 'collection'
              AND NOT EXISTS (
                SELECT 1 FROM app.match_seat ai
                WHERE ai.match_id = m.id AND ai.controller_kind <> 'human'
              )
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                LEFT JOIN app.activity_consumer_cursor c
                  ON c.consumer_key = 'quests-v1' AND c.game_id = g.id
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_quest_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $cron$
    );
  END IF;
END $$;

COMMIT;
