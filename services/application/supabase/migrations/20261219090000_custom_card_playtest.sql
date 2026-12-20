-- Non-patron Custom Card Playtest:
-- 1. Allow any signed-in account (free or supporter) to launch a private 1v1 mid-game
--    playtest match against a Basic Bot for any playable custom card they own, without
--    requiring Patreon supporter status or cluttering their Open Play deck shelf.
-- 2. Mark playtest rooms explicitly (`app.room.is_custom_playtest`) so supporter gates on
--    ordinary multiplayer custom lobbies, host deck sharing, and Open Play deck building
--    remain unchanged.
-- 3. Auto-select Seat 0 (human tester) to go first in `app.ensure_native_opening_selection`
--    so playtest games open directly into mid-game Turn 5 Precombat Main Phase.
BEGIN;

ALTER TABLE app.room
  ADD COLUMN IF NOT EXISTS is_custom_playtest boolean NOT NULL DEFAULT false;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
    WHERE conrelid = 'app.room'::regclass
      AND conname = 'room_custom_playtest_open_private'
  ) THEN
    ALTER TABLE app.room
      ADD CONSTRAINT room_custom_playtest_open_private
      CHECK (
        NOT is_custom_playtest
        OR (
          mode = 'open'
          AND NOT competitive
          AND visibility = 'private'
          AND allow_custom_cards
          AND NOT share_host_decks
        )
      );
  END IF;
END $$;

-- 1. Exempt strictly scoped private custom-card playtest rooms from the Patreon supporter
--    gate while keeping multiplayer custom lobbies and deck sharing gated at Adept+.
CREATE OR REPLACE FUNCTION app.guard_room_supporter_features() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF NEW.is_custom_playtest THEN
    IF TG_OP = 'UPDATE' AND NOT OLD.is_custom_playtest THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'cannot convert existing room into custom playtest';
    END IF;
    IF NEW.mode <> 'open' OR NEW.competitive OR NEW.visibility <> 'private'
       OR NOT NEW.allow_custom_cards OR NEW.share_host_decks THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'invalid custom playtest room';
    END IF;
    RETURN NEW;
  END IF;
  IF (
    (NEW.allow_custom_cards AND (TG_OP = 'INSERT' OR NOT OLD.allow_custom_cards))
    OR (NEW.share_host_decks AND (TG_OP = 'INSERT' OR NOT OLD.share_host_decks))
  ) AND NOT app.account_has_custom_cards_access(NEW.host_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supporter_required';
  END IF;
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS room_supporter_features_guard ON app.room;
CREATE TRIGGER room_supporter_features_guard
  BEFORE INSERT OR UPDATE OF allow_custom_cards, share_host_decks, host_id, is_custom_playtest ON app.room
  FOR EACH ROW EXECUTE FUNCTION app.guard_room_supporter_features();

-- 2. Allow ephemeral system_pool custom playtest decks to carry the owner's custom card
--    without inserting clutter decks into the player's Open Play deck shelf.
CREATE OR REPLACE FUNCTION app.guard_deck_custom_entry() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  rev_sealed timestamptz;
  deck_source_kind text;
  deck_mode text;
  deck_owner uuid;
  deck_pool_ref text;
  deck_manifest_ref text;
  card_owner uuid;
BEGIN
  IF TG_OP = 'DELETE' THEN
    IF current_setting('spellwake.deleting_unreferenced_deck', true) = 'on' THEN
      RETURN OLD;
    END IF;
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'saved deck custom entry is immutable';
  END IF;

  IF TG_OP = 'UPDATE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'saved deck custom entry is immutable';
  END IF;

  SELECT r.sealed_at, d.source_kind, d.mode, d.account_id, d.system_pool_ref, d.source_manifest_ref
  INTO rev_sealed, deck_source_kind, deck_mode, deck_owner, deck_pool_ref, deck_manifest_ref
  FROM app.deck_revision r
  JOIN app.deck d ON d.id = r.deck_id
  WHERE r.id = NEW.revision_id
  FOR NO KEY UPDATE OF r;

  IF NOT FOUND OR rev_sealed IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'deck revision does not accept custom entries';
  END IF;

  SELECT c.account_id INTO card_owner
  FROM app.custom_card_revision cr
  JOIN app.custom_card c ON c.id = cr.custom_card_id
  WHERE cr.id = NEW.custom_card_revision_id;

  IF card_owner IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom card revision unavailable';
  END IF;

  IF deck_mode <> 'open' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom cards are restricted to open play decks';
  END IF;

  IF deck_source_kind = 'account' THEN
    IF card_owner IS DISTINCT FROM deck_owner THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom card revision must belong to deck owner';
    END IF;
    RETURN NEW;
  END IF;

  IF deck_source_kind = 'system_pool'
     AND deck_pool_ref LIKE 'custom-playtest:%:human'
     AND deck_manifest_ref = 'custom-playtest:' || card_owner::text THEN
    RETURN NEW;
  END IF;

  RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'custom cards are restricted to open play account or playtest decks';
END $$;

-- 3. Allow human seats in custom playtest rooms to use their scoped ephemeral playtest deck.
CREATE OR REPLACE FUNCTION app.room_seat_can_use_deck(
  p_room uuid,
  p_actor uuid,
  p_revision uuid,
  p_controller_kind text
)
RETURNS boolean
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  lobby app.room;
  rev app.deck_revision;
  lib app.deck;
  has_custom boolean;
BEGIN
  IF p_room IS NULL OR p_revision IS NULL OR p_controller_kind NOT IN ('human', 'ai') THEN
    RETURN false;
  END IF;
  SELECT * INTO lobby FROM app.room WHERE id = p_room;
  SELECT * INTO rev FROM app.deck_revision WHERE id = p_revision AND sealed_at IS NOT NULL;
  IF lobby.id IS NULL OR rev.id IS NULL THEN
    RETURN false;
  END IF;

  IF lobby.launch_event_id IS NOT NULL AND EXISTS (
    SELECT 1
    FROM app.event ev
    JOIN app.event_participant ep
      ON ep.event_id = ev.id
     AND NOT ep.dropped
     AND ep.deck_revision_id = rev.id
     AND ep.controller_kind = p_controller_kind
    WHERE ev.id = lobby.launch_event_id
      AND ev.card_source IN ('booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed')
      AND (
        (p_controller_kind = 'human' AND ep.account_id = p_actor)
        OR (p_controller_kind = 'ai' AND p_actor = lobby.host_id)
      )
  ) THEN
    RETURN NOT app.deck_revision_has_custom_cards(rev.id);
  END IF;

  SELECT * INTO lib FROM app.deck WHERE id = rev.deck_id;
  IF p_controller_kind = 'ai' AND app.is_player_collection_room(lobby.id) THEN
    RETURN EXISTS (
      SELECT FROM app.ai_system_pool_entry pool
      JOIN app.format f ON f.key = pool.format_key
      WHERE pool.deck_id = lib.id AND pool.active AND pool.stage2_verified
        AND lib.source_kind = 'system_pool' AND lib.account_id IS NULL AND lib.mode = 'open'
        AND f.id = lobby.format_id AND lib.format_id = f.id AND lib.current_revision_id = rev.id
        AND p_actor = lobby.host_id AND NOT app.deck_revision_has_custom_cards(rev.id)
    );
  END IF;
  IF lib.id IS NULL OR lib.mode <> lobby.mode OR lib.format_id <> lobby.format_id THEN
    RETURN false;
  END IF;

  has_custom := app.deck_revision_has_custom_cards(rev.id);
  IF has_custom AND (NOT lobby.allow_custom_cards OR lobby.mode <> 'open' OR lobby.competitive) THEN
    RETURN false;
  END IF;
  IF has_custom AND EXISTS (
    SELECT 1
    FROM app.deck_custom_entry ce
    JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
    WHERE ce.revision_id = rev.id AND NOT cr.stage2_playable
  ) THEN
    RETURN false;
  END IF;

  IF p_controller_kind = 'human' THEN
    IF lobby.is_custom_playtest
       AND lib.source_kind = 'system_pool'
       AND lib.system_pool_ref = 'custom-playtest:' || lobby.id::text || ':human'
       AND lib.source_manifest_ref = 'custom-playtest:' || p_actor::text THEN
      RETURN true;
    END IF;
    IF lib.source_kind <> 'account' THEN
      RETURN false;
    END IF;
    IF lib.account_id = p_actor THEN
      RETURN true;
    END IF;
    RETURN lobby.mode = 'open'
      AND NOT lobby.competitive
      AND (lobby.share_host_decks OR (p_controller_kind = 'human' AND app.has_room_deck_loan(lobby.id, p_actor, rev.id)))
      AND lib.account_id = lobby.host_id;
  ELSE
    IF lib.source_kind = 'system_pool' THEN
      RETURN NOT has_custom;
    END IF;
    IF lib.source_kind <> 'account' THEN
      RETURN false;
    END IF;
    IF lib.account_id = p_actor THEN
      RETURN true;
    END IF;
    RETURN lobby.mode = 'open'
      AND NOT lobby.competitive
      AND (lobby.share_host_decks OR (p_controller_kind = 'human' AND app.has_room_deck_loan(lobby.id, p_actor, rev.id)))
      AND lib.account_id = lobby.host_id;
  END IF;
END
$fn$;

-- 4. Allow human seats in custom playtest matches to pass app.accept_match_decks with their
--    scoped ephemeral system_pool playtest deck.
DO $migration$
DECLARE
  v_def text;
  v_old text;
  v_new text;
BEGIN
  SELECT pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure)
    INTO v_def;

  IF strpos(v_def, 'custom-playtest:') = 0 THEN
    v_old := 'OR (seat.controller_kind = ''human'' AND NOT (source_match.event_id IS NOT NULL';
    v_new := 'OR (seat.controller_kind = ''human'' AND NOT (seat.sponsor_id IS NULL AND library.source_kind = ''system_pool'' AND library.system_pool_ref = ''custom-playtest:'' || source_match.room_id::text || '':human'' AND library.source_manifest_ref = ''custom-playtest:'' || seat.account_id::text AND EXISTS (SELECT 1 FROM app.room r WHERE r.id = source_match.room_id AND r.is_custom_playtest)) AND NOT (source_match.event_id IS NOT NULL';
    IF strpos(v_def, v_old) = 0 THEN
      RAISE EXCEPTION 'Could not find human seat deck check in app.accept_match_decks';
    END IF;
    v_def := replace(v_def, v_old, v_new);
    EXECUTE v_def;
  END IF;
END $migration$;

-- 5. Resolve human presentation cosmetics cleanly for custom playtest system_pool decks.
DO $migration$
DECLARE
  v_def text;
  v_old text;
  v_new text;
BEGIN
  SELECT pg_get_functiondef('app.read_native_human_presentation(uuid,uuid,uuid,uuid,jsonb)'::regprocedure)
    INTO v_def;

  IF strpos(v_def, 'custom-playtest:') = 0 THEN
    v_old := 'IF is_limited_event_deck THEN';
    v_new := 'IF is_limited_event_deck OR (library.source_kind = ''system_pool'' AND library.system_pool_ref = ''custom-playtest:'' || matched.room_id::text || '':human'' AND library.source_manifest_ref = ''custom-playtest:'' || owner_id::text AND EXISTS (SELECT 1 FROM app.room r WHERE r.id = matched.room_id AND r.is_custom_playtest)) THEN';
    IF strpos(v_def, v_old) = 0 THEN
      RAISE EXCEPTION 'Could not find is_limited_event_deck branch in app.read_native_human_presentation';
    END IF;
    v_def := replace(v_def, v_old, v_new);
    EXECUTE v_def;
  END IF;
END $migration$;

-- 6. For custom playtest games, release the multiplayer loading-screen wait immediately
--    and skip the opening dice roll wait by selecting Seat 0 (human) to go first so the
--    mid-game Turn 5 opening can commit in one step.
DO $migration$
DECLARE
  v_def text;
  v_old_wait text;
  v_new_wait text;
  v_old text;
  v_new text;
BEGIN
  SELECT pg_get_functiondef('app.ensure_native_opening_selection(uuid)'::regprocedure)
    INTO v_def;

  IF strpos(v_def, 'UPDATE app.opening_wait') = 0 THEN
    v_old_wait := '  IF EXISTS (SELECT FROM app.opening_wait WHERE game_id = p_game AND released_at IS NULL) THEN';
    v_new_wait := $wait$  IF EXISTS (SELECT 1 FROM app.room r WHERE r.id = m.room_id AND r.is_custom_playtest) THEN
    UPDATE app.opening_wait
    SET released_at = clock_timestamp()
    WHERE game_id = p_game AND released_at IS NULL AND canceled_at IS NULL;
  END IF;

  IF EXISTS (SELECT FROM app.opening_wait WHERE game_id = p_game AND released_at IS NULL) THEN$wait$;
    IF strpos(v_def, v_old_wait) > 0 THEN
      v_def := replace(v_def, v_old_wait, v_new_wait);
    END IF;
  END IF;

  IF strpos(v_def, 'is_custom_playtest') = 0 OR strpos(v_def, 'ARRAY[20::smallint, 1::smallint]') = 0 THEN
    v_old := '  IF g.game_index = 0 THEN';
    v_new := $patch$  IF g.game_index = 0 AND EXISTS (
    SELECT 1 FROM app.room r WHERE r.id = m.room_id AND r.is_custom_playtest
  ) THEN
    INSERT INTO app.native_opening_selection(game_id, chooser_id, first_id, rolls, roll_rounds)
    VALUES (p_game, seats[1], seats[1], ARRAY[20::smallint, 1::smallint], '[[20, 1]]'::jsonb)
    RETURNING * INTO STRICT choice;
    RETURN choice;
  END IF;

  IF g.game_index = 0 THEN$patch$;
    IF strpos(v_def, v_old) = 0 THEN
      RAISE EXCEPTION 'Could not find g.game_index = 0 branch in app.ensure_native_opening_selection';
    END IF;
    v_def := replace(v_def, v_old, v_new);
  END IF;

  EXECUTE v_def;
END $migration$;

-- 6b. Expose `isCustomPlaytest` on `app.read_native_admission_source(uuid)` so any background
--     opening worker that opens a reserved custom playtest game always uses the mid-game
--     playtest initializer instead of racing with a Turn 0 opening.
DO $migration$
DECLARE
  v_def text;
  v_old text;
  v_new text;
BEGIN
  SELECT replace(pg_get_functiondef('app.read_native_admission_source(uuid)'::regprocedure), chr(13), '')
    INTO v_def;

  IF strpos(v_def, '''isCustomPlaytest''') = 0 THEN
    v_old := '''allowCustomCards'', m.allow_custom_cards,';
    v_new := '''allowCustomCards'', m.allow_custom_cards, ''isCustomPlaytest'', EXISTS (SELECT 1 FROM app.room r WHERE r.id = m.room_id AND r.is_custom_playtest),';
    IF strpos(v_def, v_old) = 0 THEN
      RAISE EXCEPTION 'Could not find allowCustomCards snippet in app.read_native_admission_source';
    END IF;
    v_def := replace(v_def, v_old, v_new);
    EXECUTE v_def;
  END IF;
END $migration$;

-- 7. Service-role RPC to create a non-patron private Custom Card Playtest room with tailored
--    ephemeral 60-card decks (no deck-shelf clutter) and a Basic Bot opponent (`ai_tier = 'normal'`).
CREATE OR REPLACE FUNCTION app.create_custom_card_playtest_room_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_custom_card_revision_id uuid,
  p_profile_id uuid,
  p_human_entries jsonb,
  p_bot_entries jsonb
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  rev app.custom_card_revision;
  defaults app.profile;
  fmt_id uuid;
  human_deck_id uuid;
  human_deck_rev_id uuid;
  bot_deck_id uuid;
  bot_deck_rev_id uuid;
  v_room_id uuid;
  v_ai_slot_id uuid;
  v_room_rev numeric;
  entry jsonb;
  v_def_id uuid;
  v_printing_id uuid;
  v_qty integer;
  human_official_total integer := 0;
  bot_official_total integer := 0;
  boot_result jsonb;
  quota_day date;
  used_basic integer := 0;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'custom playtest requires read committed retry';
  END IF;
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_custom_card_revision_id IS NULL OR p_custom_card_revision_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_profile_id IS NULL OR p_profile_id = '00000000-0000-0000-0000-000000000000'::uuid
     OR jsonb_typeof(p_human_entries) IS DISTINCT FROM 'array'
     OR jsonb_typeof(p_bot_entries) IS DISTINCT FROM 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id,
    p_request,
    'custom_card_playtest_v1',
    p_custom_card_revision_id::text,
    jsonb_build_object(
      'customCardRevisionId', p_custom_card_revision_id,
      'profileId', p_profile_id
    )
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;

  IF app.account_has_active_match(player.id, NULL) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('match', 'already in an active match'));
  END IF;

  quota_day := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  SELECT COALESCE(u.used_basic_matches, 0) INTO used_basic
  FROM app.ai_usage_daily u
  WHERE u.account_id = player.id AND u.usage_day = quota_day;
  IF COALESCE(used_basic, 0) >= app.basic_ai_daily_cap_for_account(player.id) THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('basicAiQuota', 'Basic Bots are cooling down. Try again tomorrow.')
    );
  END IF;

  SELECT r.* INTO rev
  FROM app.custom_card_revision r
  JOIN app.custom_card c ON c.id = r.custom_card_id
  WHERE r.id = p_custom_card_revision_id AND c.account_id = player.id;
  IF rev.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('card', 'unavailable'));
  END IF;
  IF NOT rev.stage2_playable THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('card', 'not_playable'));
  END IF;

  SELECT f.id INTO fmt_id FROM app.format f WHERE f.key = 'vintage' LIMIT 1;
  IF fmt_id IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.table_profile_revision p
    WHERE p.id = p_profile_id
      AND p.admission_qualification_ref IS NOT NULL
      AND p.planar_pool_ref IS NULL
      AND p.minimum_seats <= 2
      AND p.seat_capacity >= 2
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('format', 'unavailable'));
  END IF;

  SELECT * INTO STRICT defaults FROM app.profile WHERE account_id = player.id FOR SHARE;

  INSERT INTO app.room(
    host_id, format_id, profile_id, mode, competitive, visibility, state, revision,
    structure, allow_custom_cards, share_host_decks, is_custom_playtest
  ) VALUES (
    player.id, fmt_id, p_profile_id, 'open', false, 'private', 'lobby', 0,
    'bo1', true, false, true
  ) RETURNING id, revision INTO v_room_id, v_room_rev;

  -- Build ephemeral system_pool Human playtest deck (4x custom card + 56 curated official cards).
  INSERT INTO app.deck(
    account_id, source_kind, system_pool_ref, source_manifest_ref, mode, format_id, name,
    back_id, sleeve_id, dice_id, playmat_id, face_custom_card_revision_id
  ) VALUES (
    NULL,
    'system_pool',
    'custom-playtest:' || v_room_id::text || ':human',
    'custom-playtest:' || player.id::text,
    'open',
    fmt_id,
    left('Playtest: ' || rev.name, 120),
    defaults.default_back_id,
    defaults.default_sleeve_id,
    defaults.default_dice_id,
    defaults.default_playmat_id,
    rev.id
  ) RETURNING id INTO human_deck_id;

  INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
  VALUES (human_deck_id, 1, clock_timestamp())
  RETURNING id INTO human_deck_rev_id;

  INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
  VALUES (human_deck_rev_id, rev.id, 'main', 4);

  FOR entry IN SELECT value FROM jsonb_array_elements(p_human_entries) LOOP
    v_qty := COALESCE((entry->>'quantity')::integer, 0);
    IF v_qty <= 0 OR v_qty > 60 THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'invalid'));
    END IF;
    SELECT cd.id INTO v_def_id
    FROM app.card_definition cd
    WHERE cd.oracle_ref = entry->>'oracleRef'
      AND app.catalogue_source_visible(cd.catalogue_receipt_id)
    LIMIT 1;
    IF v_def_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'card unavailable'));
    END IF;
    SELECT p.id INTO v_printing_id
    FROM app.printing p
    WHERE p.definition_id = v_def_id
      AND p.image_ref IS NOT NULL
      AND COALESCE(p.border_color, 'black') <> 'white'
    ORDER BY
      (COALESCE(p.border_color, '') = 'black') DESC,
      (p.finish = 'nonfoil') DESC,
      (COALESCE(p.is_universes_beyond, false) = false) DESC,
      (COALESCE(p.square_corners, false) = false) DESC,
      p.id ASC
    LIMIT 1;
    INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
    VALUES (human_deck_rev_id, v_def_id, v_printing_id, 'main', v_qty);
    human_official_total := human_official_total + v_qty;
  END LOOP;

  IF human_official_total < 56 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'incomplete'));
  END IF;

  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = human_deck_rev_id;
  UPDATE app.deck SET current_revision_id = human_deck_rev_id WHERE id = human_deck_id;

  -- Build ephemeral system_pool Basic Bot opponent deck (60 official cards).
  INSERT INTO app.deck(
    account_id, source_kind, system_pool_ref, source_manifest_ref, mode, format_id, name,
    back_id, sleeve_id, dice_id, playmat_id
  ) VALUES (
    NULL,
    'system_pool',
    'custom-playtest:' || v_room_id::text || ':bot',
    'custom-playtest-bot-v1',
    'open',
    fmt_id,
    'Playtest Opponent',
    defaults.default_back_id,
    defaults.default_sleeve_id,
    defaults.default_dice_id,
    defaults.default_playmat_id
  ) RETURNING id INTO bot_deck_id;

  INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
  VALUES (bot_deck_id, 1, clock_timestamp())
  RETURNING id INTO bot_deck_rev_id;

  FOR entry IN SELECT value FROM jsonb_array_elements(p_bot_entries) LOOP
    v_qty := COALESCE((entry->>'quantity')::integer, 0);
    IF v_qty <= 0 OR v_qty > 60 THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'invalid'));
    END IF;
    SELECT cd.id INTO v_def_id
    FROM app.card_definition cd
    WHERE cd.oracle_ref = entry->>'oracleRef'
      AND app.catalogue_source_visible(cd.catalogue_receipt_id)
    LIMIT 1;
    IF v_def_id IS NULL THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'card unavailable'));
    END IF;
    SELECT p.id INTO v_printing_id
    FROM app.printing p
    WHERE p.definition_id = v_def_id
      AND p.image_ref IS NOT NULL
      AND COALESCE(p.border_color, 'black') <> 'white'
    ORDER BY
      (COALESCE(p.border_color, '') = 'black') DESC,
      (p.finish = 'nonfoil') DESC,
      (COALESCE(p.is_universes_beyond, false) = false) DESC,
      (COALESCE(p.square_corners, false) = false) DESC,
      p.id ASC
    LIMIT 1;
    INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
    VALUES (bot_deck_rev_id, v_def_id, v_printing_id, 'main', v_qty);
    bot_official_total := bot_official_total + v_qty;
  END LOOP;

  IF bot_official_total < 60 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'incomplete'));
  END IF;

  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = bot_deck_rev_id;
  UPDATE app.deck SET current_revision_id = bot_deck_rev_id WHERE id = bot_deck_id;

  INSERT INTO app.room_slot(room_id, account_id, seat_index, controller_kind, deck_revision_id, ready)
  VALUES (v_room_id, player.id, 0, 'human', human_deck_rev_id, true);

  INSERT INTO app.room_slot(room_id, sponsor_id, seat_index, controller_kind, ai_tier, deck_revision_id, ready)
  VALUES (v_room_id, player.id, 1, 'ai', 'normal', bot_deck_rev_id, false)
  RETURNING id INTO v_ai_slot_id;

  boot_result := app.bootstrap_ai_slot(player.id, v_ai_slot_id, v_room_rev, bot_deck_rev_id, gen_random_uuid());
  IF boot_result->>'status' IS DISTINCT FROM 'success' THEN
    RETURN app.finish_account_command(receipt.id, false, COALESCE(boot_result->'data', jsonb_build_object('ai', 'unavailable')));
  END IF;

  SELECT revision INTO v_room_rev FROM app.room WHERE id = v_room_id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'roomId', v_room_id,
      'revision', v_room_rev::text
    )
  );
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

-- 8. Poll/advance a custom playtest room once its Basic Bot binding becomes ready.
CREATE OR REPLACE FUNCTION app.read_custom_playtest_room_state(p_room uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  lobby app.room;
  launched app.match;
BEGIN
  IF p_room IS NULL OR p_room = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'invalid'));
  END IF;

  SELECT * INTO lobby FROM app.room WHERE id = p_room AND is_custom_playtest FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'unavailable'));
  END IF;

  SELECT * INTO launched FROM app.match WHERE room_id = lobby.id LIMIT 1;
  IF FOUND THEN
    IF launched.state = 'active' AND launched.current_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'active', 'matchId', launched.id, 'gameId', launched.current_game_id));
    ELSIF launched.state = 'ready' AND launched.reserved_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'reserved', 'matchId', launched.id, 'gameId', launched.reserved_game_id));
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'already resolved'));
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.room_slot
    WHERE room_id = lobby.id AND retired_at IS NULL AND controller_kind = 'ai'
      AND NOT app.ai_slot_ready(id)
  ) THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'preparing'));
  END IF;

  IF lobby.state = 'lobby' THEN
    UPDATE app.room_slot SET ready = true
    WHERE room_id = lobby.id AND retired_at IS NULL AND controller_kind = 'human';
    UPDATE app.room
    SET state = 'countdown', countdown_at = clock_timestamp(), revision = revision + 1
    WHERE id = lobby.id
    RETURNING * INTO lobby;
  END IF;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'phase', 'ready', 'roomId', lobby.id, 'revision', lobby.revision::text));
END $$;

REVOKE ALL ON FUNCTION
  app.create_custom_card_playtest_room_command(uuid, uuid, uuid, uuid, uuid, jsonb, jsonb),
  app.read_custom_playtest_room_state(uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.create_custom_card_playtest_room_command(uuid, uuid, uuid, uuid, uuid, jsonb, jsonb),
  app.read_custom_playtest_room_state(uuid)
TO service_role;

COMMIT;
