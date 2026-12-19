-- Wave 2 live-playtest fixes:
-- 1. Support sealed_product in app.asset_identity_json (fixes GET /v1/market/listings 503).
-- 2. Include exact coin band in app.check_restricted_sell_price error text.
-- 3. Add app.register_dynamic_constructed_release for AdmissionManifest dynamic refresh.
-- 4. Support Limited single-match launch in app.start_event, app.provision_event_backing_room,
--    and app.room_seat_can_use_deck when ev.format_id IS NULL.

CREATE OR REPLACE FUNCTION app.asset_identity_json(p_asset app.asset_definition)
RETURNS jsonb
LANGUAGE sql
STABLE
SET search_path TO ''
AS $fn$
  SELECT CASE p_asset.kind
    WHEN 'coin' THEN jsonb_build_object('kind', 'coin', 'currencyKey', p_asset.currency_key)
    WHEN 'card' THEN jsonb_build_object('kind', 'card', 'printingId', p_asset.printing_id)
    WHEN 'pack' THEN jsonb_build_object('kind', 'pack', 'recipeId', p_asset.recipe_id)
    WHEN 'sealed_product' THEN (
      SELECT jsonb_build_object(
        'kind', 'sealed_product',
        'sealedProductId', p_asset.sealed_product_id,
        'title', sp.title,
        'setCode', sp.set_code,
        'productLine', sp.product_line,
        'physicalModelKind', sp.physical_model_kind
      )
      FROM app.sealed_product sp
      WHERE sp.id = p_asset.sealed_product_id
    )
  END
$fn$;

CREATE OR REPLACE FUNCTION app.check_restricted_sell_price(p_asset uuid, p_unit_price numeric)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  mature_sales bigint := 0;
  mature_pairs bigint := 0;
  median_price numeric;
  ref_price numeric;
  v_assessed jsonb;
  v_num numeric;
  v_den numeric;
  band_low numeric;
  band_high numeric;
BEGIN
  SELECT
    count(*),
    count(DISTINCT least(f.buyer_id, f.seller_id)::text || ':' || greatest(f.buyer_id, f.seller_id)::text),
    percentile_cont(0.5) WITHIN GROUP (ORDER BY f.unit_price_coins)
  INTO mature_sales, mature_pairs, median_price
  FROM app.market_fill f
  WHERE f.asset_definition_id = p_asset
    AND f.filled_at >= clock_timestamp() - interval '30 days'
    AND NOT f.buyer_restricted
    AND NOT f.seller_restricted;

  IF mature_sales >= 10 AND mature_pairs >= 5 AND median_price IS NOT NULL AND median_price > 0 THEN
    ref_price := median_price;
  ELSE
    BEGIN
      v_assessed := app.assess_asset(p_asset);
      v_num := (v_assessed->'value'->>'numerator')::numeric;
      v_den := greatest(1, (v_assessed->'value'->>'denominator')::numeric);
      ref_price := v_num / v_den;
    EXCEPTION WHEN OTHERS THEN
      ref_price := NULL;
    END;
  END IF;

  IF ref_price IS NOT NULL AND ref_price > 0 THEN
    band_low := greatest(1, floor(ref_price * 0.60));
    band_high := greatest(1, ceil(ref_price * 1.40));
    IF p_unit_price < band_low OR p_unit_price > band_high THEN
      RETURN 'price must be between ' || band_low::text || ' and ' || band_high::text
        || ' coins (60%-140% of fair value for new accounts)';
    END IF;
  END IF;

  RETURN NULL;
END
$fn$;

CREATE OR REPLACE FUNCTION app.register_dynamic_constructed_release(
  p_parent uuid,
  p_evidence text,
  p_kernel text,
  p_rules text,
  p_source text,
  p_manifest text
)
RETURNS text
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
SET statement_timeout TO '45s'
AS $fn$
DECLARE
  candidate jsonb;
  successor uuid;
  evidence text;
  expected_cards integer;
  inserted_cards integer;
BEGIN
  IF p_manifest IS NULL OR octet_length(p_manifest) NOT BETWEEN 1 AND 16777216
    OR NOT coalesce(
      p_kernel ~ '^sha256:[0-9a-f]{64}$'
      AND p_rules ~ '^sha256:[0-9a-f]{64}$'
      AND p_source ~ '^sha256:[0-9a-f]{64}$',
      false
    )
  THEN
    RAISE EXCEPTION 'Invalid Constructed release inputs';
  END IF;

  IF NOT EXISTS (
    SELECT 1 FROM app.qualified_release
    WHERE id = p_parent AND evidence_ref = p_evidence
  ) THEN
    RAISE EXCEPTION 'Parent Constructed release mismatch';
  END IF;

  candidate := p_manifest::jsonb;
  successor := (candidate->>'releaseId')::uuid;
  evidence := 'sha256:' || encode(sha256(convert_to(p_manifest, 'UTF8')), 'hex');

  IF candidate->>'schema' IS DISTINCT FROM 'spellwake-accepted-constructed-v2'
    OR jsonb_typeof(candidate->'cards') IS DISTINCT FROM 'array'
  THEN
    RAISE EXCEPTION 'Invalid Constructed manifest schema';
  END IF;

  IF EXISTS (
    SELECT 1 FROM app.qualified_release q
    WHERE q.id = successor
      AND q.kernel_ref = p_kernel
      AND q.rules_ref = p_rules
      AND q.program_manifest_ref = p_source
      AND q.evidence_ref = evidence
  ) THEN
    RETURN evidence;
  END IF;

  INSERT INTO app.qualified_release(
    id, release_ref, kernel_ref, rules_ref, program_manifest_ref, evidence_ref
  )
  VALUES (
    successor,
    'dynamic-constructed-' || successor::text,
    p_kernel,
    p_rules,
    p_source,
    evidence
  );

  expected_cards := jsonb_array_length(candidate->'cards');

  INSERT INTO app.release_card_program(
    release_id, definition_revision_id, program_ref, unlimited_basic_land
  )
  SELECT
    successor,
    r.id,
    c->>'program',
    coalesce(old.unlimited_basic_land, false)
  FROM jsonb_array_elements(candidate->'cards') c
  JOIN app.card_definition_revision r
    ON r.id = (c->>'definitionRevisionId')::uuid
  JOIN app.card_definition d
    ON d.id = r.definition_id
   AND d.oracle_ref = 'scryfall:oracle:' || (c->>'oracleId')
  LEFT JOIN app.release_card_program old
    ON old.release_id = p_parent
   AND old.definition_revision_id = r.id;

  GET DIAGNOSTICS inserted_cards = ROW_COUNT;
  IF inserted_cards NOT BETWEEN 1 AND 50000 OR inserted_cards <> expected_cards THEN
    RAISE EXCEPTION 'Incomplete Constructed release (% vs %)', inserted_cards, expected_cards;
  END IF;

  ANALYZE app.release_card_program (release_id);
  RETURN evidence;
END
$fn$;

REVOKE ALL ON FUNCTION app.register_dynamic_constructed_release(uuid, text, text, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.register_dynamic_constructed_release(uuid, text, text, text, text, text) TO service_role;

CREATE OR REPLACE FUNCTION app.start_event(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  v_entry_unit text;
  seat_count integer;
  v_format_key text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  -- Lock 1: Event
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;

  IF FOUND AND ev.state = 'running' AND ev.tournament_structure = 'single_match'
     AND ev.host_account_id = actor THEN
    v_format_key := coalesce(
      (SELECT key FROM app.format WHERE id = ev.format_id),
      CASE ev.card_source
        WHEN 'sealed_deck' THEN 'sealed'
        WHEN 'prerelease_sealed' THEN 'sealed'
        WHEN 'cube_sealed' THEN 'sealed'
        WHEN 'booster_draft' THEN 'draft'
        WHEN 'cube_draft' THEN 'draft'
        ELSE NULL
      END
    );
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'eventId', ev.id,
      'state', 'running',
      'singleMatch', true,
      'hostFeeCreditedCoins', '0',
      'formatKey', v_format_key,
      'aiSeatCount', (
        SELECT count(*) FROM app.event_participant
        WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai'
      ),
      'playMode', ev.play_mode,
      'hasAi', EXISTS (
        SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai'
      )
    ));
  END IF;

  IF NOT FOUND OR ev.state <> 'lobby' OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby unavailable or caller is not host'));
  END IF;
  IF ev.lobby_expires_at IS NOT NULL AND ev.lobby_expires_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'event lobby expired'));
  END IF;

  SELECT count(*)::integer INTO seat_count FROM app.event_participant WHERE event_id = p_event_id AND NOT dropped;
  IF seat_count < ev.min_seats THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'not enough seated players to start'));
  END IF;
  SELECT tpr.entry_unit INTO v_entry_unit FROM app.table_profile_revision tpr WHERE tpr.id = ev.table_profile_revision_id;
  IF (v_entry_unit = 'team_2' AND (seat_count % 2) <> 0)
     OR (v_entry_unit = 'team_3' AND (seat_count % 3) <> 0) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'seated players must form complete teams before starting'));
  END IF;

  IF ev.tournament_structure = 'single_match' AND EXISTS (
    SELECT FROM app.ai_daily_quota_for_account(actor) policy
    CROSS JOIN LATERAL (
      SELECT count(*) AS seats FROM app.event_participant
      WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai' AND ai_tier = 'advanced'
    ) bots
    LEFT JOIN app.ai_usage_daily u ON u.account_id = actor
      AND u.usage_day = (clock_timestamp() AT TIME ZONE 'UTC')::date
    WHERE bots.seats > 0 AND (coalesce(u.used_matches, 0) >= policy.daily_limit
      OR coalesce(u.used_advanced_seats, 0) + bots.seats > policy.hard_cap)
  ) THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id;
    RETURN jsonb_build_object('status', 'fail', 'data',
      jsonb_build_object('aiQuota', 'Daily limit reached. Switch to Basic Bots to start.'));
  END IF;

  IF ev.tournament_structure = 'single_match' AND EXISTS (
    SELECT 1
    FROM app.event_participant ep
    JOIN app.ai_usage_daily u
      ON u.account_id = actor
     AND u.usage_day = (clock_timestamp() AT TIME ZONE 'UTC')::date
    WHERE ep.event_id = ev.id
      AND NOT ep.dropped
      AND ep.controller_kind = 'ai'
      AND ep.ai_tier = 'normal'
      AND u.used_basic_matches >= app.basic_ai_daily_cap_for_account(actor)
  ) THEN
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id;
    RETURN jsonb_build_object('status', 'fail', 'data',
      jsonb_build_object('basicAiQuota', 'Basic Bots are cooling down. Try again tomorrow.'));
  END IF;

  IF ev.origin = 'player' THEN
    IF ev.countdown_ends_at IS NULL OR EXISTS (
      SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped
      AND controller_kind = 'human' AND NOT is_ready
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('countdownCancelled', 'Waiting for players to be ready.'));
    END IF;
    IF ev.countdown_ends_at > clock_timestamp() THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object(
        'ready', 'Wait for the ready countdown.',
        'countdownEndsAt', ev.countdown_ends_at,
        'remainingMs', greatest(1, ceil(extract(epoch FROM ev.countdown_ends_at - clock_timestamp()) * 1000))::text));
    END IF;
  END IF;

  DECLARE problem text;
  BEGIN
    problem := app.lobby_readiness_issue(ev, actor, true);
    IF problem IS NOT NULL THEN
      UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id AND countdown_ends_at IS NOT NULL;
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ready', problem));
    END IF;
  END;

  IF ev.origin = 'player' AND ev.tournament_structure = 'single_match' AND ev.card_source = 'constructed' THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'eventId', ev.id,
      'state', 'preparing',
      'singleMatch', true,
      'formatKey', (SELECT key FROM app.format WHERE id = ev.format_id),
      'aiSeatCount', (
        SELECT count(*) FROM app.event_participant
        WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai'
      ),
      'playMode', ev.play_mode,
      'hasAi', EXISTS (
        SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai'
      )
    ));
  END IF;
  RETURN app.commit_event_start(ev, seat_count, v_entry_unit);
END
$fn$;

CREATE OR REPLACE FUNCTION app.provision_event_backing_room(
  p_event_id uuid,
  p_profile_id uuid DEFAULT NULL::uuid,
  p_legality uuid DEFAULT NULL::uuid,
  p_release uuid DEFAULT NULL::uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  ev app.event;
  ev_format_id uuid;
  ev_format_key text;
  is_limited_ev boolean := false;
  lobby app.room;
  launched app.match;
  bot app.room_slot;
  selected uuid;
  target_bracket int;
  result jsonb;
  pool_pick jsonb;
  profile uuid;
  effective_legality uuid;
  effective_release uuid;
  used_revs uuid[];
  used_cmds uuid[];
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.tournament_structure <> 'single_match' OR NOT (
    ev.state = 'running' OR (
      ev.state = 'lobby' AND ev.origin = 'player' AND ev.card_source = 'constructed'
      AND ev.countdown_ends_at IS NOT NULL AND ev.countdown_ends_at <= clock_timestamp()
      AND (ev.lobby_expires_at IS NULL OR ev.lobby_expires_at > clock_timestamp())
      AND (SELECT count(*) FROM app.event_participant WHERE event_id = ev.id AND NOT dropped)
        BETWEEN ev.min_seats AND ev.target_seats
      AND NOT EXISTS (
        SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped
          AND (NOT is_ready OR (controller_kind = 'human' AND deck_revision_id IS NULL))
      )
    )
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  is_limited_ev := ev.card_source IN ('booster_draft', 'sealed_deck', 'prerelease_sealed', 'cube_draft', 'cube_sealed');
  IF ev.format_id IS NOT NULL THEN
    ev_format_id := ev.format_id;
    SELECT key INTO ev_format_key FROM app.format WHERE id = ev_format_id;
  ELSIF is_limited_ev THEN
    ev_format_key := CASE ev.card_source
      WHEN 'sealed_deck' THEN 'sealed'
      WHEN 'prerelease_sealed' THEN 'sealed'
      WHEN 'cube_sealed' THEN 'sealed'
      ELSE 'draft'
    END;
    SELECT id INTO ev_format_id FROM app.format WHERE key = ev_format_key LIMIT 1;
  END IF;

  profile := coalesce(p_profile_id, ev.table_profile_revision_id);
  effective_legality := p_legality;
  effective_release := p_release;

  SELECT * INTO lobby FROM app.room WHERE launch_event_id = ev.id FOR NO KEY UPDATE;
  SELECT * INTO launched FROM app.match WHERE event_id = ev.id OR room_id = lobby.id;
  IF FOUND THEN
    IF launched.state = 'active' AND launched.current_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'active', 'matchId', launched.id, 'gameId', launched.current_game_id));
    ELSIF launched.state = 'ready' AND launched.reserved_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
        'phase', 'reserved', 'matchId', launched.id, 'gameId', launched.reserved_game_id));
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'already resolved'));
  END IF;

  IF ev_format_id IS NULL OR profile IS NULL OR ev.is_ranked
     OR NOT EXISTS (
       SELECT FROM app.table_profile_revision tpr WHERE tpr.id = profile
         AND (ev.play_mode = 'open' OR tpr.admission_qualification_ref IS NOT NULL)
     )
     OR (ev.play_mode <> 'open' AND NOT (
       ev.play_mode = 'collection' AND ev.origin = 'player'
       AND (ev.card_source = 'constructed' OR is_limited_ev)
       AND NOT ev.allow_custom_cards AND NOT ev.share_host_decks
     )) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unsupported table'));
  END IF;

  IF lobby.id IS NOT NULL AND (
     lobby.host_id IS DISTINCT FROM ev.host_account_id OR lobby.profile_id <> profile
     OR lobby.mode <> ev.play_mode OR (ev.play_mode = 'collection' AND NOT is_limited_ev AND NOT app.is_player_collection_room(lobby.id))
     OR lobby.format_id <> ev_format_id OR lobby.state NOT IN ('lobby', 'countdown')
     OR EXISTS (
       SELECT 1 FROM (SELECT * FROM app.event_participant WHERE event_id = ev.id AND NOT dropped) p
       FULL JOIN (SELECT * FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL) s
         ON p.seat_index = s.seat_index
       WHERE p.id IS NULL OR s.id IS NULL OR p.controller_kind <> s.controller_kind
          OR p.account_id IS DISTINCT FROM s.account_id OR p.sponsor_account_id IS DISTINCT FROM s.sponsor_id
          OR p.team_ref IS DISTINCT FROM s.team_ref
          OR (s.controller_kind = 'human' AND p.deck_revision_id IS DISTINCT FROM s.deck_revision_id)
          OR (s.controller_kind = 'ai' AND (s.sponsor_id IS DISTINCT FROM lobby.host_id
              OR s.ai_tier IS DISTINCT FROM p.ai_tier))
     )
  ) THEN
    -- Retire the stale pre-match backing room so roster/deck edits after a failed launch
    -- never permanently poison the lobby.
    UPDATE app.room
    SET launch_event_id = NULL,
        state = CASE WHEN state IN ('lobby', 'countdown') THEN 'closed' ELSE state END,
        revision = revision + 1
    WHERE id = lobby.id;
    lobby := NULL;
  END IF;

  IF lobby.id IS NULL THEN
    INSERT INTO app.room(launch_event_id, host_id, format_id, profile_id, mode, visibility,
      competitive, structure, state, revision, countdown_at, allow_custom_cards, share_host_decks)
    VALUES (ev.id, ev.host_account_id, ev_format_id, profile, ev.play_mode, 'private',
      false, 'bo1', 'countdown', 0, clock_timestamp(), ev.allow_custom_cards, ev.share_host_decks)
    RETURNING * INTO lobby;
    INSERT INTO app.room_slot(room_id, seat_index, account_id, sponsor_id, controller_kind,
      ai_tier, team_ref, deck_revision_id, ready)
    SELECT lobby.id, seat_index, account_id, sponsor_account_id, controller_kind,
      coalesce(ai_tier, 'normal'), team_ref, deck_revision_id, controller_kind = 'human'
    FROM app.event_participant WHERE event_id = ev.id AND NOT dropped ORDER BY seat_index;
  END IF;

  IF ev_format_key = 'commander' THEN
    SELECT coalesce(ev.commander_bracket, round(avg(greatest(a.deterministic_floor, a.assessed_bracket))), 2)::int
      INTO target_bracket
    FROM app.room_slot s
    JOIN app.deck_bracket_assessment a ON a.deck_revision_id = s.deck_revision_id
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'human';
  ELSE
    target_bracket := NULL;
  END IF;

  FOR bot IN SELECT s.* FROM app.room_slot s
    JOIN app.event_participant p ON p.event_id = ev.id AND p.seat_index = s.seat_index AND NOT p.dropped
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'ai'
    ORDER BY nullif((
      SELECT count(*) FROM app.event_lent_deck l
      WHERE l.event_id = ev.id AND l.participant_id = p.id
        AND l.host_account_id = lobby.host_id
        AND app.room_seat_can_use_deck(lobby.id, lobby.host_id, l.deck_revision_id, 'ai')
    ), 0) NULLS LAST, s.seat_index
  LOOP
    IF EXISTS (SELECT 1 FROM app.ai_runner_binding WHERE room_slot_id = bot.id AND desired_state = 'running') THEN
      CONTINUE;
    END IF;
    selected := bot.deck_revision_id;
    IF selected IS NULL THEN
      SELECT loan.deck_revision_id INTO selected
      FROM app.event_participant participant
      JOIN app.event_lent_deck loan ON loan.event_id = participant.event_id AND loan.participant_id = participant.id
      WHERE participant.event_id = ev.id AND participant.seat_index = bot.seat_index
        AND loan.host_account_id = lobby.host_id AND NOT participant.dropped
        AND app.room_seat_can_use_deck(lobby.id, lobby.host_id, loan.deck_revision_id, 'ai')
      ORDER BY random()
      LIMIT 1;
      IF selected IS NULL AND EXISTS (
        SELECT FROM app.event_participant p
        JOIN app.event_lent_deck l ON l.event_id = p.event_id AND l.participant_id = p.id
        WHERE p.event_id = ev.id AND p.seat_index = bot.seat_index AND NOT p.dropped
      ) THEN
        RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('botDeck', 'invalid loan'));
      END IF;
    END IF;

    IF selected IS NULL AND NOT is_limited_ev THEN
      SELECT coalesce(array_agg(DISTINCT other.deck_revision_id), ARRAY[]::uuid[])
      INTO used_revs
      FROM app.room_slot other
      WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      SELECT coalesce(array_agg(DISTINCT cmd.definition_id), ARRAY[]::uuid[])
      INTO used_cmds
      FROM app.room_slot other
      JOIN app.deck_entry cmd ON cmd.revision_id = other.deck_revision_id AND cmd.section = 'commander'
      WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND other.deck_revision_id IS NOT NULL;

      pool_pick := app.select_ai_pool_deck(jsonb_build_object(
        'formatId', ev_format_id,
        'playMode', ev.play_mode,
        'legalityRevisionId', effective_legality,
        'releaseId', effective_release,
        'targetBracket', target_bracket,
        'exactBracket', (ev_format_key = 'commander' AND ev.commander_bracket IS NOT NULL),
        'excludeRevisionIds', to_jsonb(used_revs),
        'excludeCommanderDefinitionIds', to_jsonb(used_cmds)
      ));
      IF coalesce((pool_pick->>'found')::boolean, false) THEN
        selected := (pool_pick->>'deckRevisionId')::uuid;
      END IF;
    END IF;

    IF selected IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('botDeck', 'unavailable'));
    END IF;
    result := app.bootstrap_ai_slot(lobby.host_id, bot.id, lobby.revision, selected, gen_random_uuid());
    IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
    SELECT * INTO lobby FROM app.room WHERE id = lobby.id;
  END LOOP;

  IF EXISTS (SELECT 1 FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL
    AND controller_kind = 'ai' AND NOT app.ai_slot_ready(id)) THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('phase', 'preparing'));
  END IF;

  IF lobby.state = 'lobby' THEN
    UPDATE app.room_slot SET ready = true WHERE room_id = lobby.id AND retired_at IS NULL AND controller_kind = 'human';
    UPDATE app.room SET state = 'countdown', countdown_at = clock_timestamp(), revision = revision + 1
    WHERE id = lobby.id RETURNING * INTO lobby;
  ELSIF lobby.state = 'countdown' AND lobby.countdown_at > clock_timestamp()
      AND app.crucible_spectator_duel(ev) AND ev.countdown_ends_at <= clock_timestamp() THEN
    UPDATE app.room SET countdown_at = clock_timestamp(), revision = revision + 1
    WHERE id = lobby.id RETURNING * INTO lobby;
  END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'phase', 'ready', 'roomId', lobby.id, 'revision', lobby.revision::text));
END
$fn$;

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

  -- Player-hosted or tournament Limited event decks are built directly from the seat's dealt pool.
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

-- 5. Filter app.read_my_matches strictly to matches the caller actually participated in
--    (or hosted as an all-AI spectator match), preventing other players' spectatable matches
--    from leaking into personal League -> History without requiring column-level SELECT on
--    app.match.host_id.
CREATE OR REPLACE FUNCTION app.is_my_history_match(p_match uuid)
RETURNS boolean
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $fn$
  SELECT app.current_account_id() IS NOT NULL
    AND (
      EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = p_match
          AND ms.controller_kind = 'human'
          AND ms.account_id = app.current_account_id()
      )
      OR EXISTS (
        SELECT 1 FROM app.match m
        WHERE m.id = p_match
          AND m.host_id = app.current_account_id()
          AND NOT EXISTS (
            SELECT 1 FROM app.match_seat ms
            WHERE ms.match_id = m.id AND ms.controller_kind = 'human'
          )
      )
    );
$fn$;

REVOKE ALL ON FUNCTION app.is_my_history_match(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.is_my_history_match(uuid) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_matches(p_after uuid, p_limit integer)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SET search_path TO ''
AS $fn$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  items jsonb;
  cursor_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;

  SELECT coalesce(jsonb_agg(body ORDER BY id), '[]'::jsonb)
  INTO items
  FROM (
    SELECT
      m.id,
      jsonb_build_object(
        'id', m.id,
        'formatId', m.format_id,
        'profileId', m.profile_id,
        'mode', m.mode,
        'competitive', m.competitive,
        'structure', m.structure,
        'state', m.state,
        'revision', m.revision::text,
        'startedAt', m.started_at,
        'currentGameId', m.current_game_id,
        'reservedGameId', m.reserved_game_id,
        'availability', m.availability,
        'availabilityRevision', m.availability_revision::text
      ) AS body
    FROM app.match m
    WHERE (p_after IS NULL OR m.id > p_after)
      AND app.is_my_history_match(m.id)
    ORDER BY m.id
    LIMIT p_limit
  ) page;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'id')::uuid;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('accountId', actor, 'items', items, 'nextCursor', cursor_id)
  );
END
$fn$;

-- 6. Fix Cube Draft Pack N -> Pack N+1 transition in app.submit_native_ai_draft_pick
--    (Cube Draft packs have phantom_product_id IS NULL, so checking phantom_product_id IS NOT NULL
--    stalled every Cube Draft after Pack 1 finished).
DO $cube_next_pack$
DECLARE
  src text;
  patched text;
BEGIN
  src := replace(
    pg_get_functiondef('app.submit_native_ai_draft_pick(uuid,uuid,uuid[],uuid)'::regprocedure),
    chr(13),
    ''
  );
  IF strpos(src, 'ELSIF v_pack.phantom_product_id IS NOT NULL AND v_pack.pack_number < 3 THEN') > 0 THEN
    patched := replace(
      src,
      'ELSIF v_pack.phantom_product_id IS NOT NULL AND v_pack.pack_number < 3 THEN',
      'ELSIF EXISTS (SELECT 1 FROM app.event_draft_pack p2 WHERE p2.event_id = p_event_id AND p2.pod_index = v_pack.pod_index AND p2.pack_number = v_pack.pack_number + 1) THEN'
    );
    EXECUTE patched;
  END IF;
END $cube_next_pack$;

-- 7. Support sealed_product in app.assess_asset(uuid) using sealed_product.base_price_coins
--    so buying/listing/trading sealed packs succeeds with accurate fair-value assessment.
DO $assess_sealed$
DECLARE
  src text;
  patched text;
BEGIN
  src := replace(pg_get_functiondef('app.assess_asset(uuid)'::regprocedure), chr(13), '');
  IF strpos(src, 'ELSIF asset.kind = ''sealed_product'' THEN') = 0 THEN
    IF strpos(src, 'ELSIF asset.kind = ''pack'' THEN') = 0 THEN
      RAISE EXCEPTION 'expected pack branch in app.assess_asset';
    END IF;
    patched := replace(
      src,
      'ELSIF asset.kind = ''pack'' THEN',
      'ELSIF asset.kind = ''sealed_product'' THEN
    SELECT greatest(1::numeric, sp.base_price_coins) INTO v_fallback_coins
    FROM app.sealed_product sp
    WHERE sp.id = asset.sealed_product_id;
    IF v_fallback_coins IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = ''23514'', MESSAGE = ''sealed product definition missing'';
    END IF;
    RETURN jsonb_build_object(
      ''value'', app.value_json(app.value_make(v_fallback_coins, 1)),
      ''basis'', jsonb_build_object(''kind'', ''sealed_product'', ''sealedProductId'', asset.sealed_product_id::text)
    );
  ELSIF asset.kind = ''pack'' THEN'
    );
    EXECUTE patched;
  END IF;
END $assess_sealed$;

-- 8. Allow system_scheduled and system_queue events in app.read_event_invitation so the
--    top-nav live event JOIN badge (/events/:id#join) opens the Join dialog instead of
--    returning NULL ("This table is no longer available") while the event is open.
CREATE OR REPLACE FUNCTION app.read_event_invitation(p_event_id uuid, p_invite_code text)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $fn$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  is_friend boolean;
  invited boolean;
  seats integer;
BEGIN
  IF actor IS NULL THEN RETURN NULL; END IF;
  SELECT * INTO ev
  FROM app.event
  WHERE id = p_event_id
    AND origin IN ('player', 'system_scheduled', 'system_queue');
  IF NOT FOUND THEN RETURN NULL; END IF;
  IF ev.origin = 'player' AND ev.host_account_id IS NULL THEN RETURN NULL; END IF;

  IF (ev.host_account_id IS NOT NULL AND actor = ev.host_account_id)
     OR app.is_event_participant(ev.id) THEN
    RETURN jsonb_build_object(
      'state', 'seated',
      'visibility', ev.visibility,
      'inviteCode', CASE
        WHEN ev.host_account_id IS NOT NULL AND actor = ev.host_account_id
          AND ev.visibility = 'invite_only' AND ev.state = 'lobby'
        THEN ev.invite_code
      END,
      'invited', CASE
        WHEN ev.host_account_id IS NOT NULL AND actor = ev.host_account_id THEN coalesce((
          SELECT jsonb_agg(recipient_id ORDER BY recipient_id)
          FROM app.event_friend_invite WHERE event_id = ev.id
        ), '[]'::jsonb)
        ELSE '[]'::jsonb
      END
    );
  END IF;

  IF ev.state <> 'lobby' OR ev.countdown_ends_at IS NOT NULL
     OR ev.lobby_expires_at <= statement_timestamp() THEN
    RETURN NULL;
  END IF;

  IF ev.origin = 'player' THEN
    IF EXISTS (
      SELECT FROM app.block
      WHERE (blocker_id = actor AND blocked_id = ev.host_account_id)
         OR (blocker_id = ev.host_account_id AND blocked_id = actor)
    ) THEN
      RETURN NULL;
    END IF;
    SELECT EXISTS(
      SELECT FROM app.friendship
      WHERE account_low_id = least(actor, ev.host_account_id)
        AND account_high_id = greatest(actor, ev.host_account_id)
        AND state = 'accepted'
    ) INTO is_friend;
    SELECT is_friend AND EXISTS(
      SELECT FROM app.event_friend_invite
      WHERE event_id = ev.id AND recipient_id = actor
    ) INTO invited;
    IF ev.visibility = 'friends_only' AND NOT is_friend THEN
      RETURN jsonb_build_object('state', 'friends_only');
    END IF;
    IF ev.visibility = 'invite_only' AND (ev.invite_code IS NULL OR
        (NOT invited AND p_invite_code IS DISTINCT FROM ev.invite_code)) THEN
      RETURN jsonb_build_object('state', 'private');
    END IF;
  END IF;

  SELECT count(*) INTO seats FROM app.event_participant WHERE event_id = ev.id AND NOT dropped;
  IF seats >= ev.target_seats THEN
    RETURN jsonb_build_object('state', 'full');
  END IF;

  RETURN jsonb_build_object(
    'state', 'available',
    'inviteCode', CASE
      WHEN ev.origin = 'player' AND ev.visibility = 'invite_only' AND NOT coalesce(invited, false)
      THEN ev.invite_code
    END,
    'event', jsonb_build_object(
      'id', ev.id, 'title', ev.title, 'origin', ev.origin, 'state', ev.state, 'visibility', ev.visibility,
      'play_mode', ev.play_mode, 'card_source', ev.card_source, 'format_id', ev.format_id,
      'tournament_structure', ev.tournament_structure, 'target_seats', ev.target_seats,
      'filled_seats', seats, 'total_rounds', ev.total_rounds, 'limited_ownership', ev.limited_ownership,
      'required_sealed_product_id', ev.required_sealed_product_id, 'required_product_qty', ev.required_product_qty,
      'pack_mix_label', ev.pack_mix_label, 'entry_product_unit_coins', ev.entry_product_unit_coins,
      'prize_fee_per_player_coins', ev.prize_fee_per_player_coins, 'host_extra_fee_coins', ev.host_extra_fee_coins,
      'system_entry_coins', ev.system_entry_coins, 'system_burn_coins', ev.system_burn_coins,
      'commander_bracket', ev.commander_bracket, 'pack_funding_mode', ev.pack_funding_mode
    )
  );
END
$fn$;
