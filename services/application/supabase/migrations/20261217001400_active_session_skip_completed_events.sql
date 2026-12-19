-- Never trap a player in `Rejoin active match` for a match belonging to an
-- event they already dropped from, a completed/canceled event, a completed
-- tournament pairing, or a `no_contest` match.

CREATE OR REPLACE FUNCTION app.read_my_active_session()
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_match jsonb := NULL;
  v_event jsonb := NULL;
  v_opening jsonb;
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
  LEFT JOIN app.event ev ON ev.id = m.event_id
  LEFT JOIN app.event_pairing ep ON ep.id = m.event_pairing_id
  LEFT JOIN app.event_participant ep_me
    ON ep_me.event_id = m.event_id AND ep_me.account_id = actor
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.state NOT IN ('completed', 'canceled', 'abandoned', 'voided', 'no_contest')
    AND NOT EXISTS (SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id)
    AND (ev.id IS NULL OR ev.state NOT IN ('completed', 'canceled', 'abandoned'))
    AND (ep.id IS NULL OR ep.state NOT IN ('completed', 'forfeited', 'canceled'))
    AND coalesce(ep_me.dropped, false) = false
  ORDER BY m.started_at DESC NULLS LAST, m.id DESC
  LIMIT 1;

  -- Only the already authenticated participant can see this opening. Older
  -- event games with a fabricated seat-one result have no committed rounds.
  IF v_match IS NOT NULL AND v_match->>'state' IN ('ready', 'active') THEN
    SELECT jsonb_build_object(
      'gameId', coalesce(w.game_id, o.game_id), 'chooserSeatId', o.chooser_id, 'firstSeatId', o.first_id,
      'yourChoice', o.chooser_id = viewer.id,
      'rollRounds', o.roll_rounds,
      'seats', (
        SELECT jsonb_agg(jsonb_build_object(
          'seatId', s.id, 'name', CASE WHEN a.state = 'active' THEN a.username END,
          'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier END,
          'diceId', CASE
            WHEN s.controller_kind = 'ai'
              THEN app.resolve_bot_appearance(s.id, NULL)->>'diceId'
            WHEN deck_owner.state IN ('active', 'deletion_pending')
              THEN app.resolve_account_appearance(deck_owner.id, d.back_id, d.sleeve_id, d.dice_id, d.playmat_id)->>'diceId'
            ELSE '00000000-0000-4000-8000-000000000003' END
        ) ORDER BY s.seat_index)
        FROM app.match_seat s
        JOIN app.deck_revision r ON r.id = s.source_revision_id
        JOIN app.deck d ON d.id = r.deck_id
        LEFT JOIN app.account deck_owner ON deck_owner.id = coalesce(d.account_id, s.sponsor_id)
        LEFT JOIN app.account a ON a.id = s.account_id
        WHERE s.match_id = m.id
      )
    ) INTO v_opening
    FROM app.match m
    JOIN app.match_seat viewer ON viewer.match_id = m.id AND viewer.account_id = actor
    LEFT JOIN app.native_opening_selection o ON o.game_id = coalesce(m.reserved_game_id, m.current_game_id)
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL
    WHERE m.id = (v_match->>'matchId')::uuid
      AND (w.game_id IS NOT NULL OR jsonb_array_length(o.roll_rounds) > 0 OR (
        m.structure = 'bo3' AND o.roll_rounds = '[]'::jsonb AND EXISTS (
          SELECT 1 FROM app.game g
          WHERE g.id = o.game_id AND g.match_id = m.id AND g.game_index > 0
        )
      ));
    IF v_opening->'chooserSeatId' = 'null'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('preparing', true, 'yourChoice', false, 'rollRounds', '[]'::jsonb);
    ELSIF v_opening->'rollRounds' = '[]'::jsonb THEN
      v_opening := v_opening || jsonb_build_object('fromPreviousGame', true);
    END IF;
    IF v_opening IS NOT NULL THEN
      v_match := v_match || jsonb_build_object('opening', v_opening);
    END IF;
  END IF;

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

  -- A spectator host has no match seat. Reveal only that the launch needs
  -- to wait, never the identity of the chooser or their selection.
  IF v_event->>'isHost' = 'true' AND v_event->>'state' = 'running'
     AND v_event->>'tournamentStructure' = 'single_match' AND EXISTS (
    SELECT 1 FROM app.match m
    LEFT JOIN app.native_opening_selection o ON o.game_id = m.reserved_game_id
    LEFT JOIN app.opening_wait w ON w.game_id = m.reserved_game_id AND w.released_at IS NULL
    WHERE m.event_id = (v_event->>'eventId')::uuid AND m.state = 'ready'
      AND (w.game_id IS NOT NULL OR (o.first_id IS NULL AND o.choice_expires_at > now()))
  ) THEN
    v_event := v_event || jsonb_build_object('awaitingStarter', true);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'activeMatch', v_match,
      'activeSyncEvent', v_event
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.read_my_active_session() FROM PUBLIC, anon, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_active_session() TO authenticated, service_role;
