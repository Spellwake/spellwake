-- Seed `archenemy` (1v3) and `free_for_all` (3-6p FFA) table profiles matching
-- `crates/engine/src/variants.rs`, add `conspiracy_enabled` and mixed-pack
-- metadata (`pack_mix`, `pack_mix_label`) to `app.event`, expose them from
-- `app.read_tables_directory`, and provide `app.set_event_variant_options`.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Seed `archenemy` (1v3 + Scheme deck) and `free_for_all` (3-6p FFA)
-- ---------------------------------------------------------------------------
INSERT INTO app.table_profile_revision (
  key, revision_ref, rules_ref, entry_unit, sides_per_match,
  min_seats_per_match, max_seats_per_match, is_asymmetric_roles,
  allows_multi_round, requires_scheme_pool, supports_planechase,
  supports_roi, engine_supported
) VALUES
  ('archenemy',    'v1', 'rules:archenemy-v1',    'asymmetric', 2,    4, 4, true,  false, true,  true, false, true),
  ('free_for_all', 'v1', 'rules:free-for-all-v1', 'solo',       NULL, 3, 6, false, true,  false, true, true,  true)
ON CONFLICT (key, revision_ref) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 2. Add `conspiracy_enabled`, `pack_mix`, and `pack_mix_label` to `app.event`
-- ---------------------------------------------------------------------------
ALTER TABLE app.event
  ADD COLUMN IF NOT EXISTS conspiracy_enabled boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS pack_mix jsonb NOT NULL DEFAULT '[]'::jsonb,
  ADD COLUMN IF NOT EXISTS pack_mix_label text;

ALTER TABLE app.event
  DROP CONSTRAINT IF EXISTS event_pack_mix_is_array;
ALTER TABLE app.event
  ADD CONSTRAINT event_pack_mix_is_array CHECK (jsonb_typeof(pack_mix) = 'array');

-- ---------------------------------------------------------------------------
-- 3. Host-only lobby RPC to persist Conspiracy & mixed-pack metadata
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.set_event_variant_options(
  p_event_id uuid,
  p_conspiracy_enabled boolean DEFAULT false,
  p_pack_mix jsonb DEFAULT '[]'::jsonb,
  p_pack_mix_label text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  v_label text := NULLIF(btrim(coalesce(p_pack_mix_label, '')), '');
  v_mix jsonb := coalesce(p_pack_mix, '[]'::jsonb);
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF jsonb_typeof(v_mix) <> 'array' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packMix', 'invalid'));
  END IF;

  IF v_label IS NOT NULL AND length(v_label) > 120 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('packMixLabel', 'too_long'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'not found'));
  END IF;

  IF ev.host_account_id IS DISTINCT FROM actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'forbidden'));
  END IF;

  IF ev.state <> 'lobby' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'not_in_lobby'));
  END IF;

  UPDATE app.event
  SET conspiracy_enabled = coalesce(p_conspiracy_enabled, false),
      pack_mix = v_mix,
      pack_mix_label = v_label
  WHERE id = p_event_id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('eventId', p_event_id));
END;
$$;

REVOKE ALL ON FUNCTION app.set_event_variant_options(uuid, boolean, jsonb, text)
  FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.set_event_variant_options(uuid, boolean, jsonb, text)
  TO authenticated;

-- ---------------------------------------------------------------------------
-- 4. Surface `conspiracy_enabled`, `pack_mix_label`, and `set_name` in directory
-- ---------------------------------------------------------------------------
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
                ELSE coalesce(p_acc.username, 'Player')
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

COMMIT;
