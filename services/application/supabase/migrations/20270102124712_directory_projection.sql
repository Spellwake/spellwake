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
  result jsonb;
BEGIN
  IF authority->>'status'<>'success' THEN RETURN authority; END IF;
  IF actor IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
     OR p_play_mode NOT IN ('open','collection') OR p_state NOT IN ('scheduled','lobby','drafting','deckbuilding','running','completed') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('query','invalid'));
  END IF;
  -- Keep version and body on one visible page. A validation-only read
  -- skips preview construction. Blind peers never contribute a username.
  WITH page AS MATERIALIZED (
    SELECT * FROM app.directory_page(actor,p_play_mode,coalesce(p_state,'lobby'),p_limit)
  ), seats AS (
    SELECT page.event_id, count(*) AS filled,
      bool_or(ep.account_id = actor AND ep.active_commitment) AS member,
      jsonb_agg(jsonb_build_array(ep.id,ep.xmin::text,
        CASE WHEN NOT page.blind OR ep.account_id=actor THEN p_acc.username END)
        ORDER BY ep.seat_index) AS stamp,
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
  SELECT NOT coalesce(bool_or(page.personal OR page.friend_present),false),
    encode(sha256(convert_to(coalesce(jsonb_agg(jsonb_build_array(
      page.event_id,page.stamp,page.friend_present,page.personal,host_acc.username,
      seats.stamp,coalesce(prizes.pending,0)
    ) ORDER BY page.priority DESC,page.created DESC,page.event_id),'[]')::text,'UTF8')),'hex'),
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

CREATE OR REPLACE FUNCTION app.read_tables_directory(p_play_mode text DEFAULT NULL::text, p_state text DEFAULT NULL::text, p_limit integer DEFAULT 50)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
 SET jit TO 'off'
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  v_limit integer := greatest(1, least(coalesce(p_limit, 50), 100));
  v_rows jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_play_mode IS NOT NULL AND p_play_mode NOT IN ('open', 'collection') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('playMode', 'invalid'));
  END IF;

  IF p_state IS NOT NULL AND p_state NOT IN ('scheduled', 'lobby', 'drafting', 'deckbuilding', 'running', 'completed') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('state', 'invalid'));
  END IF;

  v_rows := app.read_my_directory_projection(p_play_mode,p_state,v_limit,true);
  IF v_rows->>'status' <> 'success' THEN RETURN v_rows; END IF;
  RETURN jsonb_build_object('status','success','data',v_rows->'data'->'projection');
END $$;

COMMIT;
