-- Patreon Adept tier adjustments:
-- 1. Adept (rank 2) Advanced AI daily quota: 10 -> 8 matches/day.
-- 2. Playable Custom Magic (Quick Test vs. Bot, allow_custom_cards / share_host_decks
--    in Open Play lobbies, and future Open Play Custom Cubes) now requires
--    Adept tier or higher (rank >= 2: Adept, Mage, Archmage, Benefactor).
BEGIN;

-- 1. Canonical Adept+ entitlement check for Playable Custom Magic features.
CREATE OR REPLACE FUNCTION app.account_has_custom_cards_access(p_account uuid) RETURNS boolean
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  active_tier_id uuid;
  tier_row app.supporter_tier;
BEGIN
  IF p_account IS NULL THEN
    RETURN false;
  END IF;
  active_tier_id := app.active_supporter_tier(p_account);
  IF active_tier_id IS NULL THEN
    RETURN false;
  END IF;
  SELECT * INTO tier_row FROM app.supporter_tier WHERE id = active_tier_id;
  IF tier_row.id IS NULL THEN
    RETURN false;
  END IF;
  RETURN tier_row.rank >= 2
    OR app.active_supporter_tier_slug(p_account) IN ('adept', 'mage', 'archmage', 'benefactor');
END $$;

REVOKE ALL ON FUNCTION app.account_has_custom_cards_access(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 2. Update Adept (rank 2) daily Advanced AI match quota from 10 to 8.
CREATE OR REPLACE FUNCTION app.ai_daily_quota_for_account(p_account uuid)
RETURNS TABLE(daily_limit integer, display_unlimited boolean, hard_cap integer, tier_name text)
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  active_tier_id uuid;
  tier_row app.supporter_tier;
BEGIN
  active_tier_id := app.active_supporter_tier(p_account);
  IF active_tier_id IS NOT NULL THEN
    SELECT * INTO tier_row FROM app.supporter_tier WHERE id = active_tier_id;
  END IF;
  IF tier_row.id IS NULL THEN
    RETURN QUERY SELECT 3, false, 250, 'Free'::text;
  ELSIF tier_row.rank >= 5 THEN
    RETURN QUERY SELECT NULL::integer, true, 250, tier_row.name;
  ELSIF tier_row.rank = 4 THEN
    RETURN QUERY SELECT 60, false, 250, tier_row.name;
  ELSIF tier_row.rank = 3 THEN
    RETURN QUERY SELECT 20, false, 250, tier_row.name;
  ELSIF tier_row.rank = 2 THEN
    RETURN QUERY SELECT 8, false, 250, tier_row.name;
  ELSE
    RETURN QUERY SELECT 3, false, 250, tier_row.name;
  END IF;
END $$;

REVOKE ALL ON FUNCTION app.ai_daily_quota_for_account(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 3. Require Adept+ on room trigger, room options RPC, and Quick Test RPC.
CREATE OR REPLACE FUNCTION app.guard_room_supporter_features() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF (
    (NEW.allow_custom_cards AND (TG_OP = 'INSERT' OR NOT OLD.allow_custom_cards))
    OR (NEW.share_host_decks AND (TG_OP = 'INSERT' OR NOT OLD.share_host_decks))
  ) AND NOT app.account_has_custom_cards_access(NEW.host_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supporter_required';
  END IF;
  RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION app.update_room_options(
  p_room uuid,
  p_format_id uuid,
  p_ai_difficulty text,
  p_planechase_enabled boolean,
  p_range_of_influence integer,
  p_allow_custom_cards boolean DEFAULT NULL,
  p_share_host_decks boolean DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  r app.room;
  next_allow_custom boolean;
  next_share_decks boolean;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO r FROM app.room WHERE id = p_room FOR UPDATE;
  IF r.id IS NULL OR r.host_id <> actor OR r.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'unavailable'));
  END IF;
  IF p_format_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM app.format WHERE id = p_format_id) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('format', 'invalid'));
  END IF;
  IF p_ai_difficulty IS NOT NULL AND p_ai_difficulty NOT IN ('casual', 'standard', 'competitive') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('aiDifficulty', 'invalid'));
  END IF;
  IF p_range_of_influence IS NOT NULL AND p_range_of_influence NOT BETWEEN 1 AND 5 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('rangeOfInfluence', 'invalid'));
  END IF;

  next_allow_custom := COALESCE(p_allow_custom_cards, r.allow_custom_cards);
  next_share_decks := COALESCE(p_share_host_decks, r.share_host_decks);

  IF (next_allow_custom OR next_share_decks) AND (r.mode <> 'open' OR r.competitive) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('mode', 'open_play_required'));
  END IF;

  IF ((next_allow_custom AND NOT r.allow_custom_cards) OR (next_share_decks AND NOT r.share_host_decks))
     AND NOT app.account_has_custom_cards_access(actor) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('supporter', 'supporter_required'));
  END IF;

  UPDATE app.room
  SET
    format_id = COALESCE(p_format_id, format_id),
    ai_difficulty = COALESCE(p_ai_difficulty, ai_difficulty),
    planechase_enabled = COALESCE(p_planechase_enabled, planechase_enabled),
    range_of_influence = COALESCE(p_range_of_influence, range_of_influence),
    allow_custom_cards = next_allow_custom,
    share_host_decks = next_share_decks,
    revision = revision + 1
  WHERE id = p_room
  RETURNING * INTO r;

  UPDATE app.room_slot s
  SET deck_revision_id = NULL, ready = false
  WHERE s.room_id = p_room
    AND s.retired_at IS NULL
    AND s.deck_revision_id IS NOT NULL
    AND NOT app.room_seat_can_use_deck(
      p_room,
      CASE WHEN s.controller_kind = 'human' THEN s.account_id ELSE s.sponsor_id END,
      s.deck_revision_id,
      s.controller_kind
    );

  IF p_format_id IS NOT NULL OR p_allow_custom_cards IS NOT NULL OR p_share_host_decks IS NOT NULL THEN
    UPDATE app.room_slot SET ready = false WHERE room_id = p_room AND retired_at IS NULL AND controller_kind = 'human';
  END IF;

  RETURN app.read_room_enriched(p_room);
END $$;

CREATE OR REPLACE FUNCTION app.create_open_play_quick_test_room_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_custom_card_revision_id uuid,
  p_ai_plays_custom_card boolean DEFAULT false
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  rev app.custom_card_revision;
  defaults app.profile;
  fmt_id uuid;
  profile_id uuid;
  basic_def_id uuid;
  deck_id uuid;
  deck_rev_id uuid;
  room_id uuid;
  ai_slot_id uuid;
  deck_name text;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_custom_card_revision_id IS NULL OR p_custom_card_revision_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  receipt := app.begin_account_command(
    player.id,
    p_request,
    'open_play_quick_test_v1',
    p_custom_card_revision_id::text,
    jsonb_build_object(
      'customCardRevisionId', p_custom_card_revision_id,
      'aiPlaysCustomCard', COALESCE(p_ai_plays_custom_card, false)
    )
  );
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;
  IF NOT app.account_has_custom_cards_access(player.id) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('supporter', 'supporter_required'));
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

  SELECT f.id INTO fmt_id
  FROM app.format f
  WHERE f.key IN ('legacy', 'modern', 'pioneer', 'standard', 'vintage')
  ORDER BY array_position(ARRAY['legacy', 'modern', 'pioneer', 'standard', 'vintage'], f.key)
  LIMIT 1;
  SELECT p.id INTO profile_id
  FROM app.table_profile_revision p
  WHERE p.admission_qualification_ref IS NOT NULL
    AND p.planar_pool_ref IS NULL
    AND p.minimum_seats <= 2
    AND p.seat_capacity >= 2
  ORDER BY p.seat_capacity ASC, p.id ASC
  LIMIT 1;
  IF fmt_id IS NULL OR profile_id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('format', 'unavailable'));
  END IF;

  SELECT * INTO STRICT defaults FROM app.profile WHERE account_id = player.id FOR SHARE;
  deck_name := left('Quick Test: ' || rev.name, 120);

  INSERT INTO app.deck(
    account_id, source_kind, mode, format_id, name,
    back_id, sleeve_id, dice_id, playmat_id, face_custom_card_revision_id
  ) VALUES (
    player.id, 'account', 'open', fmt_id, deck_name,
    defaults.default_back_id, defaults.default_sleeve_id, defaults.default_dice_id, defaults.default_playmat_id,
    rev.id
  ) RETURNING id INTO deck_id;

  INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
  VALUES (deck_id, 1, statement_timestamp())
  RETURNING id INTO deck_rev_id;

  INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
  VALUES (deck_rev_id, rev.id, 'main', 4);

  SELECT cd.id INTO basic_def_id
  FROM app.card_definition cd
  WHERE cd.name IN ('Island', 'Mountain', 'Plains', 'Swamp', 'Forest')
  ORDER BY array_position(ARRAY['Island', 'Mountain', 'Plains', 'Swamp', 'Forest'], cd.name)
  LIMIT 1;
  IF basic_def_id IS NOT NULL THEN
    INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
    VALUES (deck_rev_id, basic_def_id, NULL, 'main', 56);
  END IF;

  UPDATE app.deck_revision SET sealed_at = statement_timestamp() WHERE id = deck_rev_id;
  UPDATE app.deck SET current_revision_id = deck_rev_id WHERE id = deck_id;

  INSERT INTO app.room(
    host_id, format_id, profile_id, mode, competitive, visibility, state, revision,
    structure, allow_custom_cards, share_host_decks
  ) VALUES (
    player.id, fmt_id, profile_id, 'open', false, 'private', 'lobby', 0,
    'bo1', true, true
  ) RETURNING id INTO room_id;

  INSERT INTO app.room_slot(room_id, account_id, seat_index, controller_kind, deck_revision_id, ready)
  VALUES (room_id, player.id, 0, 'human', deck_rev_id, false);

  INSERT INTO app.room_slot(room_id, sponsor_id, seat_index, controller_kind, ai_tier, deck_revision_id, ready)
  VALUES (
    room_id,
    player.id,
    1,
    'ai',
    'normal',
    CASE WHEN COALESCE(p_ai_plays_custom_card, false) THEN deck_rev_id ELSE NULL END,
    false
  ) RETURNING id INTO ai_slot_id;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'roomId', room_id,
      'deckId', deck_id,
      'deckRevisionId', deck_rev_id,
      'aiSlotId', ai_slot_id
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

COMMIT;
