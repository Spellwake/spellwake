BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Each player has at most one seat per event. Resolve authority once even
-- when the host lends many decks. A dropped borrower loses access.
CREATE OR REPLACE FUNCTION app.read_event_lent_decks_for_event(p_event_id uuid)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id();
BEGIN
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('items',coalesce((
    SELECT jsonb_agg(jsonb_build_object('id',l.id,'participant_id',l.participant_id,
      'deck_id',l.deck_id,'deck_revision_id',l.deck_revision_id,
      'deck',jsonb_build_object('name',coalesce(d.name,''))) ORDER BY l.id)
    FROM app.event e
    JOIN app.event_lent_deck l ON l.event_id=e.id
    LEFT JOIN app.deck d ON d.id=l.deck_id
    LEFT JOIN app.event_participant me ON me.event_id=e.id AND me.account_id=actor AND NOT me.dropped
    WHERE e.id=p_event_id AND actor IS NOT NULL AND (e.host_account_id=actor OR me.id=l.participant_id)
  ),'[]'::jsonb)));
END $$;

CREATE OR REPLACE FUNCTION app.read_event_participant_handles(p_event_id uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  ev app.event;
  v_is_blind boolean;
  v_map jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  IF NOT (
    ev.visibility = 'open'
    OR ev.host_account_id IS NOT DISTINCT FROM actor
    OR EXISTS (SELECT FROM app.event_participant me WHERE me.event_id=ev.id AND me.account_id=actor)
    OR (
      ev.visibility = 'friends_only'
      AND ev.host_account_id IS NOT NULL
      AND EXISTS (
        SELECT 1
        FROM app.friendship f
        WHERE f.account_low_id = least(actor, ev.host_account_id)
          AND f.account_high_id = greatest(actor, ev.host_account_id)
          AND f.state = 'accepted'
      )
    )
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;


  v_is_blind := ev.play_mode='collection' AND ev.card_source IN ('booster_draft','cube_draft')
    AND (ev.origin<>'player' OR ev.visibility='open') AND ev.state IN ('scheduled','lobby','drafting','canceled');

  SELECT coalesce(jsonb_object_agg(
    ep.id::text,
    jsonb_build_object(
      'username', CASE
        WHEN ep.controller_kind = 'ai' THEN
          CASE WHEN ep.ai_tier = 'advanced' THEN 'Advanced Bot' ELSE 'Bot' END
        WHEN v_is_blind AND ep.account_id IS DISTINCT FROM actor THEN 'Seated Player'
        ELSE a.username
      END,
      'is_self', (ep.account_id = actor)
    )
  ), '{}'::jsonb)
  INTO v_map
  FROM app.event_participant ep
  LEFT JOIN app.account a ON a.id = ep.account_id
  WHERE ep.event_id = ev.id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'phantom', CASE WHEN ev.state IN ('drafting','deckbuilding') AND (ev.origin='system_scheduled' OR (ev.origin='player' AND ev.card_source IN ('booster_draft','sealed_deck','cube_draft')))
        THEN app.phantom_seat_view(ev.id) END,
      'limitedDeck', CASE WHEN ev.state IN ('running','completed') AND ev.card_source<>'constructed'
      THEN app.tournament_limited_deck(ev) END,

      'card_pool_revision_id', ev.card_pool_revision_id,
      'card_pool_name', (SELECT name FROM app.card_pool_revision WHERE id=ev.card_pool_revision_id),
      'hostUsername', (SELECT a.username FROM app.account a WHERE a.id = ev.host_account_id),

      'occupiedSeats', CASE WHEN v_is_blind THEN (
        SELECT jsonb_agg(ep.seat_index ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
      ) END,
      'allReady', CASE WHEN v_is_blind AND ev.state = 'lobby' AND ev.host_account_id = actor THEN NOT EXISTS (
        SELECT FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.controller_kind = 'human' AND NOT ep.is_ready
      ) END,
      'sponsoredBots', CASE WHEN v_is_blind AND ev.state = 'lobby' AND ev.host_account_id = actor THEN (
        SELECT jsonb_agg(jsonb_build_object('id',ep.id,'seat_index',ep.seat_index,
          'controller_kind','ai','ai_tier',ep.ai_tier) ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.controller_kind = 'ai' AND ep.sponsor_account_id = actor
      ) END,
      'ownPodSeats', CASE WHEN v_is_blind AND ev.state = 'drafting' THEN (
        SELECT jsonb_agg(ep.seat_index ORDER BY ep.seat_index)
        FROM app.event_participant ep WHERE ep.event_id = ev.id AND NOT ep.dropped
          AND ep.pod_index = (SELECT mine.pod_index FROM app.event_participant mine
            WHERE mine.event_id = ev.id AND mine.account_id = actor AND NOT mine.dropped)
      ) END,
      'botsOnline', app.event_bots_online(), 'participants', v_map
    )
  );
END;
$function$;

-- Validate visibility, roster, handles and loan access on every detail poll.
-- Detail fills fetch both enrichments from the same snapshot as this marker.
CREATE FUNCTION app.read_my_event_projection(p_event_id uuid,p_fill boolean)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid := (authority->'data'->>'accountId')::uuid;
  marker jsonb;
  offers boolean;
  handles jsonb;
  lent jsonb := '[]';
BEGIN
  IF authority->>'status'<>'success' THEN RETURN authority; END IF;
  SELECT e.play_mode='open' AND e.card_source='constructed',
    jsonb_build_array(e.xmin::text,h.xmin::text,hp.xmin::text,app.event_bots_online(),
      (SELECT jsonb_agg(jsonb_build_array(ep.id,ep.xmin::text,a.xmin::text,p.xmin::text) ORDER BY ep.id)
       FROM app.event_participant ep LEFT JOIN app.account a ON a.id=ep.account_id
       LEFT JOIN app.profile p ON p.account_id=ep.account_id WHERE ep.event_id=e.id),
      (SELECT jsonb_agg(jsonb_build_array(l.id,l.xmin::text,d.xmin::text) ORDER BY l.id)
       FROM app.event_lent_deck l LEFT JOIN app.deck d ON d.id=l.deck_id
       WHERE l.event_id=e.id AND (e.host_account_id=actor OR (me.id=l.participant_id AND NOT me.dropped))))
    INTO offers,marker
  FROM app.event e
  LEFT JOIN app.account h ON h.id=e.host_account_id
  LEFT JOIN app.profile hp ON hp.account_id=e.host_account_id
  LEFT JOIN app.event_participant me ON me.event_id=e.id AND me.account_id=actor
  WHERE e.id=p_event_id AND actor IS NOT NULL AND
    (e.visibility='open' OR e.host_account_id=actor OR me.id IS NOT NULL OR
     (e.visibility='friends_only' AND e.host_account_id IS NOT NULL AND EXISTS (
       SELECT FROM app.friendship WHERE account_low_id=least(actor,e.host_account_id)
       AND account_high_id=greatest(actor,e.host_account_id) AND state='accepted')));
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','unavailable'));
  END IF;
  IF p_fill THEN
    handles := app.read_event_participant_handles(p_event_id);
    IF handles->>'status'<>'success' THEN RETURN handles; END IF;
    IF offers THEN
      lent := app.read_event_lent_decks_for_event(p_event_id)->'data'->'items';
    END IF;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','shared',false,
    'version',encode(sha256(convert_to(marker::text,'UTF8')),'hex'),
    'projection',CASE WHEN p_fill THEN jsonb_build_object('handles',handles->'data','lent',lent) END));
END $$;
REVOKE ALL ON FUNCTION app.read_my_event_projection(uuid,boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_event_projection(uuid,boolean) TO authenticated;
COMMIT;
