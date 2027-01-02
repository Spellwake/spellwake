BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- The newest public page plus every viewer-specific candidate is sufficient:
-- only a host or participant can move ahead of the public creation order.
-- Keep dropped seats for visibility, but never for member priority.
CREATE FUNCTION app.directory_page(actor uuid, mode_filter text, state_filter text, page_size integer)
RETURNS TABLE(event_id uuid, priority boolean, created timestamptz, blind boolean,
              friend_present boolean, personal boolean, stamp text)
LANGUAGE plpgsql STABLE ROWS 50 SET search_path = '' SET jit TO off AS $$
BEGIN
  RETURN QUERY
  WITH friends AS MATERIALIZED (
    SELECT CASE WHEN account_low_id=actor THEN account_high_id ELSE account_low_id END AS id
    FROM app.friendship WHERE (account_low_id=actor OR account_high_id=actor) AND state='accepted'
  ), candidates AS (
    (SELECT id FROM app.event pub WHERE state=state_filter AND visibility='open'
       AND (host_account_id IS NOT NULL OR NOT EXISTS (
         SELECT FROM app.event_participant mine
         WHERE mine.event_id=pub.id AND mine.account_id=actor AND NOT mine.dropped))
       AND (mode_filter IS NULL OR play_mode=mode_filter)
       AND (state<>'lobby' OR lobby_expires_at IS NULL OR lobby_expires_at>statement_timestamp())
     ORDER BY (host_account_id IS NULL) DESC,created_at DESC,id LIMIT page_size)
    UNION
    SELECT id FROM app.event WHERE host_account_id=actor AND state=state_filter
    UNION
    SELECT ep.event_id FROM app.event_participant ep JOIN app.event joined ON joined.id=ep.event_id
      WHERE ep.account_id=actor AND joined.state=state_filter
    UNION
    SELECT e.id FROM friends f JOIN app.event e ON e.host_account_id=f.id
      WHERE e.state=state_filter AND e.visibility='friends_only'
  ), page AS MATERIALIZED (
    SELECT e.id,e.created_at,e.host_account_id,e.visibility,e.xmin::text||':'||coalesce(me.xmin::text,'') AS stamp,
      (e.host_account_id=actor OR coalesce(NOT me.dropped,false)) AS priority,
      me.id IS NOT NULL AS seated,
      (e.play_mode='collection' AND e.card_source IN ('booster_draft','cube_draft')
        AND (e.origin<>'player' OR e.visibility='open')
        AND e.state IN ('scheduled','lobby','drafting','canceled')) AS blind
    FROM candidates c JOIN app.event e ON e.id=c.id
    LEFT JOIN app.event_participant me ON me.event_id=e.id AND me.account_id=actor
    WHERE e.state=state_filter AND (mode_filter IS NULL OR e.play_mode=mode_filter)
      AND (e.state<>'lobby' OR e.lobby_expires_at IS NULL OR e.lobby_expires_at>statement_timestamp())
    ORDER BY priority DESC,e.created_at DESC,e.id LIMIT page_size
  )
  SELECT p.id,p.priority,p.created_at,p.blind,
    NOT p.blind AND (EXISTS (SELECT FROM friends f WHERE f.id=p.host_account_id)
      OR EXISTS (SELECT FROM app.event_participant ep JOIN friends f ON f.id=ep.account_id
                 WHERE ep.event_id=p.id AND NOT ep.dropped)) AS friend_present,
    p.visibility<>'open' OR p.host_account_id IS NOT DISTINCT FROM actor OR p.seated,
    p.stamp
  FROM page p;
END $$;
REVOKE ALL ON FUNCTION app.directory_page(uuid,text,text,integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_tables_directory(p_play_mode text DEFAULT NULL::text, p_state text DEFAULT NULL::text, p_limit integer DEFAULT 50)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET jit TO off
AS $function$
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

  SELECT coalesce(jsonb_agg(row_json ORDER BY sort_member DESC, sort_created DESC, sort_id), '[]'::jsonb)
  INTO v_rows
  FROM (
    SELECT
      page.priority AS sort_member, e.id AS sort_id,
      e.created_at AS sort_created,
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
        'commander_bracket', e.commander_bracket) || jsonb_build_object('card_pool_revision_id', e.card_pool_revision_id, 'card_pool_name', (SELECT cp.name FROM app.card_pool_revision cp WHERE cp.id=e.card_pool_revision_id),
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
        'prize_slot_count', (
          SELECT count(*)::integer
          FROM app.event_prize_slot ps_cnt
          WHERE ps_cnt.event_id = e.id
            AND ps_cnt.disposition = 'pending'
        ),
        'filled_seats', (
          SELECT count(*)::integer
          FROM app.event_participant ep_cnt
          WHERE ep_cnt.event_id = e.id AND NOT ep_cnt.dropped
        ),
        'is_host', (e.host_account_id = actor),
        'is_member', (
          e.host_account_id = actor AND e.host_is_spectator
          OR EXISTS (
            SELECT 1 FROM app.event_participant ep_me
            WHERE ep_me.event_id = e.id
              AND ep_me.account_id = actor
              AND ep_me.active_commitment
              AND NOT ep_me.dropped
          )
        ),
        'has_friend_in_lobby', page.friend_present,
        'participants_preview', (
          SELECT coalesce(jsonb_agg(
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
          ), '[]'::jsonb)
          FROM app.event_participant ep
          LEFT JOIN app.account p_acc ON p_acc.id = ep.account_id
          WHERE ep.event_id = e.id AND NOT ep.dropped
        )
      ) AS row_json
    FROM app.directory_page(actor,p_play_mode,coalesce(p_state,'lobby'),v_limit) page
    JOIN app.event e ON e.id=page.event_id
    LEFT JOIN app.account host_acc ON host_acc.id = e.host_account_id
    LEFT JOIN app.table_profile_revision tpr ON tpr.id = e.table_profile_revision_id
    LEFT JOIN app.sealed_product sp ON sp.id = e.required_sealed_product_id
    LEFT JOIN app.card_set cs ON cs.id = sp.set_id
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('events', v_rows));
END;
$function$;

-- Only pages without any viewer-dependent fields can share a fill. Recheck
-- the ordered page in the same snapshot as the body, including expiry and
-- visibility. Never expose raw transaction identifiers to callers.
CREATE FUNCTION app.read_my_directory_projection(p_play_mode text,p_state text,p_limit integer,p_fill boolean)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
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
  -- Only inspect seats and prizes for the bounded visible page. Blind
  -- identities never contribute a handle, including to the opaque version.
  SELECT NOT coalesce(bool_or(page.personal OR page.friend_present),false),
    encode(sha256(convert_to(coalesce(jsonb_agg(jsonb_build_array(
      page.event_id,page.stamp,page.friend_present,page.personal,host.username,
      (SELECT jsonb_agg(jsonb_build_array(ep.id,ep.xmin::text,
         CASE WHEN NOT page.blind OR ep.account_id=actor THEN a.username END) ORDER BY ep.seat_index)
       FROM app.event_participant ep LEFT JOIN app.account a ON a.id=ep.account_id
       WHERE ep.event_id=page.event_id AND NOT ep.dropped),
      (SELECT count(*) FROM app.event_prize_slot prize
       WHERE prize.event_id=page.event_id AND prize.disposition='pending')
    ) ORDER BY page.priority DESC,page.created DESC,page.event_id),'[]')::text,'UTF8')),'hex')
    INTO shared,version
    FROM app.directory_page(actor,p_play_mode,coalesce(p_state,'lobby'),p_limit) page
    JOIN app.event e ON e.id=page.event_id
    LEFT JOIN app.account host ON host.id=e.host_account_id;
  IF p_fill THEN
    result := app.read_tables_directory(p_play_mode,p_state,p_limit);
    IF result->>'status'<>'success' THEN RETURN result; END IF;
  END IF;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'session',authority->'data','version',version,'shared',shared,'projection',result->'data'));
END $$;
REVOKE ALL ON FUNCTION app.read_my_directory_projection(text,text,integer,boolean)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_directory_projection(text,text,integer,boolean) TO authenticated;
COMMIT;
