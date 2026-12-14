-- Player-hosted Open Play single games. Keep deck failures in the editable
-- lobby, before any holds are consumed or controllers are created.
BEGIN;

-- Resolve unspecified Open Play Commander art once, at save time. Do not
-- rewrite sealed history or change Collection ownership. Merge a default
-- and an explicit copy of the same printing into one revision entry.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.save_deck_contents(uuid,uuid,uuid,jsonb,uuid,jsonb)'::regprocedure);
  marker text := $old$SELECT revision, (e->>'definitionId')::uuid, (e->>'printingId')::uuid, e->>'section', (e->>'quantity')::numeric
  FROM jsonb_array_elements(p_entries) e;$old$;
BEGIN
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unexpected deck save projection'; END IF;
  EXECUTE replace(source, marker, $new$
  SELECT revision, resolved.card, resolved.art, resolved.zone, sum(resolved.qty)
  FROM (
    SELECT (e->>'definitionId')::uuid AS card, e->>'section' AS zone, (e->>'quantity')::numeric AS qty,
      coalesce((e->>'printingId')::uuid, CASE WHEN saved.mode = 'open'
        AND EXISTS (SELECT FROM app.format WHERE id = saved.format_id AND key = 'commander')
        THEN (SELECT pr.id FROM app.printing pr
              WHERE pr.definition_id = (e->>'definitionId')::uuid
                AND app.catalogue_source_visible(pr.catalogue_receipt_id)
              ORDER BY (pr.language = 'en') DESC, (pr.finish = 'nonfoil') DESC, pr.id LIMIT 1)
      END) AS art
    FROM jsonb_array_elements(p_entries) e
  ) resolved GROUP BY resolved.card, resolved.art, resolved.zone;
  $new$);
END $migration$;

-- Preflight only. Native admission still checks the exact release and rules.
CREATE FUNCTION app.lobby_deck_issue(ev app.event, revision uuid) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  commander boolean;
  headers jsonb := coalesce(nullif(current_setting('request.headers',true),''),'{}')::jsonb;
  release_pin uuid := (headers->>'x-commander-release')::uuid;
BEGIN
  IF NOT EXISTS (
    SELECT FROM app.deck_revision r JOIN app.deck d ON d.id = r.deck_id
    WHERE r.id = revision AND r.sealed_at IS NOT NULL AND d.format_id = ev.format_id AND d.mode = ev.play_mode
  ) THEN RETURN 'Select an eligible deck.'; END IF;
  IF EXISTS (
    SELECT FROM app.deck_entry e JOIN app.card_definition c ON c.id = e.definition_id
    WHERE e.revision_id = revision AND e.section IN ('main','commander') AND c.stage2_playable IS FALSE
  ) OR EXISTS (
    SELECT FROM app.deck_custom_entry e JOIN app.custom_card_revision c ON c.id = e.custom_card_revision_id
    WHERE e.revision_id = revision AND (NOT ev.allow_custom_cards OR c.stage2_playable IS NOT TRUE)
  ) THEN RETURN 'Choose a deck with supported cards.'; END IF;

  SELECT key = 'commander' INTO commander FROM app.format WHERE id = ev.format_id;
  IF NOT commander AND (
    SELECT coalesce(sum(quantity),0) FROM (
      SELECT quantity FROM app.deck_entry WHERE revision_id = revision AND section = 'main'
      UNION ALL SELECT quantity FROM app.deck_custom_entry WHERE revision_id = revision AND section = 'main'
    ) cards
  ) < 60 THEN RETURN 'Choose a complete constructed deck.'; END IF;
  IF commander THEN
    IF release_pin IS NOT NULL AND EXISTS (
      SELECT FROM app.deck_entry e WHERE e.revision_id = revision AND e.section IN ('main','commander')
      AND NOT EXISTS (SELECT FROM app.card_definition_revision cr
        JOIN app.release_card_program cp ON cp.definition_revision_id = cr.id
        WHERE cr.definition_id = e.definition_id AND cp.release_id = release_pin)
    ) THEN RETURN 'Choose a deck supported by this release.'; END IF;
    IF EXISTS (SELECT FROM app.deck_entry WHERE revision_id = revision
               AND section IN ('main','commander') AND printing_id IS NULL) THEN
      RETURN 'Save this deck again to resolve its card printings.';
    END IF;
    IF NOT (SELECT coalesce(sum(quantity),0) = 100 AND count(*) FILTER (WHERE section = 'commander') BETWEEN 1 AND 2
            FROM (SELECT quantity,section FROM app.deck_entry WHERE revision_id = revision
                  UNION ALL SELECT quantity,section FROM app.deck_custom_entry WHERE revision_id = revision) cards
            WHERE section IN ('main','commander')) THEN
      RETURN 'Choose a complete Commander deck.';
    END IF;
  END IF;
  RETURN NULL;
END $$;

CREATE FUNCTION app.lobby_bot_ready(ev app.event, participant uuid) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  loans_ok boolean;
  headers jsonb := coalesce(nullif(current_setting('request.headers',true),''),'{}')::jsonb;
  commander boolean;
BEGIN
  -- Every possible draw must pass. No loan means the existing pool selector
  -- determines availability. Its random result is never exposed to players.
  SELECT bool_and(app.lobby_deck_issue(ev,l.deck_revision_id) IS NULL)
    INTO loans_ok FROM app.event_lent_deck l
    WHERE l.event_id = ev.id AND l.participant_id = participant AND l.host_account_id = ev.host_account_id;
  IF loans_ok IS NOT NULL THEN RETURN loans_ok; END IF;
  SELECT key = 'commander' INTO commander FROM app.format WHERE id = ev.format_id;
  RETURN coalesce((app.select_ai_pool_deck(jsonb_build_object(
    'releaseId', CASE WHEN commander THEN headers->>'x-commander-release' END,
    'legalityRevisionId', CASE WHEN commander THEN headers->>'x-commander-legality' END,
    'formatId', ev.format_id, 'playMode', ev.play_mode, 'targetBracket', ev.commander_bracket,
    'exactBracket', ev.commander_bracket IS NOT NULL
  ))->>'found')::boolean, false);
END $$;

CREATE FUNCTION app.lobby_deck_checks_apply(ev app.event) RETURNS boolean
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT ev.origin = 'player' AND ev.state = 'lobby' AND ev.play_mode = 'open'
    AND ev.card_source = 'constructed' AND ev.tournament_structure = 'single_match'
$$;

CREATE FUNCTION app.initialize_lobby_readiness() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE ev app.event;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = NEW.event_id;
  IF app.lobby_deck_checks_apply(ev) THEN
    IF NEW.controller_kind = 'ai' THEN
      NEW.is_ready := app.lobby_bot_ready(ev, NEW.id);
    ELSIF TG_OP = 'UPDATE' AND OLD.deck_revision_id IS DISTINCT FROM NEW.deck_revision_id THEN
      NEW.is_ready := false;
    END IF;
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER initialize_lobby_readiness BEFORE INSERT OR UPDATE OF deck_revision_id
ON app.event_participant FOR EACH ROW EXECUTE FUNCTION app.initialize_lobby_readiness();

CREATE FUNCTION app.lobby_readiness_issue(ev app.event, actor_id uuid, require_ready boolean)
RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  seat app.event_participant;
  issue text;
  ready boolean;
  first_issue text;
BEGIN
  IF NOT app.lobby_deck_checks_apply(ev) THEN RETURN NULL; END IF;
  FOR seat IN SELECT * FROM app.event_participant WHERE event_id = ev.id AND NOT dropped ORDER BY seat_index LOOP
    IF seat.controller_kind = 'ai' THEN
      ready := app.lobby_bot_ready(ev,seat.id);
      IF ready IS DISTINCT FROM seat.is_ready THEN
        UPDATE app.event_participant SET is_ready = ready WHERE id = seat.id;
      END IF;
      IF NOT ready THEN
        first_issue := coalesce(first_issue, 'A bot deck is no longer eligible for this table.');
      END IF;
    ELSIF require_ready OR seat.account_id = actor_id OR seat.is_ready THEN
      issue := app.lobby_deck_issue(ev,seat.deck_revision_id);
      IF issue IS NOT NULL OR (require_ready AND NOT seat.is_ready) THEN
        IF seat.is_ready THEN UPDATE app.event_participant SET is_ready = false WHERE id = seat.id; END IF;
        first_issue := coalesce(first_issue, CASE WHEN seat.account_id = actor_id THEN issue END, 'A player is not ready.');
      END IF;
    END IF;
  END LOOP;
  IF first_issue IS NULL AND EXISTS (
    SELECT FROM app.ai_daily_quota_for_account(ev.host_account_id) policy
    CROSS JOIN LATERAL (
      SELECT count(*) AS seats FROM app.event_participant
      WHERE event_id = ev.id AND NOT dropped AND controller_kind = 'ai' AND ai_tier = 'advanced'
    ) bots
    LEFT JOIN app.ai_usage_daily u ON u.account_id = ev.host_account_id
      AND u.usage_day = (clock_timestamp() AT TIME ZONE 'UTC')::date
    WHERE bots.seats > 0 AND (coalesce(u.used_matches,0) >= policy.daily_limit
      OR coalesce(u.used_advanced_seats,0) + bots.seats > policy.hard_cap)
  ) THEN RETURN 'Daily limit reached. Switch to Basic Bots to start.'; END IF;
  RETURN first_issue;
END $$;

REVOKE ALL ON FUNCTION app.lobby_deck_issue(app.event,uuid), app.lobby_bot_ready(app.event,uuid),
  app.lobby_deck_checks_apply(app.event), app.initialize_lobby_readiness(),
  app.lobby_readiness_issue(app.event,uuid,boolean) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

-- Retain authorization, blind drafts, quota and economy guards. Splice only
-- after the existing event row lock and actor checks. Abort on schema drift.
DO $migration$
DECLARE
  source text;
  marker text;
  check_sql text := $check$
  DECLARE problem text;
  BEGIN
    problem := app.lobby_readiness_issue(ev,actor,REQUIRE_READY);
    IF problem IS NOT NULL THEN
      UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id AND countdown_ends_at IS NOT NULL;
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('ready',problem));
    END IF;
  END;
  $check$;
BEGIN
  -- Retry only before reservation. Lock in provisioning order and invalidate
  -- any stale admission observation with the old backing room revision.
  source := pg_get_functiondef('app.select_event_deck(uuid,uuid)'::regprocedure);
  marker := 'IF NOT FOUND OR ev.state <> ''lobby'' THEN';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown selection guard'; END IF;
  source := replace(source,marker,$retry$
    IF NOT FOUND OR (ev.state <> 'lobby' AND NOT (
      ev.state = 'running' AND ev.host_account_id = actor AND ev.origin = 'player'
      AND ev.play_mode = 'open' AND ev.tournament_structure = 'single_match'
      AND NOT ev.is_ranked AND p_deck_revision_id IS NOT NULL
    )) THEN
  $retry$);
  marker := 'IF ev.countdown_ends_at IS NOT NULL AND p_deck_revision_id IS NOT NULL THEN';
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown selection countdown'; END IF;
  source := replace(source,marker,'IF ev.state = ''lobby'' AND ev.countdown_ends_at IS NOT NULL AND p_deck_revision_id IS NOT NULL THEN');
  marker := 'UPDATE app.event_participant
  SET deck_revision_id = p_deck_revision_id';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown selection writer'; END IF;
  EXECUTE replace(source,marker,$retry$
    IF ev.state = 'running' THEN
      DECLARE lobby app.room;
      BEGIN
        SELECT * INTO lobby FROM app.room WHERE launch_event_id = ev.id FOR UPDATE;
        IF part.dropped OR app.lobby_deck_issue(ev,p_deck_revision_id) IS NOT NULL
          OR EXISTS (SELECT FROM app.match WHERE event_id = ev.id OR room_id = lobby.id)
          OR (lobby.id IS NOT NULL AND lobby.state NOT IN ('lobby','countdown')) THEN
          RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Cannot replace this deck.'));
        END IF;
        IF lobby.id IS NOT NULL THEN
          UPDATE app.room_slot SET deck_revision_id = p_deck_revision_id
            WHERE room_id = lobby.id AND account_id = actor AND retired_at IS NULL AND controller_kind = 'human';
          IF NOT FOUND THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Seat unavailable.')); END IF;
          UPDATE app.room SET revision = revision + 1 WHERE id = lobby.id;
        END IF;
      END;
    END IF;
  $retry$ || marker);

  source := pg_get_functiondef('app.set_event_ready(uuid,boolean)'::regprocedure);
  marker := 'UPDATE app.event_participant
  SET is_ready = p_ready';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown ready writer'; END IF;
  EXECUTE replace(source,marker,'IF p_ready THEN ' || replace(check_sql,'REQUIRE_READY','false') || ' END IF; ' || marker);

  source := pg_get_functiondef('app.trigger_event_countdown(uuid,boolean)'::regprocedure);
  marker := 'IF NOT p_cancel THEN';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown countdown writer'; END IF;
  EXECUTE replace(source,marker,marker || replace(check_sql,'REQUIRE_READY','true'));

  source := pg_get_functiondef('app.start_event(uuid)'::regprocedure);
  marker := 'PERFORM app.consume_event_supply_reservations(p_event_id);';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown start writer'; END IF;
  EXECUTE replace(source,marker,replace(check_sql,'REQUIRE_READY','true') || marker);

  source := pg_get_functiondef('app.set_event_lent_decks(uuid,uuid,uuid[])'::regprocedure);
  marker := 'DELETE FROM app.event_lent_deck WHERE event_id = ev.id AND participant_id = part.id;';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown loan writer'; END IF;
  source := replace(source,marker,$guard$
    IF app.lobby_deck_checks_apply(ev) THEN
      IF ev.countdown_ends_at IS NOT NULL THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Stop the countdown first.'));
      END IF;
      IF EXISTS (SELECT FROM unnest(revisions) r WHERE app.lobby_deck_issue(ev,r) IS NOT NULL) THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Choose a complete, supported deck with card printings.'));
      END IF;
    END IF;
  $guard$ || marker);
  marker := 'IF part.controller_kind = ''human'' AND part.deck_revision_id IS NOT NULL';
  source := replace(source,chr(13),''); marker := replace(marker,chr(13),'');
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown loan completion'; END IF;
  EXECUTE replace(source,marker,$refresh$
    IF part.controller_kind = 'ai' AND app.lobby_deck_checks_apply(ev) THEN
      UPDATE app.event_participant SET is_ready = app.lobby_bot_ready(ev,part.id) WHERE id = part.id;
    END IF;
  $refresh$ || marker);
END $migration$;

UPDATE app.event_participant p SET is_ready = app.lobby_bot_ready(ev,p.id)
FROM app.event ev WHERE ev.id = p.event_id AND app.lobby_deck_checks_apply(ev)
  AND p.controller_kind = 'ai' AND NOT p.dropped;
-- Preserve the lobby identity on rejoin. Return no private bot deck data.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.read_match_seats(uuid,uuid,integer)'::regprocedure);
  marker text := '''controllerKind'', s.controller_kind,';
BEGIN
  IF position(marker IN source) = 0 THEN RAISE EXCEPTION 'Unknown match seats'; END IF;
  EXECUTE replace(source,marker,marker || $fields$
        'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier END,
        'lobbyParticipantId', CASE WHEN s.controller_kind = 'ai' THEN (
          SELECT p.id FROM app.event_participant p
          WHERE p.event_id = m.event_id AND p.seat_index = s.seat_index
            AND p.controller_kind = 'ai' AND NOT p.dropped
        ) END,
  $fields$);
END $migration$;
COMMIT;
