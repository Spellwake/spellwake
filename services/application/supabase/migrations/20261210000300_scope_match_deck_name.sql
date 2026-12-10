BEGIN;

-- Return only the caller's deck name. The source revision remains private.
CREATE FUNCTION app.my_match_deck_name(p_match uuid) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT d.name
  FROM app.match_seat s
  JOIN app.deck_revision r ON r.id = s.source_revision_id
  JOIN app.deck d ON d.id = r.deck_id AND d.account_id = s.account_id
  WHERE s.match_id = p_match AND s.account_id = app.current_account_id()
    AND s.controller_kind = 'human' AND app.can_read_match(p_match)
$$;
REVOKE ALL ON FUNCTION app.my_match_deck_name(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.my_match_deck_name(uuid) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_match_metadata(p_match uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path='' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  metadata jsonb;
  result jsonb;
  own_seat uuid;
  own_deck_name text;
  own_rating jsonb;
  result_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_match IS NULL
     OR p_match = '00000000-0000-0000-0000-000000000000'::uuid
     OR NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  SELECT jsonb_build_object(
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
  )
  INTO metadata
  FROM app.match m
  WHERE m.id = p_match;

  SELECT s.id, app.my_match_deck_name(p_match)
  INTO own_seat, own_deck_name
  FROM app.match_seat s
  WHERE s.match_id = p_match
    AND s.controller_kind = 'human'
    AND s.account_id = actor;

  SELECT
    r.id,
    jsonb_build_object(
      'id', r.id,
      'outcome', r.outcome,
      'committedAt', r.committed_at,
      'rankingFormatId', r.ranking_format_id,
      'rankSequence', r.rank_sequence::text,
      'winnerSeatIds', r.winner_seat_ids,
      'terminalKind', r.terminal_kind
    )
  INTO result_id, result
  FROM app.match_result r
  WHERE r.match_id = p_match;

  IF result_id IS NOT NULL THEN
    SELECT jsonb_build_object(
      'before', c.rating_before::text,
      'delta', c.rating_delta::text,
      'after', c.rating_after::text
    )
    INTO own_rating
    FROM app.competitive_result c
    WHERE c.account_id = actor
      AND c.match_result_id = result_id
      AND c.rating_before IS NOT NULL
      AND c.rating_delta IS NOT NULL
      AND c.rating_after IS NOT NULL
    LIMIT 1;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'match', metadata,
      'ownSeatId', own_seat,
      'result', result,
      'ownDeckName', own_deck_name,
      'ownRating', own_rating
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_match_metadata(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_match_metadata(uuid) TO authenticated;

COMMIT;
