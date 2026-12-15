-- Flexible Collection Play scheduled events, pricing, multi-pod caps,
-- Commander Bracket (3/4/5) enforcement, Premodern, EU-prime Canadian Highlander,
-- and 3-flight daily + distinct weekend scheduling.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Relax rigid Swiss pricing constraint & add Commander Bracket enforcement
-- ---------------------------------------------------------------------------
ALTER TABLE app.swiss_tournament
  ADD COLUMN IF NOT EXISTS commander_bracket smallint
    CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5);

ALTER TABLE app.swiss_tournament
  DROP CONSTRAINT IF EXISTS swiss_tournament_check;

ALTER TABLE app.swiss_tournament
  ADD CONSTRAINT swiss_tournament_pricing_check CHECK (
    (play_mode = 'open' AND entry_coins = 0 AND burn_coins = 0)
    OR (
      play_mode = 'collection'
      AND entry_coins >= 0
      AND burn_coins >= 0
      AND burn_coins <= entry_coins
    )
  );

-- Update Swiss registration RPC to enforce Commander Bracket when set on the tournament.
CREATE OR REPLACE FUNCTION app.register_swiss_tournament(
  p_actor uuid,
  p_tournament uuid,
  p_deck_revision uuid,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  t app.swiss_tournament;
  reg_id uuid := gen_random_uuid();
  reg_count integer;
  deck_bracket smallint;
  owner uuid;
  coin uuid;
  coin_inv uuid;
  operation uuid;
  hold uuid;
BEGIN
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'swiss_register',
    p_tournament::text,
    jsonb_build_object('deckRevisionId', p_deck_revision)
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO t FROM app.swiss_tournament WHERE id = p_tournament FOR UPDATE;
  IF NOT FOUND OR t.state <> 'registering' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('tournament', 'tournament registration is closed'));
  END IF;
  IF t.play_mode = 'collection' AND app.account_trade_restricted(p_actor) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('restriction', 'collection weekly swiss tournaments unlock at account maturity (7 days and 25 real matchmade PvP games)')
    );
  END IF;
  IF p_deck_revision IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id
    WHERE r.id = p_deck_revision AND d.account_id = p_actor AND d.format_id = t.format_id
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'valid owned deck matching the tournament format is required'));
  END IF;

  IF t.commander_bracket IS NOT NULL THEN
    SELECT a.assessed_bracket INTO deck_bracket
    FROM app.deck_bracket_assessment a
    WHERE a.deck_revision_id = p_deck_revision
      AND a.owner_account_id = p_actor;

    IF deck_bracket IS NULL OR deck_bracket <> t.commander_bracket THEN
      RETURN app.finish_account_command(
        receipt.id,
        false,
        jsonb_build_object(
          'bracket',
          format('deck must be assessed in Commander Bracket %s to enter this event', t.commander_bracket)
        )
      );
    END IF;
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

-- ---------------------------------------------------------------------------
-- 2. Relax rigid Limited seat/pack/pricing constraints for multi-pod & prerelease
-- ---------------------------------------------------------------------------
ALTER TABLE app.limited_event
  ADD COLUMN IF NOT EXISTS required_product_kind text;

ALTER TABLE app.limited_event
  DROP CONSTRAINT IF EXISTS limited_event_max_seats_check,
  DROP CONSTRAINT IF EXISTS limited_event_entry_pack_count_check,
  DROP CONSTRAINT IF EXISTS limited_event_check5;

ALTER TABLE app.limited_event
  ADD CONSTRAINT limited_event_max_seats_check CHECK (max_seats BETWEEN 2 AND 128),
  ADD CONSTRAINT limited_event_entry_pack_count_check CHECK (entry_pack_count BETWEEN 0 AND 12),
  ADD CONSTRAINT limited_event_pricing_check CHECK (
    (economy_mode = 'open_free' AND entry_coins = 0 AND entry_pack_count = 0 AND burn_coins = 0)
    OR (
      economy_mode IN ('new_player_phantom_draft', 'collection_phantom_draft', 'collection_phantom_sealed')
      AND entry_pack_count = 0
      AND entry_coins >= 0
      AND burn_coins >= 0
      AND burn_coins <= entry_coins
    )
    OR (
      economy_mode IN ('collection_keeper_draft', 'collection_keeper_sealed')
      AND entry_pack_count >= 1
      AND entry_coins >= 0
      AND burn_coins >= 0
      AND burn_coins <= entry_coins
    )
  );

-- ---------------------------------------------------------------------------
-- 3. Extend collection_event_schedule & collection_scheduled_occurrence
-- ---------------------------------------------------------------------------
ALTER TABLE app.collection_event_schedule
  ADD COLUMN IF NOT EXISTS flight_label text,
  ADD COLUMN IF NOT EXISTS commander_bracket smallint
    CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5),
  ADD COLUMN IF NOT EXISTS rotation_formats text[],
  ADD COLUMN IF NOT EXISTS rotation_titles text[];

ALTER TABLE app.collection_event_schedule
  DROP CONSTRAINT IF EXISTS collection_event_schedule_rotation_check;

ALTER TABLE app.collection_event_schedule
  ADD CONSTRAINT collection_event_schedule_rotation_check CHECK (
    (rotation_formats IS NULL AND rotation_titles IS NULL)
    OR (
      rotation_formats IS NOT NULL
      AND cardinality(rotation_formats) >= 1
      AND (rotation_titles IS NULL OR cardinality(rotation_titles) = cardinality(rotation_formats))
    )
  );

ALTER TABLE app.collection_event_schedule
  DROP CONSTRAINT IF EXISTS collection_event_schedule_event_kind_check;

ALTER TABLE app.collection_event_schedule
  ADD CONSTRAINT collection_event_schedule_event_kind_check CHECK (event_kind IN (
    'weekly_swiss',
    'spotlight_flashback_draft',
    'friday_night_draft',
    'weekend_major_swiss',
    'commander_bracket_showcase',
    'sealed_challenge',
    'phantom_preview_constructed',
    'quarterly_prerelease_sealed',
    'quarterly_prerelease_draft',
    'quarterly_prerelease_two_headed_giant'
  ));

GRANT SELECT (flight_label, commander_bracket, rotation_formats, rotation_titles)
  ON app.collection_event_schedule TO authenticated;

ALTER TABLE app.collection_scheduled_occurrence
  ADD COLUMN IF NOT EXISTS flight_label text,
  ADD COLUMN IF NOT EXISTS commander_bracket smallint
    CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5),
  ADD COLUMN IF NOT EXISTS entry_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (entry_coins >= 0 AND scale(entry_coins) = 0),
  ADD COLUMN IF NOT EXISTS burn_coins numeric(78,0) NOT NULL DEFAULT 0
    CHECK (burn_coins >= 0 AND burn_coins <= entry_coins AND scale(burn_coins) = 0),
  ADD COLUMN IF NOT EXISTS required_product_kind text,
  ADD COLUMN IF NOT EXISTS required_product_qty integer NOT NULL DEFAULT 0
    CHECK (required_product_qty >= 0),
  ADD COLUMN IF NOT EXISTS min_players integer NOT NULL DEFAULT 8
    CHECK (min_players >= 2),
  ADD COLUMN IF NOT EXISTS max_players integer NOT NULL DEFAULT 64
    CHECK (max_players >= min_players),
  ADD COLUMN IF NOT EXISTS trophy_title text NOT NULL DEFAULT '';

GRANT SELECT (
  flight_label,
  commander_bracket,
  entry_coins,
  burn_coins,
  required_product_kind,
  required_product_qty,
  min_players,
  max_players,
  trophy_title
) ON app.collection_scheduled_occurrence TO authenticated;

-- ---------------------------------------------------------------------------
-- 4. Replace legacy single-slot weekly schedule with 3-flight weekday coverage,
--    Premodern day, distinct weekend Majors/Flashback/Sealed, and Commander Day
--    (Brackets 3, 4, 5 + EU-prime Canadian Highlander).
-- ---------------------------------------------------------------------------
UPDATE app.collection_event_schedule
SET enabled = false
WHERE slot_key IN (
  'mon-pauper-swiss',
  'tue-standard-swiss',
  'wed-flashback-draft',
  'thu-modern-swiss',
  'fri-fnm-draft',
  'sat-weekend-major',
  'sun-sealed-challenge'
);

INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  commander_bracket, rotation_formats, rotation_titles,
  entry_coins, burn_coins, required_product_kind, required_product_qty,
  min_players, max_players, trophy_title, enabled
) VALUES
  -- Monday: Pauper Day (3 evenly spaced 8h global flights)
  ('mon-pauper-na',    0,  1, 'Americas Prime', 'weekly_swiss', 'Monday Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Monday Pauper Champion', true),
  ('mon-pauper-apac',  0,  9, 'APAC Prime',     'weekly_swiss', 'Monday Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Monday Pauper Champion', true),
  ('mon-pauper-eu',    0, 17, 'Europe Prime',   'weekly_swiss', 'Monday Pauper Weekly Swiss', 'pauper', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Monday Pauper Champion', true),

  -- Tuesday: Standard Day (3 evenly spaced 8h global flights)
  ('tue-standard-na',   1,  1, 'Americas Prime', 'weekly_swiss', 'Tuesday Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Tuesday Standard Champion', true),
  ('tue-standard-apac', 1,  9, 'APAC Prime',     'weekly_swiss', 'Tuesday Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Tuesday Standard Champion', true),
  ('tue-standard-eu',   1, 17, 'Europe Prime',   'weekly_swiss', 'Tuesday Standard Weekly Swiss', 'standard', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Tuesday Standard Champion', true),

  -- Wednesday: Premodern Day (3 evenly spaced 8h global flights)
  ('wed-premodern-na',   2,  1, 'Americas Prime', 'weekly_swiss', 'Wednesday Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Wednesday Premodern Champion', true),
  ('wed-premodern-apac', 2,  9, 'APAC Prime',     'weekly_swiss', 'Wednesday Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Wednesday Premodern Champion', true),
  ('wed-premodern-eu',   2, 17, 'Europe Prime',   'weekly_swiss', 'Wednesday Premodern Weekly Swiss', 'premodern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Wednesday Premodern Champion', true),

  -- Thursday: Modern Day (3 evenly spaced 8h global flights)
  ('thu-modern-na',   3,  1, 'Americas Prime', 'weekly_swiss', 'Thursday Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Thursday Modern Champion', true),
  ('thu-modern-apac', 3,  9, 'APAC Prime',     'weekly_swiss', 'Thursday Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Thursday Modern Champion', true),
  ('thu-modern-eu',   3, 17, 'Europe Prime',   'weekly_swiss', 'Thursday Modern Weekly Swiss', 'modern', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Thursday Modern Champion', true),

  -- Friday: Keeper Draft Day (3 evenly spaced 8h global flights, multi-pod capable)
  ('fri-draft-na',   4,  1, 'Americas Prime', 'friday_night_draft', 'Friday Night Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-apac', 4,  9, 'APAC Prime',     'friday_night_draft', 'Friday Night Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),
  ('fri-draft-eu',   4, 17, 'Europe Prime',   'friday_night_draft', 'Friday Night Keeper Draft', 'draft', NULL, NULL, NULL, 600, 200, 'play_booster', 3, 8, 64, 'FNM Draft 3-0 Trophy', true),

  -- Saturday (Weekend Schedule): Rotating Weekend Majors + Spotlight Flashback Draft
  (
    'sat-major-early', 5, 16, 'Weekend Early', 'weekend_major_swiss', 'Saturday Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Saturday Legacy Major', 'Saturday Pioneer Major', 'Saturday Premodern Major', 'Saturday Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),
  (
    'sat-flashback-draft', 5, 18, 'Weekend Prime', 'spotlight_flashback_draft', 'Saturday Spotlight Flashback Draft', 'draft', NULL,
    NULL, NULL,
    600, 200, 'draft_booster', 3, 8, 64, 'Flashback Draft 3-0 Trophy', true
  ),
  (
    'sat-major-late', 5, 21, 'Weekend Americas', 'weekend_major_swiss', 'Saturday Weekend Major Swiss', 'legacy', NULL,
    ARRAY['legacy', 'pioneer', 'premodern', 'vintage'],
    ARRAY['Saturday Legacy Major', 'Saturday Pioneer Major', 'Saturday Premodern Major', 'Saturday Vintage Major'],
    500, 75, NULL, 0, 8, 128, 'Weekend Major Champion', true
  ),

  -- Sunday (Weekend Schedule): Commander Day (Brackets 3, 4, 5) + EU-Prime Canadian Highlander + Keeper Sealed Challenge
  ('sun-commander-b3', 6, 16, 'Bracket 3', 'commander_bracket_showcase', 'Sunday Commander Bracket 3 Tournament', 'commander', 3, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 3 Champion', true),
  ('sun-sealed-challenge', 6, 17, 'Weekend Prime', 'sealed_challenge', 'Sunday Keeper Sealed Challenge', 'sealed', NULL, NULL, NULL, 600, 200, 'play_booster', 6, 8, 64, 'Sunday Sealed Champion', true),
  ('sun-canlander-eu', 6, 18, 'Europe Prime', 'weekly_swiss', 'Sunday Canadian Highlander Weekly', 'canadian-highlander', NULL, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Canadian Highlander Champion', true),
  ('sun-commander-b4', 6, 19, 'Bracket 4', 'commander_bracket_showcase', 'Sunday Commander Bracket 4 Tournament', 'commander', 4, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'Commander Bracket 4 Champion', true),
  ('sun-commander-b5', 6, 22, 'Bracket 5 · cEDH', 'commander_bracket_showcase', 'Sunday cEDH (Bracket 5) Tournament', 'commander', 5, NULL, NULL, 500, 75, NULL, 0, 8, 64, 'cEDH Bracket 5 Champion', true)
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  flight_label = EXCLUDED.flight_label,
  event_kind = EXCLUDED.event_kind,
  title = EXCLUDED.title,
  format_key = EXCLUDED.format_key,
  commander_bracket = EXCLUDED.commander_bracket,
  rotation_formats = EXCLUDED.rotation_formats,
  rotation_titles = EXCLUDED.rotation_titles,
  entry_coins = EXCLUDED.entry_coins,
  burn_coins = EXCLUDED.burn_coins,
  required_product_kind = EXCLUDED.required_product_kind,
  required_product_qty = EXCLUDED.required_product_qty,
  min_players = EXCLUDED.min_players,
  max_players = EXCLUDED.max_players,
  trophy_title = EXCLUDED.trophy_title,
  enabled = EXCLUDED.enabled;

-- ---------------------------------------------------------------------------
-- 5. Update calendar horizon materializer & read RPC to carry full metadata
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  slot_row app.collection_event_schedule;
  rel_row app.automated_release_schedule;
  week_idx integer;
  rot_len integer;
  rot_pos integer;
  eff_format text;
  eff_title text;
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;

    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule WHERE enabled AND weekday = iso_dow
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      IF slot_row.rotation_formats IS NOT NULL AND cardinality(slot_row.rotation_formats) > 0 THEN
        rot_len := cardinality(slot_row.rotation_formats);
        rot_pos := mod(abs(week_idx), rot_len) + 1;
        eff_format := slot_row.rotation_formats[rot_pos];
        IF slot_row.rotation_titles IS NOT NULL AND cardinality(slot_row.rotation_titles) = rot_len THEN
          eff_title := slot_row.rotation_titles[rot_pos];
        END IF;
      END IF;
      event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key,
        schedule_id,
        event_kind,
        title,
        format_key,
        set_code,
        starts_at,
        flight_label,
        commander_bracket,
        entry_coins,
        burn_coins,
        required_product_kind,
        required_product_qty,
        min_players,
        max_players,
        trophy_title
      ) VALUES (
        slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD'),
        slot_row.id,
        slot_row.event_kind,
        left(eff_title, 160),
        eff_format,
        NULL,
        event_ts,
        slot_row.flight_label,
        slot_row.commander_bracket,
        slot_row.entry_coins,
        slot_row.burn_coins,
        slot_row.required_product_kind,
        slot_row.required_product_qty,
        slot_row.min_players,
        slot_row.max_players,
        slot_row.trophy_title
      ) ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
    END LOOP;

    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase = 'spoiler_phantom_preview'
         AND target_date < (rel_row.global_release_date - 8)
         AND iso_dow IN (4, 6) THEN
        event_ts := (target_date::timestamp + interval '19 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'phantom-preview:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'phantom_preview_constructed',
          safe_set_name || ' Phantom Preview Constructed',
          'future',
          rel_row.set_code,
          event_ts,
          'Spoiler Preview',
          NULL,
          400,
          100,
          NULL,
          0,
          8,
          64,
          upper(rel_row.set_code) || ' Preview Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;
      END IF;

      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 8) AND (rel_row.global_release_date - 5) THEN
        event_ts := (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_sealed',
          safe_set_name || ' Pre-Prerelease Sealed',
          'sealed',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          200,
          'prerelease_pack',
          1,
          8,
          64,
          upper(rel_row.set_code) || ' Prerelease Champion'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        event_ts := (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
          flight_label, commander_bracket, entry_coins, burn_coins,
          required_product_kind, required_product_qty, min_players, max_players, trophy_title
        ) VALUES (
          'prerelease-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_draft',
          safe_set_name || ' Pre-Prerelease Draft',
          'draft',
          rel_row.set_code,
          event_ts,
          'Prerelease',
          NULL,
          600,
          200,
          'play_booster',
          3,
          8,
          64,
          upper(rel_row.set_code) || ' Pre-Prerelease Draft Trophy'
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        IF iso_dow IN (5, 6) THEN
          event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
          INSERT INTO app.collection_scheduled_occurrence (
            idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at,
            flight_label, commander_bracket, entry_coins, burn_coins,
            required_product_kind, required_product_qty, min_players, max_players, trophy_title
          ) VALUES (
            'prerelease-2hg:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
            NULL,
            'quarterly_prerelease_two_headed_giant',
            safe_set_name || ' Pre-Prerelease 2HG',
            'sealed',
            rel_row.set_code,
            event_ts,
            'Prerelease 2HG',
            NULL,
            600,
            200,
            'prerelease_pack',
            1,
            4,
            32,
            upper(rel_row.set_code) || ' 2HG Prerelease Champion'
          ) ON CONFLICT (idempotency_key) DO NOTHING;
          GET DIAGNOSTICS row_added = ROW_COUNT;
          inserted_count := inserted_count + row_added;
        END IF;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

CREATE OR REPLACE FUNCTION app.read_collection_event_calendar(p_from timestamptz, p_until timestamptz) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  window_from timestamptz := coalesce(p_from, clock_timestamp());
  window_until timestamptz := coalesce(p_until, window_from + interval '14 days');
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

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', o.id,
    'idempotencyKey', o.idempotency_key,
    'eventKind', o.event_kind,
    'title', o.title,
    'formatKey', o.format_key,
    'setCode', o.set_code,
    'flightLabel', o.flight_label,
    'commanderBracket', o.commander_bracket,
    'entryCoins', o.entry_coins::bigint,
    'burnCoins', o.burn_coins::bigint,
    'requiredProductKind', o.required_product_kind,
    'requiredProductQty', o.required_product_qty,
    'minPlayers', o.min_players,
    'maxPlayers', o.max_players,
    'trophyTitle', o.trophy_title,
    'startsAt', to_char(o.starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
    'limitedEventId', o.limited_event_id,
    'swissTournamentId', o.swiss_tournament_id,
    'state', o.state
  ) ORDER BY o.starts_at ASC, o.idempotency_key ASC), '[]'::jsonb)
  INTO items
  FROM app.collection_scheduled_occurrence o
  WHERE o.starts_at >= window_from
    AND o.starts_at <= window_until
    AND o.state <> 'canceled';

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('occurrences', items));
END $$;

COMMIT;
