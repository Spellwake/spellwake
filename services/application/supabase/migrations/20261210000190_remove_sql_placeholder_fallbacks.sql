-- Remove fabricated placeholder strings ('Player', 'Sealed product') from
-- SQL RPCs so clients receive honest NULLs when joined rows are absent.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_event_participant_handles(p_event_id uuid)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = '' AS $$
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
    OR ev.host_account_id = actor
    OR app.is_event_participant(ev.id)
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

  v_is_blind := app.is_blind_event_draft(ev.id);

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
      'hostUsername', (SELECT a.username FROM app.account a WHERE a.id = ev.host_account_id),
      'participants', v_map
    )
  );
END;
$$;

REVOKE ALL ON FUNCTION app.read_event_participant_handles(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_event_participant_handles(uuid) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_tables_directory(
  p_play_mode text DEFAULT NULL,
  p_state text DEFAULT NULL,
  p_limit integer DEFAULT 50
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY DEFINER
SET search_path = '' AS $$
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

  SELECT coalesce(jsonb_agg(row_json ORDER BY sort_member DESC, sort_created DESC), '[]'::jsonb)
  INTO v_rows
  FROM (
    SELECT
      (e.host_account_id = actor OR EXISTS (
        SELECT 1 FROM app.event_participant ep_me
        WHERE ep_me.event_id = e.id AND ep_me.account_id = actor AND NOT ep_me.dropped
      )) AS sort_member,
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
        'commander_bracket', e.commander_bracket,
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
        'has_friend_in_lobby', (
          NOT app.is_blind_event_draft(e.id)
          AND (
            EXISTS (
              SELECT 1
              FROM app.event_participant ep_f
              JOIN app.friendship f
                ON f.account_low_id = least(actor, ep_f.account_id)
               AND f.account_high_id = greatest(actor, ep_f.account_id)
               AND f.state = 'accepted'
              WHERE ep_f.event_id = e.id
                AND NOT ep_f.dropped
                AND ep_f.account_id IS NOT NULL
                AND ep_f.account_id <> actor
            )
            OR (
              e.host_account_id IS NOT NULL
              AND e.host_account_id <> actor
              AND EXISTS (
                SELECT 1
                FROM app.friendship f
                WHERE f.account_low_id = least(actor, e.host_account_id)
                  AND f.account_high_id = greatest(actor, e.host_account_id)
                  AND f.state = 'accepted'
              )
            )
          )
        ),
        'participants_preview', (
          SELECT coalesce(jsonb_agg(
            jsonb_build_object(
              'id', ep.id,
              'seat_index', ep.seat_index,
              'controller_kind', ep.controller_kind,
              'ai_tier', ep.ai_tier,
              'team_ref', ep.team_ref,
              'account_id', CASE
                WHEN app.is_blind_event_draft(e.id) AND ep.account_id IS DISTINCT FROM actor THEN NULL
                ELSE ep.account_id
              END,
              'username', CASE
                WHEN ep.controller_kind = 'ai' THEN
                  CASE WHEN ep.ai_tier = 'advanced' THEN 'Advanced Bot' ELSE 'Bot' END
                WHEN app.is_blind_event_draft(e.id) AND ep.account_id IS DISTINCT FROM actor THEN 'Seated Player'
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
    FROM app.event e
    LEFT JOIN app.account host_acc ON host_acc.id = e.host_account_id
    LEFT JOIN app.table_profile_revision tpr ON tpr.id = e.table_profile_revision_id
    LEFT JOIN app.sealed_product sp ON sp.id = e.required_sealed_product_id
    LEFT JOIN app.card_set cs ON cs.id = sp.set_id
    WHERE (p_play_mode IS NULL OR e.play_mode = p_play_mode)
      AND (
        (p_state IS NOT NULL AND e.state = p_state)
        OR (p_state IS NULL AND e.state IN ('scheduled', 'lobby', 'drafting', 'deckbuilding', 'running'))
      )
      AND NOT (
        e.state = 'lobby'
        AND e.lobby_expires_at IS NOT NULL
        AND e.lobby_expires_at <= clock_timestamp()
      )
      AND (
        e.visibility = 'open'
        OR e.host_account_id = actor
        OR app.is_event_participant(e.id)
        OR (
          e.visibility = 'friends_only'
          AND e.host_account_id IS NOT NULL
          AND EXISTS (
            SELECT 1
            FROM app.friendship f
            WHERE f.account_low_id = least(actor, e.host_account_id)
              AND f.account_high_id = greatest(actor, e.host_account_id)
              AND f.state = 'accepted'
          )
        )
      )
    ORDER BY sort_member DESC, e.created_at DESC
    LIMIT v_limit
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('events', v_rows));
END;
$$;

REVOKE ALL ON FUNCTION app.read_tables_directory(text, text, integer)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.read_tables_directory(text, text, integer)
  TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_inventory_page(p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path = '' AS $$
DECLARE
  result jsonb;
  actor uuid;
  session_state jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('limit', 'must_be_between_1_and_100'));
  END IF;
  actor := app.current_account_id();
  IF actor IS NULL THEN
    session_state := app.read_current_session();
    IF session_state->>'status' = 'fail' THEN RETURN session_state; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(page.entry ORDER BY page.id), '[]') INTO result
  FROM (
    SELECT
      i.id,
      jsonb_build_object(
        'id', i.id,
        'assetId', d.id,
        'revision', i.revision::text,
        'owned', a.owned::text,
        'held', a.held::text,
        'available', a.available::text,
        'asset', CASE d.kind
          WHEN 'coin' THEN jsonb_build_object('kind', 'coin', 'currencyKey', d.currency_key)
          WHEN 'card' THEN jsonb_build_object('kind', 'card', 'printingId', d.printing_id)
          WHEN 'pack' THEN jsonb_build_object('kind', 'pack', 'recipeId', d.recipe_id)
          WHEN 'sealed_product' THEN jsonb_build_object(
            'kind', 'sealed_product',
            'sealedProductId', d.sealed_product_id,
            'title', sp.title,
            'setCode', sp.set_code,
            'productLine', sp.product_line,
            'physicalModelKind', sp.physical_model_kind
          )
        END
      ) AS entry
    FROM app.inventory_asset i
    JOIN app.asset_owner o ON o.id = i.owner_id
    JOIN app.asset_definition d ON d.id = i.asset_definition_id
    JOIN app.asset_availability a ON a.id = i.id
    LEFT JOIN app.sealed_product sp ON sp.id = d.sealed_product_id
    WHERE o.account_id = actor
      AND i.owned_quantity > 0
      AND (p_after IS NULL OR i.id > p_after)
    ORDER BY i.id
    LIMIT p_limit
  ) page;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', result,
      'nextCursor', CASE WHEN jsonb_array_length(result) = p_limit THEN result->-1->>'id' ELSE NULL END
    )
  );
END $$;

COMMIT;
