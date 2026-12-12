-- Reserve one backing room per event. A retry must not debit the host again,
-- create another room, replace a controller grant, or reserve another game.
BEGIN;

ALTER TABLE app.room ADD COLUMN IF NOT EXISTS launch_event_id uuid REFERENCES app.event(id);
CREATE UNIQUE INDEX IF NOT EXISTS room_single_launch_event ON app.room(launch_event_id)
  WHERE launch_event_id IS NOT NULL;

-- Retain the current entry, fee and tournament policies. Only the original host
-- may resume a running single match, after the same FOR UPDATE lock as start.
DO $migration$
DECLARE
  body text := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  guard text := 'IF NOT FOUND OR ev.state <> ''lobby'' OR ev.host_account_id IS DISTINCT FROM actor THEN';
  response text := '''state'', v_next_state,';
BEGIN
  IF position('''singleMatch''' IN body) = 0 THEN
    IF position(guard IN body) = 0 OR position(response IN body) = 0 THEN
      RAISE EXCEPTION 'Unrecognized event start function';
    END IF;
    body := replace(body, guard, $resume$
  IF FOUND AND ev.state = 'running' AND ev.tournament_structure = 'single_match'
     AND ev.host_account_id = actor THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'eventId', ev.id, 'state', 'running', 'singleMatch', true, 'hostFeeCreditedCoins', '0'));
  END IF;
  $resume$ || guard);
    EXECUTE replace(body, response, response || ' ''singleMatch'', ev.tournament_structure = ''single_match'',');
  END IF;
END $migration$;

-- Keep all pilot restrictions and deck legality checks. AI seats are valid only
-- on the event start path with a current controller and its exact selected deck.
DO $migration$
DECLARE
  body text := pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure);
  prior text := 'WHERE s->>''controllerKind'' IS DISTINCT FROM ''human'' OR s->>''teamRef'' IS NOT NULL)';
BEGIN
  IF position('launch_event_id' IN body) = 0 THEN
    IF position(prior IN body) = 0 THEN RAISE EXCEPTION 'Unrecognized Commander room policy'; END IF;
    EXECUTE replace(body, prior, $policy$
         WHERE s->>'teamRef' IS NOT NULL OR (
           s->>'controllerKind' IS DISTINCT FROM 'human' AND NOT EXISTS (
             SELECT 1 FROM app.room room JOIN app.room_slot slot ON slot.room_id = room.id
             WHERE room.id = (p_terms->'room'->>'id')::uuid AND room.launch_event_id IS NOT NULL
               AND NOT is_pilot_release AND p_kind <> 'ready'
               AND s->>'controllerKind' = 'ai' AND slot.controller_kind = 'ai'
               AND slot.id = (s->>'slotId')::uuid AND slot.sponsor_id = room.host_id
               AND slot.deck_revision_id = (s->>'selectedRevisionId')::uuid
               AND app.ai_slot_ready(slot.id)
           )
         ))
    $policy$);
  END IF;
END $migration$;

-- Replace the entire offer in one transaction. Deck IDs are resolved here,
-- never accepted as arbitrary revision IDs from another account.
CREATE OR REPLACE FUNCTION app.set_event_lent_decks(
  p_event_id uuid, p_participant_id uuid, p_deck_ids uuid[]
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  part app.event_participant;
  offered uuid[];
  revisions uuid[];
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable'));
  END IF;
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('host','only the host can lend decks'));
  END IF;
  IF ev.play_mode <> 'open' OR ev.card_source <> 'constructed' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('lending','deck lending requires Open Play Constructed'));
  END IF;
  SELECT * INTO part FROM app.event_participant
  WHERE id = p_participant_id AND event_id = ev.id AND NOT dropped FOR UPDATE;
  IF NOT FOUND OR part.account_id = actor OR
     (part.controller_kind = 'ai' AND part.sponsor_account_id IS DISTINCT FROM actor) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('participant','seat unavailable'));
  END IF;
  -- Allow a stranded host to supply a missing bot deck before the first
  -- successful bootstrap. Never change a choice underneath a controller.
  IF ev.state <> 'lobby' AND NOT (
    part.controller_kind = 'ai' AND ev.state = 'running' AND ev.tournament_structure = 'single_match'
    AND NOT EXISTS (SELECT 1 FROM app.match WHERE event_id = ev.id)
    AND NOT EXISTS (
      SELECT 1 FROM app.room r JOIN app.room_slot s ON r.id = s.room_id
      WHERE r.launch_event_id = ev.id AND s.seat_index = part.seat_index
      AND (s.deck_revision_id IS NOT NULL OR r.state NOT IN ('lobby','countdown'))
    )
  ) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','deck selection has closed'));
  END IF;

  SELECT array_agg(id ORDER BY id) INTO offered FROM (SELECT DISTINCT unnest(p_deck_ids) AS id) ids;
  SELECT array_agg(d.current_revision_id ORDER BY d.id) INTO revisions
  FROM (
    SELECT d.id, d.current_revision_id FROM app.deck d
    JOIN app.deck_revision r ON r.deck_id = d.id AND r.id = d.current_revision_id AND r.sealed_at IS NOT NULL
    WHERE d.id = ANY(offered) AND d.account_id = actor AND d.source_kind = 'account'
      AND d.mode = 'open' AND (ev.format_id IS NULL OR ev.format_id = d.format_id)
      AND (ev.allow_custom_cards OR NOT app.deck_revision_has_custom_cards(r.id))
    ORDER BY d.id FOR SHARE OF d
  ) d;
  IF cardinality(revisions) IS DISTINCT FROM cardinality(offered) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','a deck is unavailable or does not match the table'));
  END IF;

  DELETE FROM app.event_lent_deck WHERE event_id = ev.id AND participant_id = part.id;
  INSERT INTO app.event_lent_deck(event_id,participant_id,host_account_id,deck_id,deck_revision_id)
  SELECT ev.id, part.id, actor, id, revision FROM unnest(offered, revisions) loan(id, revision);

  IF part.controller_kind = 'human' AND part.deck_revision_id IS NOT NULL
     AND NOT coalesce(part.deck_revision_id = ANY(revisions),false)
     AND NOT EXISTS (
       SELECT 1 FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id
       WHERE r.id = part.deck_revision_id AND d.account_id = part.account_id
     ) THEN
    UPDATE app.event_participant SET deck_revision_id = NULL, is_ready = false WHERE id = part.id;
    UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id AND countdown_ends_at IS NOT NULL;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'eventId',ev.id,'participantId',part.id,'lentCount',coalesce(cardinality(offered),0)));
END $$;

DROP FUNCTION IF EXISTS app.provision_event_backing_room(uuid,uuid);
CREATE OR REPLACE FUNCTION app.provision_event_backing_room(
  p_event_id uuid, p_profile_id uuid DEFAULT NULL,
  p_legality uuid DEFAULT NULL, p_release uuid DEFAULT NULL
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  lobby app.room;
  launched app.match;
  bot app.room_slot;
  selected uuid;
  target_bracket int;
  result jsonb;
  profile uuid;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure <> 'single_match' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','unavailable'));
  END IF;
  profile := coalesce(p_profile_id, ev.table_profile_revision_id);
  SELECT * INTO lobby FROM app.room WHERE launch_event_id = ev.id FOR NO KEY UPDATE;
  SELECT * INTO launched FROM app.match WHERE event_id = ev.id OR room_id = lobby.id;
  IF FOUND THEN
    IF launched.state = 'active' AND launched.current_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status','success','data',jsonb_build_object(
        'phase','active','matchId',launched.id,'gameId',launched.current_game_id));
    ELSIF launched.state = 'ready' AND launched.reserved_game_id IS NOT NULL THEN
      RETURN jsonb_build_object('status','success','data',jsonb_build_object(
        'phase','reserved','matchId',launched.id,'gameId',launched.reserved_game_id));
    END IF;
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','already resolved'));
  END IF;
  IF ev.format_id IS NULL OR profile IS NULL OR ev.play_mode <> 'open' OR ev.is_ranked THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','unsupported table'));
  END IF;
  IF lobby.id IS NULL THEN
    INSERT INTO app.room(launch_event_id, host_id, format_id, profile_id, mode, visibility,
      competitive, structure, state, revision, countdown_at, allow_custom_cards, share_host_decks)
    VALUES (ev.id, ev.host_account_id, ev.format_id, profile, ev.play_mode, 'private',
      false, 'bo1', 'countdown', 0, clock_timestamp(), ev.allow_custom_cards, ev.share_host_decks)
    RETURNING * INTO lobby;
    INSERT INTO app.room_slot(room_id, seat_index, account_id, sponsor_id, controller_kind,
      ai_tier, team_ref, deck_revision_id, ready)
    SELECT lobby.id, seat_index, account_id, sponsor_account_id, controller_kind,
      coalesce(ai_tier, 'normal'), team_ref, deck_revision_id, controller_kind = 'human'
    FROM app.event_participant WHERE event_id = ev.id AND NOT dropped ORDER BY seat_index;
  END IF;
  IF lobby.host_id IS DISTINCT FROM ev.host_account_id OR lobby.profile_id <> profile
     OR lobby.format_id <> ev.format_id OR lobby.state NOT IN ('lobby','countdown')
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
     ) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','roster changed'));
  END IF;

  -- A specified bracket is a hard constraint. Otherwise prefer the nearest
  -- bracket to the rounded average of assessed human decks (default 2).
  SELECT coalesce(ev.commander_bracket, round(avg(greatest(a.deterministic_floor,a.assessed_bracket))), 2)
    INTO target_bracket FROM app.room_slot s
    JOIN app.deck_bracket_assessment a ON a.deck_revision_id = s.deck_revision_id
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'human';

  -- Resolve the most constrained offers first so a large offer cannot take
  -- another bot's only option. Pool seats see all loaned command zones.
  FOR bot IN SELECT s.* FROM app.room_slot s
    JOIN app.event_participant p ON p.event_id = ev.id AND p.seat_index = s.seat_index AND NOT p.dropped
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL AND s.controller_kind = 'ai'
    ORDER BY nullif((SELECT count(*) FROM app.event_lent_deck l
                      WHERE l.event_id = ev.id AND l.participant_id = p.id),0) NULLS LAST, s.seat_index
  LOOP
    IF EXISTS (SELECT 1 FROM app.ai_runner_binding WHERE room_slot_id = bot.id AND desired_state = 'running') THEN
      CONTINUE;
    END IF;
    -- Pick one pinned revision per seat, once. A retry keeps the binding
    -- (including its deck) even if the pool or host library has since changed.
    selected := bot.deck_revision_id;
    IF selected IS NULL THEN
      SELECT loan.deck_revision_id INTO selected
      FROM app.event_participant participant
      JOIN app.event_lent_deck loan ON loan.event_id = participant.event_id AND loan.participant_id = participant.id
      WHERE participant.event_id = ev.id AND participant.seat_index = bot.seat_index
        AND loan.host_account_id = lobby.host_id AND NOT participant.dropped
        AND app.room_seat_can_use_deck(lobby.id, lobby.host_id, loan.deck_revision_id, 'ai')
      ORDER BY EXISTS (
        SELECT 1 FROM app.room_slot other
        WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND other.controller_kind = 'ai'
          AND other.deck_revision_id = loan.deck_revision_id
      ), random() LIMIT 1;
    END IF;
    IF selected IS NULL THEN
      SELECT r.id INTO selected
      FROM app.ai_system_pool_entry pool
      JOIN app.deck d ON d.id = pool.deck_id AND d.source_kind = 'system_pool'
      JOIN app.format f ON f.id = d.format_id AND f.key = pool.format_key
      JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.sealed_at IS NOT NULL
      LEFT JOIN app.deck_bracket_assessment assessment ON assessment.deck_revision_id = r.id
      CROSS JOIN LATERAL (
        SELECT greatest(pool.commander_bracket,assessment.deterministic_floor,assessment.assessed_bracket) AS bracket
      ) power
      WHERE d.format_id = ev.format_id AND d.mode = ev.play_mode AND pool.active AND pool.stage2_verified
        AND pool.legality_revision_id = coalesce(p_legality, (
          SELECT lr.id FROM app.legality_revision lr WHERE lr.effective_at <= statement_timestamp()
          AND EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id AND cl.format_id = ev.format_id)
          ORDER BY lr.effective_at DESC, lr.id DESC LIMIT 1
        ))
        AND (ev.commander_bracket IS NULL OR power.bracket = ev.commander_bracket)
        AND NOT EXISTS (
          SELECT 1 FROM app.deck_entry de JOIN app.card_definition c ON c.id = de.definition_id
          WHERE de.revision_id = r.id AND (c.stage2_playable IS FALSE OR
            (p_release IS NOT NULL AND NOT EXISTS (
              SELECT 1 FROM app.card_definition_revision cr JOIN app.release_card_program cp
                ON cp.definition_revision_id = cr.id AND cp.release_id = p_release
              WHERE cr.definition_id = de.definition_id
            )))
        )
      -- Compare actual command-zone definition IDs, including both commanders
      -- of a pair and alternate printings. Prefer unique seats when available.
      ORDER BY EXISTS (
        SELECT 1 FROM app.room_slot other
        WHERE other.room_id = lobby.id AND other.retired_at IS NULL AND
          (other.deck_revision_id = r.id OR EXISTS (
            SELECT 1 FROM app.deck_entry used JOIN app.deck_entry candidate
              ON candidate.definition_id = used.definition_id AND candidate.revision_id = r.id
            WHERE used.revision_id = other.deck_revision_id AND used.section = 'commander'
              AND candidate.section = 'commander'
          ))
      ), abs(power.bracket - target_bracket), pool.tier = 'competitive' DESC, random() LIMIT 1;
    END IF;
    IF selected IS NULL THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('botDeck','unavailable'));
    END IF;
    result := app.bootstrap_ai_slot(lobby.host_id, bot.id, lobby.revision, selected, gen_random_uuid());
    IF result->>'status' IS DISTINCT FROM 'success' THEN RETURN result; END IF;
    SELECT * INTO lobby FROM app.room WHERE id = lobby.id;
  END LOOP;

  IF EXISTS (SELECT 1 FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL
    AND controller_kind = 'ai' AND NOT app.ai_slot_ready(id)) THEN
    RETURN jsonb_build_object('status','success','data',jsonb_build_object('phase','preparing'));
  END IF;
  -- Bootstrap clears room readiness. The event countdown has already elapsed
  -- and the event roster and human deck revisions were checked under lock.
  IF lobby.state = 'lobby' THEN
    UPDATE app.room_slot SET ready = true WHERE room_id = lobby.id AND retired_at IS NULL AND controller_kind = 'human';
    UPDATE app.room SET state = 'countdown', countdown_at = clock_timestamp(), revision = revision + 1
    WHERE id = lobby.id RETURNING * INTO lobby;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'phase','ready','roomId',lobby.id,'revision',lobby.revision::text));
END $$;

REVOKE ALL ON FUNCTION app.provision_event_backing_room(uuid,uuid,uuid,uuid) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.provision_event_backing_room(uuid,uuid,uuid,uuid) TO service_role;

NOTIFY pgrst, 'reload schema';
COMMIT;
