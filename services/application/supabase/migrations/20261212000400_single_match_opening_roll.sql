-- Keep existing function ownership and grants. Existing matches are untouched.
CREATE OR REPLACE FUNCTION app.finalize_event_single_match(
  p_event_id uuid,
  p_match_id uuid,
  p_game_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  ev app.event;
  selection app.native_opening_selection;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  UPDATE app.match m SET event_id = p_event_id
  WHERE m.id = p_match_id AND (m.event_id IS NULL OR m.event_id = p_event_id)
    AND EXISTS (SELECT 1 FROM app.game g WHERE g.id = p_game_id AND g.match_id = m.id);
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  INSERT INTO app.match_spectator_policy(
    match_id, allow_spectators, delay_seconds, organizer_zero_delay,
    reveal_hands_after_delay, broadcast_overlay_enabled
  ) VALUES (
    p_match_id,
    true,
    CASE
      WHEN ev.host_is_spectator OR ev.organizer_zero_delay THEN 0
      ELSE greatest(coalesce(ev.spectator_delay_seconds, 180), 180)
    END,
    (ev.host_is_spectator OR ev.organizer_zero_delay),
    true,
    true
  )
  ON CONFLICT (match_id) DO NOTHING;

  -- Locking, rerolls, the 120-second human deadline and retry identity are
  -- owned by the native selector. Never overwrite a decision on a launch retry.
  selection := app.ensure_native_opening_selection(p_game_id);
  IF selection.game_id IS NOT NULL AND selection.first_id IS NULL AND EXISTS (
    SELECT 1 FROM app.match_seat WHERE id = selection.chooser_id AND controller_kind = 'ai'
  ) THEN
    -- Match the controller's play-first policy even before the bot worker is attached.
    PERFORM app.native_opening_seat_choice(selection.chooser_id, p_game_id, true, NULL, NULL);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('matchId', p_match_id, 'gameId', p_game_id)
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_my_active_session() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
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
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.state NOT IN ('completed', 'canceled', 'abandoned', 'voided')
    AND NOT EXISTS (SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id)
  ORDER BY m.started_at DESC NULLS LAST, m.id DESC
  LIMIT 1;

  -- Only the already authenticated participant can see this opening. Older
  -- event games with a fabricated seat-one result have no committed rounds.
  IF v_match IS NOT NULL AND v_match->>'state' IN ('ready', 'active') THEN
    SELECT jsonb_build_object(
      'gameId', o.game_id, 'chooserSeatId', o.chooser_id, 'firstSeatId', o.first_id,
      'yourChoice', o.chooser_id = viewer.id,
      'rollRounds', o.roll_rounds,
      'seats', (
        SELECT jsonb_agg(jsonb_build_object(
          'seatId', s.id, 'name', CASE WHEN a.state = 'active' THEN a.username END,
          'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier END,
          'diceId', CASE WHEN deck_owner.state IN ('active', 'deletion_pending')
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
    JOIN app.native_opening_selection o ON o.game_id = coalesce(m.reserved_game_id, m.current_game_id)
    WHERE m.id = (v_match->>'matchId')::uuid AND m.event_id IS NOT NULL
      AND jsonb_array_length(o.roll_rounds) > 0;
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
    JOIN app.native_opening_selection o ON o.game_id = m.reserved_game_id
    WHERE m.event_id = (v_event->>'eventId')::uuid AND m.state = 'ready'
      AND o.first_id IS NULL AND o.choice_expires_at > now()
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
END $$;
