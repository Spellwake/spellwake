BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE FUNCTION app.read_my_directory_projection(p_play_mode text, p_state text, p_limit integer, p_fill boolean)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
 SET jit = 'off'
AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid := (authority->'data'->>'accountId')::uuid;
  shared boolean;
  version text;
  open_only boolean;
  result jsonb;
BEGIN
  IF authority->>'status'<>'success' THEN RETURN authority; END IF;
  IF actor IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
     OR p_play_mode NOT IN ('open','collection') OR p_state NOT IN ('scheduled','lobby','drafting','deckbuilding','running','completed') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));
  END IF;
  -- A viewer without a matching hosted table, seat or accepted friend sees
  -- exactly the open page. Validate visibility, ordering, roster and prizes
  -- without constructing a personalized candidate union or any preview JSON.
  open_only := NOT EXISTS (SELECT FROM app.friendship WHERE state='accepted'
                 AND (account_low_id=actor OR account_high_id=actor))
     AND NOT EXISTS (SELECT FROM app.event WHERE host_account_id=actor
                     AND state=coalesce(p_state,'lobby'))
     AND NOT EXISTS (SELECT FROM app.event_participant ep JOIN app.event e ON e.id=ep.event_id
                     WHERE ep.account_id=actor AND e.state=coalesce(p_state,'lobby'));

  WITH page AS MATERIALIZED (
    (SELECT e.id AS event_id,e.host_account_id IS NULL AS priority,e.created_at AS created,
       e.play_mode='collection' AND e.card_source IN ('booster_draft','cube_draft')
         AND e.state IN ('scheduled','lobby','drafting','canceled') AS blind,
       false AS friend_present,false AS personal,e.xmin::text||':' AS stamp
     FROM app.event e
     WHERE open_only AND e.visibility='open' AND e.state=coalesce(p_state,'lobby')
       AND (p_play_mode IS NULL OR e.play_mode=p_play_mode)
       AND (e.state<>'lobby' OR e.lobby_expires_at IS NULL OR e.lobby_expires_at>statement_timestamp())
     ORDER BY (e.host_account_id IS NULL) DESC,e.created_at DESC,e.id LIMIT p_limit)
    UNION ALL
    SELECT * FROM app.directory_page(actor,p_play_mode,coalesce(p_state,'lobby'),p_limit)
    WHERE NOT open_only
  ), seats AS (
    SELECT page.event_id, count(*) AS filled,
      bool_or(ep.account_id = actor AND ep.active_commitment) AS member,
      string_agg(concat_ws(':',ep.id,ep.xmin,
        CASE WHEN NOT page.blind OR ep.account_id=actor THEN p_acc.xmin END),
        ',' ORDER BY ep.id) AS stamp,
      jsonb_agg(
            jsonb_build_object(
              'id', ep.id,
              'seat_index', ep.seat_index,
              'controller_kind', ep.controller_kind,
              'ai_tier', ep.ai_tier,
              'team_ref', ep.team_ref,
              'account_id', CASE
                WHEN page.blind AND ep.account_id IS DISTINCT FROM actor THEN NULL
                ELSE ep.account_id
              END,
              'username', CASE
                WHEN ep.controller_kind = 'ai' THEN
                  CASE WHEN ep.ai_tier = 'advanced' THEN 'Advanced Bot' ELSE 'Bot' END
                WHEN page.blind AND ep.account_id IS DISTINCT FROM actor THEN 'Seated Player'
                ELSE p_acc.username
              END,
              'is_self', (ep.account_id = actor)
            ) ORDER BY ep.seat_index ASC
          ) FILTER (WHERE p_fill) AS preview
    FROM page JOIN app.event_participant ep ON ep.event_id=page.event_id AND NOT ep.dropped
    LEFT JOIN app.account p_acc ON p_acc.id=ep.account_id
    GROUP BY page.event_id
  ), prizes AS (
    SELECT ps.event_id,count(*) AS pending FROM page JOIN app.event_prize_slot ps
      ON ps.event_id=page.event_id AND ps.disposition='pending' GROUP BY ps.event_id
  )
  SELECT NOT coalesce(bool_or(page.personal OR page.friend_present
    OR EXISTS (SELECT FROM app.private_pilot_profile pf WHERE pf.format_id=e.format_id AND pf.hide_format)
    OR EXISTS (SELECT FROM app.format f WHERE f.id=e.format_id AND f.key='cube')),false),
    encode(sha256(convert_to(coalesce(string_agg(concat_ws('/',
      page.event_id,page.stamp,page.friend_present,page.personal,host_acc.xmin,
      seats.stamp,coalesce(prizes.pending,0)
    ),';' ORDER BY page.priority DESC,page.created DESC,page.event_id),''),'UTF8')),'hex'),
    jsonb_agg(
      jsonb_build_object(
        'id', e.id,
        'origin', e.origin,
        'host_account_id', e.host_account_id,
        'host_is_spectator', e.host_is_spectator,
        'host_username', host_acc.username,
        'play_mode', e.play_mode,
        'visibility', e.visibility,
        'title', e.title,
        'flight_label', e.flight_label,
        'card_source', e.card_source,
        'tournament_structure', e.tournament_structure,
        'table_profile_revision_id', e.table_profile_revision_id,
        'table_profile_key', tpr.key,
        'format_id', e.format_id,
        'commander_bracket', e.commander_bracket) || jsonb_build_object('card_pool_revision_id', e.card_pool_revision_id, 'card_pool_name', cp.name,
        'cube_revision_id', e.cube_revision_id,
        'limited_ownership', e.limited_ownership,
        'pack_funding_mode', e.pack_funding_mode,
        'required_sealed_product_id', e.required_sealed_product_id,
        'required_product_qty', e.required_product_qty,
        'set_name', cs.name,
        'pack_mix_label', e.pack_mix_label,
        'conspiracy_enabled', e.conspiracy_enabled,
        'target_seats', e.target_seats,
        'min_seats', e.min_seats,
        'total_rounds', e.total_rounds,
        'current_round', e.current_round,
        'allow_ai_bots', e.allow_ai_bots,
        'allow_custom_cards', e.allow_custom_cards,
        'share_host_decks', e.share_host_decks,
        'planechase_enabled', e.planechase_enabled,
        'range_of_influence', e.range_of_influence,
        'is_two_headed_giant', e.is_two_headed_giant,
        'is_ranked', e.is_ranked,
        'entry_product_unit_coins', e.entry_product_unit_coins,
        'prize_fee_per_player_coins', e.prize_fee_per_player_coins,
        'host_extra_fee_coins', e.host_extra_fee_coins,
        'system_entry_coins', e.system_entry_coins,
        'system_burn_coins', e.system_burn_coins,
        'system_house_bonus_coins', e.system_house_bonus_coins,
        'system_house_bonus_max_players', e.system_house_bonus_max_players,
        'spectator_delay_seconds', e.spectator_delay_seconds,
        'organizer_zero_delay', e.organizer_zero_delay,
        'state', e.state,
        'starts_at', e.starts_at,
        'lobby_expires_at', e.lobby_expires_at,
        'trophy_title', e.trophy_title,
        'created_at', e.created_at,
        'started_at', e.started_at,
        'completed_at', e.completed_at
      ) || jsonb_build_object(
        'prize_slot_count', coalesce(prizes.pending,0),
        'filled_seats', coalesce(seats.filled,0),
        'is_host', e.host_account_id = actor,
        'is_member', (e.host_account_id = actor AND e.host_is_spectator OR coalesce(seats.member,false)),
        'has_friend_in_lobby', page.friend_present,
        'participants_preview', coalesce(seats.preview,'[]')
      ) ORDER BY page.priority DESC,page.created DESC,page.event_id
    ) FILTER (WHERE p_fill)
  INTO shared,version,result
  FROM page JOIN app.event e ON e.id=page.event_id
  LEFT JOIN seats ON seats.event_id=e.id
  LEFT JOIN prizes ON prizes.event_id=e.id
  LEFT JOIN app.account host_acc ON host_acc.id=e.host_account_id
  LEFT JOIN app.table_profile_revision tpr ON p_fill AND tpr.id=e.table_profile_revision_id
  LEFT JOIN app.card_pool_revision cp ON p_fill AND cp.id=e.card_pool_revision_id
  LEFT JOIN app.sealed_product sp ON p_fill AND sp.id=e.required_sealed_product_id
  LEFT JOIN app.card_set cs ON cs.id=sp.set_id;

  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','version',version,'shared',shared,
    'projection',CASE WHEN p_fill THEN jsonb_build_object('events',coalesce(result,'[]')) END));
END $$;

-- Older routers continue to use the viewer scope. Only open, constructed
-- lobbies with no seat (including dropped seats) or host privileges qualify.
CREATE OR REPLACE FUNCTION app.read_my_event_projection(p_event_id uuid,p_fill boolean)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  authority jsonb := app.read_current_session();
  actor uuid := (authority->'data'->>'accountId')::uuid;
  marker jsonb;
  offers boolean;
  public_lobby boolean;
  handles jsonb;
  lent jsonb := '[]';
BEGIN
  IF authority->>'status'<>'success' THEN RETURN authority; END IF;
  SELECT e.play_mode='open' AND e.card_source='constructed',
    e.visibility='open' AND e.state='lobby' AND e.card_source='constructed'
      AND e.host_account_id IS DISTINCT FROM actor AND me.id IS NULL
      AND NOT e.allow_custom_cards AND e.cube_revision_id IS NULL
      AND e.card_pool_revision_id IS NULL
      AND NOT EXISTS (SELECT FROM app.private_pilot_profile pf WHERE pf.format_id=e.format_id AND pf.hide_format)
      AND NOT EXISTS (SELECT FROM app.format f WHERE f.id=e.format_id AND f.key='cube'),
    jsonb_build_array(e.xmin::text,h.xmin::text,hp.xmin::text,app.event_bots_online(),
      (SELECT jsonb_agg(jsonb_build_array(ep.id,ep.xmin::text,a.xmin::text,p.xmin::text) ORDER BY ep.id)
       FROM app.event_participant ep LEFT JOIN app.account a ON a.id=ep.account_id
       LEFT JOIN app.profile p ON p.account_id=ep.account_id WHERE ep.event_id=e.id),
      CASE WHEN e.host_account_id=actor OR (me.id IS NOT NULL AND NOT me.dropped) THEN
      (SELECT jsonb_agg(jsonb_build_array(l.id,l.xmin::text,d.xmin::text) ORDER BY l.id)
       FROM app.event_lent_deck l LEFT JOIN app.deck d ON d.id=l.deck_id
       WHERE l.event_id=e.id AND (e.host_account_id=actor OR (me.id=l.participant_id AND NOT me.dropped))) END)
    INTO offers,public_lobby,marker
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
    IF offers AND NOT public_lobby THEN
      lent := app.read_event_lent_decks_for_event(p_event_id)->'data'->'items';
    END IF;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','shared',false,'publicLobby',public_lobby,
    'version',encode(sha256(convert_to(marker::text,'UTF8')),'hex'),
    'projection',CASE WHEN p_fill THEN jsonb_build_object('handles',handles->'data','lent',lent) END));
END $$;
COMMIT;
