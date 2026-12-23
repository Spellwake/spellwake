-- Only installed by the local debug launcher, never by hosted migrations.
BEGIN;

CREATE OR REPLACE FUNCTION app.local_developer_seat(p_game uuid, p_seat uuid)
RETURNS boolean LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT EXISTS (
    SELECT FROM app.game g
    JOIN app.match m ON m.id = g.match_id AND m.current_game_id = g.id
    JOIN app.room r ON r.id = m.room_id
    JOIN app.match_seat s ON s.match_id = m.id AND s.id = p_seat
    LEFT JOIN app.event e ON e.id = m.event_id
    WHERE g.id = p_game AND g.state = 'active' AND m.state = 'active'
      AND m.availability = 'available' AND s.controller_kind = 'human'
      AND m.mode = 'open' AND m.structure = 'bo1' AND NOT m.competitive
      AND m.event_pairing_id IS NULL AND r.queue_claim_receipt_id IS NULL
      AND NOT m.allow_custom_cards
      AND (m.event_id IS NULL OR (
        e.origin = 'player' AND e.play_mode = 'open' AND NOT e.is_ranked
        AND e.tournament_structure = 'single_match'
        -- Only private tables can opt into a local Giant test position.
        AND (NOT e.is_two_headed_giant OR r.visibility = 'private')
        AND e.prize_fee_per_player_coins = 0 AND e.system_entry_coins = 0
        AND e.system_house_bonus_coins = 0 AND e.host_extra_fee_coins = 0
      ))
  )
$$;
REVOKE ALL ON FUNCTION app.local_developer_seat FROM PUBLIC, anon, authenticated;

-- The immutable validation function is also used on replay. Check live authority
-- separately, under the existing source lock, after exact receipt recovery.
DO $$
DECLARE
  validator text := pg_get_functiondef('app.native_player_original_is_valid(jsonb)'::regprocedure);
  submitter text := pg_get_functiondef('app.submit_native_player_command(uuid,uuid,uuid,numeric,text,jsonb,jsonb)'::regprocedure);
  -- pg_get_functiondef preserves whitespace in the PL/pgSQL body.
  anchor text := substring(submitter FROM
    'IF is_accept AND[[:space:]]*\([[:space:]]*p_prepared->>''owner'' IS DISTINCT FROM source');
BEGIN
  IF position('''developer''' IN validator) = 0 THEN
    IF position('''concede'')' IN validator) = 0 THEN RAISE EXCEPTION 'Unknown local command validator'; END IF;
    EXECUTE replace(validator, '''concede'')', '''concede'',''developer'')');
  END IF;
  IF position('app.local_developer_seat' IN submitter) = 0 THEN
    IF anchor IS NULL THEN RAISE EXCEPTION 'Unknown local command fence'; END IF;
    EXECUTE overlay(submitter PLACING $guard$
      IF p_original->'action'->>'kind' = 'developer'
        AND (NOT is_human OR NOT app.local_developer_seat(native_game_id, native_seat_id)) THEN
        RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'Local adjustment is unavailable';
      END IF;
    $guard$ FROM position(anchor IN submitter) FOR 0);
  END IF;
END $$;

-- Empty query checks availability. Exact IDs validate a previously chosen
-- printing. Rust further intersects results with this runtime's compiled rules.
CREATE OR REPLACE FUNCTION app.local_developer_cards(
  p_game uuid, p_account uuid, p_query text, p_random boolean,
  p_definition uuid, p_printing uuid
) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE cards jsonb;
BEGIN
  IF NOT EXISTS (
    SELECT FROM app.match_seat s JOIN app.match m ON m.id = s.match_id
    WHERE m.current_game_id = p_game AND s.account_id = p_account
      AND app.local_developer_seat(p_game, s.id)
  ) THEN RETURN NULL; END IF;
  IF NOT p_random AND p_query = '' AND p_definition IS NULL THEN RETURN '[]'::jsonb; END IF;
  SELECT jsonb_agg(jsonb_build_object('name', d.name, 'definitionId', d.id, 'oracleRef', d.oracle_ref, 'printingId', p.id) ORDER BY d.rank)
  INTO cards FROM (
    SELECT c.id, c.name, c.oracle_ref, row_number() OVER (ORDER BY
      CASE WHEN p_random THEN random() WHEN lower(c.name) = lower(p_query) THEN 0
        WHEN starts_with(lower(c.name), lower(p_query)) THEN 1 ELSE 2 END, c.name, c.id
    ) AS rank
    FROM app.card_definition c
    WHERE c.stage2_playable IS DISTINCT FROM false
      AND starts_with(c.oracle_ref, 'scryfall:oracle:')
      AND (p_definition IS NULL OR c.id = p_definition)
      AND (p_random OR position(lower(p_query) IN lower(c.name)) > 0)
    ORDER BY rank LIMIT 96
  ) d CROSS JOIN LATERAL (
    SELECT pr.id FROM app.printing pr JOIN app.card_set cs ON cs.id = pr.set_id
    WHERE pr.definition_id = d.id AND pr.image_ref IS NOT NULL
      AND NOT app.is_excluded_non_product_set(cs.code, cs.name)
      AND (p_printing IS NULL OR pr.id = p_printing)
    ORDER BY (pr.language = 'en') DESC, pr.id LIMIT 1
  ) p;
  RETURN coalesce(cards, '[]'::jsonb);
END $$;
REVOKE ALL ON FUNCTION app.local_developer_cards FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION app.local_developer_cards TO service_role;
NOTIFY pgrst, 'reload schema';
COMMIT;
