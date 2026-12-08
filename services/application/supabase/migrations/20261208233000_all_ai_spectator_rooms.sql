BEGIN;

-- Allow non-competitive room hosts to fill all seats with AI (converting their
-- own seat to an AI seat once all other seats are occupied) and spectate the
-- resulting all-AI match live with zero delay.
CREATE OR REPLACE FUNCTION app.add_room_ai_slot(
  p_actor uuid,
  p_room uuid,
  p_expected numeric,
  p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  lobby app.room;
  profile app.table_profile_revision;
  original_host uuid;
  actors uuid[];
  slot_id uuid;
  chosen bigint;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI slot admission requires read committed retry';
  END IF;
  IF p_actor IS NULL OR p_room IS NULL OR p_request IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_actor, p_room, p_request)
     OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid AI slot admission envelope';
  END IF;
  receipt := app.begin_account_command(
    p_actor,
    p_request,
    'ai_slot_add_v1',
    p_room::text,
    jsonb_build_object('basis', p_expected::text)
  );
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  SELECT host_id INTO original_host FROM app.room WHERE id = p_room;
  SELECT array_agg(DISTINCT a ORDER BY a) INTO actors
  FROM unnest(ARRAY[p_actor, original_host]) a
  WHERE a IS NOT NULL;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  PERFORM id FROM app.queue_entry WHERE claimed_room_id = p_room ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO lobby FROM app.room WHERE id = p_room FOR NO KEY UPDATE;
  IF lobby.host_id IS DISTINCT FROM original_host THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI slot host changed before account fence';
  END IF;
  IF EXISTS (SELECT 1 FROM app.account WHERE id = ANY(actors) AND state <> 'active') THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;
  IF lobby.id IS NULL
     OR lobby.state NOT IN ('lobby', 'countdown')
     OR lobby.competitive
     OR (
       lobby.host_id IS DISTINCT FROM p_actor
       AND NOT EXISTS (
         SELECT 1 FROM app.room_slot
         WHERE room_id = p_room AND retired_at IS NULL AND account_id = p_actor AND controller_kind = 'human'
       )
     ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('room', 'unavailable'));
  END IF;
  IF lobby.revision <> p_expected THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('revision', 'conflict'));
  END IF;
  IF lobby.queue_claim_receipt_id IS NOT NULL THEN
    RETURN app.finish_account_command(
      receipt.id,
      false,
      jsonb_build_object('queue', 'cancel the claimed room before changing its roster')
    );
  END IF;
  SELECT * INTO profile
  FROM app.table_profile_revision
  WHERE id = lobby.profile_id
    AND admission_qualification_ref IS NOT NULL
    AND seat_capacity IS NOT NULL;
  IF profile.id IS NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('room', 'unavailable'));
  END IF;

  -- Prefer an existing empty human slot, then an unused seat index.
  SELECT id INTO slot_id
  FROM app.room_slot
  WHERE room_id = p_room AND retired_at IS NULL AND controller_kind = 'human' AND account_id IS NULL
  ORDER BY seat_index
  LIMIT 1
  FOR NO KEY UPDATE;

  IF slot_id IS NULL THEN
    SELECT candidate INTO chosen
    FROM generate_series(0, profile.seat_capacity - 1) candidate
    WHERE NOT EXISTS (
      SELECT 1 FROM app.room_slot
      WHERE room_id = p_room AND retired_at IS NULL AND seat_index = candidate
    )
    ORDER BY candidate
    LIMIT 1;

    IF chosen IS NOT NULL THEN
      INSERT INTO app.room_slot(room_id, sponsor_id, seat_index, controller_kind, ready)
      VALUES (p_room, p_actor, chosen, 'ai', false)
      RETURNING id INTO slot_id;
    ELSIF lobby.host_id = p_actor THEN
      -- All seats are occupied: allow the casual room host to step into spectator
      -- mode by converting their own seated human slot into an AI seat.
      SELECT id INTO slot_id
      FROM app.room_slot
      WHERE room_id = p_room
        AND retired_at IS NULL
        AND controller_kind = 'human'
        AND account_id = p_actor
      ORDER BY seat_index
      LIMIT 1
      FOR NO KEY UPDATE;
      IF slot_id IS NULL THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('capacity', 'full'));
      END IF;
      UPDATE app.room_slot
      SET controller_kind = 'ai',
          account_id = NULL,
          sponsor_id = p_actor,
          deck_revision_id = NULL,
          ready = false
      WHERE id = slot_id;
    ELSE
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('capacity', 'full'));
    END IF;
  ELSE
    UPDATE app.room_slot
    SET controller_kind = 'ai',
        sponsor_id = p_actor,
        deck_revision_id = NULL,
        ready = false
    WHERE id = slot_id;
  END IF;

  -- Existing configuration triggers rotate identity and invalidate any AI Ready.
  UPDATE app.room_slot
  SET ready = false
  WHERE room_id = p_room AND retired_at IS NULL AND controller_kind = 'human';
  UPDATE app.room
  SET state = 'lobby', countdown_at = NULL, revision = revision + 1
  WHERE id = p_room
  RETURNING * INTO lobby;

  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', slot_id, 'revision', lobby.revision::text)
  );
END $$;

-- Allow the host/sponsor of a non-competitive all-AI match (zero human seats)
-- to spectate live with zero delay, while keeping the anti-snipe participant
-- block intact for every match with at least one human player.
CREATE OR REPLACE FUNCTION app.read_spectator_stream_window(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  pol app.match_spectator_policy;
  is_organizer boolean := false;
  tournament_allows_zero_delay boolean := false;
  is_all_ai_host boolean := false;
  effective_delay integer;
  visible_through timestamptz;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT EXISTS (
    SELECT 1 FROM app.match m
    WHERE m.id = p_match
      AND NOT m.competitive
      AND m.host_id = actor
      AND EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind = 'ai'
      )
      AND NOT EXISTS (
        SELECT 1 FROM app.match_seat ms
        WHERE ms.match_id = m.id AND ms.controller_kind = 'human'
      )
  ) INTO is_all_ai_host;

  IF is_all_ai_host THEN
    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'matchId', p_match,
        'delaySeconds', 0,
        'visibleThroughAt', to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
        'revealHandsAfterDelay', true,
        'broadcastOverlayEnabled', true,
        'isOrganizer', true
      )
    );
  END IF;

  -- Block active match participants (including playing organizers or AI sponsors
  -- in matches with human players) from spectating their own live match.
  IF EXISTS (
    SELECT 1 FROM app.match m
    JOIN app.match_seat ms ON ms.match_id = m.id
    WHERE m.id = p_match
      AND m.state NOT IN ('completed', 'no_contest')
      AND actor IN (ms.account_id, ms.sponsor_id)
  ) THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'active match participants cannot spectate their own live match')
    );
  END IF;

  SELECT * INTO pol FROM app.match_spectator_policy WHERE match_id = p_match;
  IF NOT FOUND THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'spectating is disabled for this match')
    );
  END IF;

  SELECT
    true,
    coalesce(st.organizer_zero_delay, false) AND NOT EXISTS (
      SELECT 1 FROM app.swiss_registration sr
      WHERE sr.tournament_id = st.id AND sr.account_id = actor AND NOT sr.dropped
    )
  INTO is_organizer, tournament_allows_zero_delay
  FROM app.swiss_pairing sp
  JOIN app.swiss_tournament st ON st.id = sp.tournament_id
  WHERE sp.match_id = p_match AND st.created_by = actor
  LIMIT 1;
  is_organizer := coalesce(is_organizer, false);
  tournament_allows_zero_delay := coalesce(tournament_allows_zero_delay, false);

  IF NOT pol.allow_spectators AND NOT is_organizer THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('spectator', 'spectating is disabled for this match')
    );
  END IF;

  effective_delay := CASE
    WHEN pol.organizer_zero_delay AND tournament_allows_zero_delay AND is_organizer THEN 0
    ELSE greatest(pol.delay_seconds, 180)
  END;
  visible_through := clock_timestamp() - make_interval(secs => effective_delay);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'matchId', p_match,
      'delaySeconds', effective_delay,
      'visibleThroughAt', to_char(visible_through AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'revealHandsAfterDelay', pol.reveal_hands_after_delay,
      'broadcastOverlayEnabled', pol.broadcast_overlay_enabled,
      'isOrganizer', is_organizer
    )
  );
END $$;

COMMIT;
