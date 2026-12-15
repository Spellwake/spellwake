BEGIN;

-- The pack-mix overload replaced the six-argument RPC. Restore player-table
-- admission and automatic team selection inside the same event row lock.
DO $migration$
DECLARE
  source text := pg_get_functiondef('app.join_event_lobby(uuid,text,uuid,smallint,uuid,text,jsonb)'::regprocedure);
  access_marker text := '-- Enforce event visibility access control.';
  team_marker text := 'IF clean_team IS NULL AND ev.origin = ''system_scheduled'' THEN';
BEGIN
  IF position(access_marker in source)=0 OR position(team_marker in source)=0
    OR position('app.event_friend_invite' in source)<>0 THEN
    RAISE EXCEPTION 'Unexpected join_event_lobby definition';
  END IF;
  source := replace(source,access_marker,$access$
  IF ev.origin='player' THEN
    IF ev.countdown_ends_at IS NOT NULL OR EXISTS (
      SELECT FROM app.block WHERE (blocker_id=actor AND blocked_id=ev.host_account_id)
        OR (blocker_id=ev.host_account_id AND blocked_id=actor)
    ) THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Table unavailable.'));
    END IF;
    IF ev.visibility='invite_only' AND EXISTS (
      SELECT FROM app.event_friend_invite i
      JOIN app.friendship f ON f.account_low_id=least(actor,ev.host_account_id)
        AND f.account_high_id=greatest(actor,ev.host_account_id) AND f.state='accepted'
      WHERE i.event_id=ev.id AND i.recipient_id=actor
    ) THEN
      p_invite_code := ev.invite_code;
    END IF;
    IF p_deck_revision_id IS NOT NULL AND (ev.card_source<>'constructed' OR NOT EXISTS (
      SELECT FROM app.deck d JOIN app.deck_revision r ON r.deck_id=d.id
      WHERE r.id=p_deck_revision_id AND d.account_id=actor AND r.sealed_at IS NOT NULL
        AND d.mode=ev.play_mode AND (ev.format_id IS NULL OR d.format_id=ev.format_id)
    )) THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','Choose an eligible deck.'));
    END IF;
  END IF;
  $access$ || access_marker);
  -- Invites do not prescribe a team. Use the same team keys as the lobby and
  -- assign the first open team, respecting explicit choices and scheduled play.
  EXECUTE replace(source,team_marker,$teams$
    IF clean_team IS NULL AND ev.origin='player' THEN
      SELECT 'team_' || chr(97+n) INTO clean_team
      FROM generate_series(0,ceil(ev.target_seats::numeric/team_cap)::int-1) AS n
      WHERE (SELECT count(*) FROM app.event_participant ep
        WHERE ep.event_id=ev.id AND ep.team_ref='team_' || chr(97+n)) < team_cap
      ORDER BY n LIMIT 1;
    END IF;
    $teams$ || team_marker);
END $migration$;

COMMIT;
