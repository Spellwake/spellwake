-- A Collection player uses inventory-backed cards. The only exception is
-- the computer's own published preset, never a sponsor's private deck.
BEGIN;

CREATE FUNCTION app.is_player_collection_room(p_room uuid)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT FROM app.room r JOIN app.event e ON e.id = r.launch_event_id
    WHERE r.id = p_room AND r.host_id = e.host_account_id AND r.format_id = e.format_id
      AND e.origin = 'player' AND e.card_source = 'constructed' AND e.tournament_structure = 'single_match'
      AND e.play_mode = 'collection' AND NOT e.is_ranked AND NOT e.allow_custom_cards AND NOT e.share_host_decks
      AND r.mode = 'collection' AND r.visibility = 'private' AND r.structure = 'bo1'
      AND NOT r.competitive AND NOT r.allow_custom_cards AND NOT r.share_host_decks
      AND r.queue_claim_receipt_id IS NULL AND r.scheduled_event_id IS NULL
      AND to_jsonb(r)->>'tournament_event_id' IS NULL
  )
$$;
REVOKE ALL ON FUNCTION app.is_player_collection_room(uuid) FROM PUBLIC, anon, authenticated, service_role;

-- Both AI bootstrap and the native source reader use room_seat_can_use_deck.
-- Check the same authorization again under the deck lock during admission.
DO $seats$
DECLARE
  src text;
  marker text;
BEGIN
  src := pg_get_functiondef('app.room_seat_can_use_deck(uuid,uuid,uuid,text)'::regprocedure);
  marker := 'IF lib.id IS NULL OR lib.mode <> lobby.mode OR lib.format_id <> lobby.format_id THEN';
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown room deck authorization'; END IF;
  EXECUTE replace(src, marker, $pool$IF p_controller_kind = 'ai' AND app.is_player_collection_room(lobby.id) THEN
    RETURN EXISTS (
      SELECT FROM app.ai_system_pool_entry pool
      JOIN app.format f ON f.key = pool.format_key
      WHERE pool.deck_id = lib.id AND pool.active AND pool.stage2_verified
        AND lib.source_kind = 'system_pool' AND lib.account_id IS NULL AND lib.mode = 'open'
        AND f.id = lobby.format_id AND lib.format_id = f.id AND lib.current_revision_id = rev.id
        AND p_actor = lobby.host_id AND NOT app.deck_revision_has_custom_cards(rev.id)
    );
  END IF;
  $pool$ || marker);

  src := pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure);
  marker := 'OR library.mode <> source_match.mode OR library.format_id <> source_match.format_id';
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown match deck authorization'; END IF;
  EXECUTE replace(src, marker, $accept$OR library.format_id <> source_match.format_id
       OR (CASE WHEN seat.controller_kind = 'ai' AND source_match.mode = 'collection'
                    AND app.is_player_collection_room(source_match.room_id)
               THEN NOT app.room_seat_can_use_deck(source_match.room_id, seat.sponsor_id, revision.id, 'ai')
               ELSE library.mode <> source_match.mode END)$accept$);

  -- Commander has an additional admission allowlist. Keep the pilot,
  -- ranked, sponsor and controller readiness restrictions in place.
  src := replace(pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure), chr(13), '');
  marker := E'          room.mode = ''open''\n          OR (\n            room.mode = ''collection''';
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown Commander room policy'; END IF;
  EXECUTE replace(src, marker, E'          app.is_player_collection_room(room.id)\n          OR ' || ltrim(marker));
END $seats$;

-- A supplied game pin takes precedence over the daily pool revision. For a
-- different pin inspect actual cards, including sideboards in duel formats.
-- No card absent from the server release can make it through selection.
DO $selector$
DECLARE
  src text := replace(pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure), chr(13), '');
  pin text := replace($pin$IF fmt_key = 'commander' AND req_legality IS NOT NULL THEN
    resolved_legality := req_legality;
  ELSIF req_legality IS NOT NULL AND EXISTS (
    SELECT 1 FROM app.card_legality cl
    WHERE cl.legality_revision_id = req_legality AND cl.format_id = effective_format_id
  ) THEN$pin$, chr(13), '');
  leg text := replace($leg$ELSE
      CONTINUE WHEN chosen.legality_revision_id IS DISTINCT FROM resolved_legality;$leg$, chr(13), '');
  release_filter text := $filter$fmt_key = 'commander' AND req_release IS NOT NULL AND NOT EXISTS ($filter$;
  commander_check text := $cmd$IF fmt_key = 'commander' AND req_legality IS NOT NULL THEN$cmd$;
BEGIN
  IF position(pin IN src) = 0 OR position(leg IN src) = 0 OR position(release_filter IN src) = 0
    THEN RAISE EXCEPTION 'Unknown AI pool qualification'; END IF;
  src := replace(src, pin, 'IF req_legality IS NOT NULL THEN');
  IF position(commander_check IN src) = 0 THEN RAISE EXCEPTION 'Unknown Commander qualification'; END IF;
  src := replace(src, commander_check, $cmd$IF fmt_key = 'commander' THEN$cmd$);
  src := replace(src, release_filter, 'req_release IS NOT NULL AND NOT EXISTS (');
  EXECUTE replace(src, leg, $rules$ELSE
      CONTINUE WHEN EXISTS (
        SELECT FROM app.deck_entry de
        LEFT JOIN app.card_legality exact_rule ON exact_rule.definition_id = de.definition_id
          AND exact_rule.format_id = fmt_id AND exact_rule.legality_revision_id = resolved_legality
        LEFT JOIN app.card_legality vintage_rule ON fmt_key = 'canadian-highlander'
          AND vintage_rule.definition_id = de.definition_id AND vintage_rule.format_id = effective_format_id
          AND vintage_rule.legality_revision_id = resolved_legality
        WHERE de.revision_id = chosen.deck_revision_id AND de.section <> 'considering'
        GROUP BY de.definition_id, exact_rule.status, vintage_rule.status
        HAVING bool_or(de.printing_id IS NULL)
          OR coalesce(exact_rule.status, vintage_rule.status, '') NOT IN ('legal','restricted')
          OR (coalesce(exact_rule.status, vintage_rule.status) = 'restricted' AND (
            fmt_key NOT IN ('vintage','oldschool','duel','tlr','canadian-highlander')
            OR sum(de.quantity) > 1 OR (fmt_key IN ('duel','tlr') AND bool_or(de.section = 'commander'))
          ))
      );
    $rules$);
END $selector$;

-- The service can prepare a due lobby before reservation starts the event.
-- Existing running events still follow the same idempotent recovery path.
DO $provision$
DECLARE
  src text := replace(pg_get_functiondef('app.provision_event_backing_room(uuid,uuid,uuid,uuid)'::regprocedure), chr(13), '');
  state_check text := $state$IF NOT FOUND OR ev.state <> 'running' OR ev.tournament_structure <> 'single_match' THEN$state$;
  pins text := replace($pins$IF ev_format_key = 'commander' THEN
    profile := coalesce(p_profile_id, ev.table_profile_revision_id);
    effective_legality := p_legality;
    effective_release := p_release;
  ELSE
    profile := ev.table_profile_revision_id;
    effective_legality := NULL;
    effective_release := NULL;
  END IF;$pins$, chr(13), '');
  mode_check text := $mode$IF ev.format_id IS NULL OR profile IS NULL OR ev.play_mode <> 'open' OR ev.is_ranked THEN$mode$;
  roster_check text := 'IF lobby.host_id IS DISTINCT FROM ev.host_account_id OR lobby.profile_id <> profile';
BEGIN
  IF position(state_check IN src) = 0 OR position(pins IN src) = 0 OR position(mode_check IN src) = 0
     OR position(roster_check IN src) = 0 THEN RAISE EXCEPTION 'Unknown single match provisioning'; END IF;
  src := replace(src, state_check, $due$IF NOT FOUND OR ev.tournament_structure <> 'single_match' OR NOT (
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
  ) THEN$due$);
  src := replace(src, pins, $all_formats$profile := coalesce(p_profile_id, ev.table_profile_revision_id);
  effective_legality := p_legality;
  effective_release := p_release;$all_formats$);
  src := replace(src, mode_check, $allowed$IF ev.format_id IS NULL OR profile IS NULL OR ev.is_ranked
     OR NOT EXISTS (
       SELECT FROM app.table_profile_revision tpr WHERE tpr.id = profile
         AND (ev.play_mode = 'open' OR tpr.admission_qualification_ref IS NOT NULL)
     )
     OR (ev.play_mode <> 'open' AND NOT (
       ev.play_mode = 'collection' AND ev.origin = 'player' AND ev.card_source = 'constructed'
       AND NOT ev.allow_custom_cards AND NOT ev.share_host_decks
     )) THEN$allowed$);
  EXECUTE replace(src, roster_check, roster_check || $same$
     OR lobby.mode <> ev.play_mode OR (ev.play_mode = 'collection' AND NOT app.is_player_collection_room(lobby.id))$same$);
END $provision$;

COMMIT;
