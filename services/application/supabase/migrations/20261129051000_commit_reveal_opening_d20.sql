-- Extend cryptographic commit-reveal to cover Game 1 opening d20 play/draw rolls.
-- 1. Commit app.native_entropy_seed atomically inside ensure_native_opening_selection
--    BEFORE rolling Game 1 opening dice (accept_reserved_game reuses the exact same
--    immutable seed via ON CONFLICT DO NOTHING).
-- 2. Derive each contender's d20 face deterministically with unbiased rejection sampling
--    from SHA-256("spellwake-entropy-v1:opening-d20:" || game_id || ":" || master_seed_hex
--    || ":" || round_idx || ":" || seat_pos || ":" || attempt), matching Rust and Web Crypto
--    verifiers bit-for-bit.
-- 3. Include openingRoll (seatIds, rollRounds, chooserSeatId) in read_match_entropy_reveal
--    once the entire parent match is terminal.
BEGIN;

CREATE OR REPLACE FUNCTION app.derive_committed_opening_d20(
  p_game uuid,
  p_master_seed_hex text,
  p_round integer,
  p_seat_pos integer
) RETURNS smallint
LANGUAGE plpgsql
IMMUTABLE
SET search_path = ''
AS $$
DECLARE
  attempt integer := 0;
  digest bytea;
  word bigint;
BEGIN
  IF p_game IS NULL OR p_master_seed_hex IS NULL OR length(p_master_seed_hex) <> 64
     OR p_round < 0 OR p_seat_pos < 0 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid committed opening roll inputs';
  END IF;
  LOOP
    digest := sha256(
      convert_to(
        'spellwake-entropy-v1:opening-d20:'
          || p_game::text || ':'
          || p_master_seed_hex || ':'
          || p_round::text || ':'
          || p_seat_pos::text || ':'
          || attempt::text,
        'UTF8'
      )
    );
    word := (get_byte(digest, 0)::bigint << 24)
          | (get_byte(digest, 1)::bigint << 16)
          | (get_byte(digest, 2)::bigint << 8)
          | get_byte(digest, 3)::bigint;
    -- Unbiased rejection limit: floor(2^32 / 20) * 20 = 4,294,967,280.
    IF word < 4294967280 THEN
      RETURN ((word % 20) + 1)::smallint;
    END IF;
    attempt := attempt + 1;
  END LOOP;
END $$;

CREATE OR REPLACE FUNCTION app.ensure_native_opening_selection(p_game uuid) RETURNS app.native_opening_selection
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  m app.match;
  g app.game;
  choice app.native_opening_selection;
  seed_row app.native_entropy_seed;
  seats uuid[];
  rolls smallint[];
  chooser uuid;
  prior app.game_result;
  contenders uuid[];
  round_rolls smallint[];
  rounds jsonb := '[]';
  round_idx integer := 0;
  observed_at timestamptz;
BEGIN
  SELECT m0.* INTO m FROM app.match m0 JOIN app.game g0 ON g0.match_id = m0.id WHERE g0.id = p_game FOR NO KEY UPDATE OF m0;
  SELECT * INTO g FROM app.game WHERE id = p_game FOR NO KEY UPDATE;
  IF g.id IS NULL OR g.state <> 'reserved' OR m.state <> 'ready' OR m.availability <> 'available'
     OR m.reserved_game_id IS DISTINCT FROM g.id THEN
    RETURN NULL;
  END IF;

  SELECT * INTO choice FROM app.native_opening_selection WHERE game_id = p_game;
  IF FOUND THEN
    IF choice.first_id IS NULL AND choice.choice_paused_at IS NULL THEN
      observed_at := clock_timestamp();
      IF choice.choice_expires_at <= observed_at THEN
        UPDATE app.native_opening_selection
          SET first_id = chooser_id, choice_timed_out_at = observed_at
          WHERE game_id = p_game RETURNING * INTO STRICT choice;
      ELSIF choice.choice_expires_at IS NULL AND EXISTS (
        SELECT 1 FROM app.match_seat WHERE id = choice.chooser_id AND controller_kind = 'human'
      ) THEN
        UPDATE app.native_opening_selection
          SET choice_expires_at = observed_at + interval '120 seconds'
          WHERE game_id = p_game RETURNING * INTO STRICT choice;
      END IF;
    END IF;
    RETURN choice;
  END IF;

  SELECT array_agg(id ORDER BY seat_index) INTO seats FROM app.match_seat WHERE match_id = m.id;
  IF cardinality(seats) NOT BETWEEN 2 AND 6 OR seats IS NULL
     OR (cardinality(seats) > 2 AND m.structure <> 'bo1') THEN
    RETURN NULL;
  END IF;

  -- Commit immutable game entropy seed BEFORE rolling Game 1 opening dice so
  -- both play/draw rolls and all library shuffles share one verifiable pre-game commitment.
  INSERT INTO app.native_entropy_seed(game_id) VALUES (g.id) ON CONFLICT (game_id) DO NOTHING;
  SELECT * INTO STRICT seed_row FROM app.native_entropy_seed WHERE game_id = g.id;

  IF g.game_index = 0 THEN
    contenders := seats;
    round_idx := 0;
    LOOP
      SELECT array_agg(
        app.derive_committed_opening_d20(g.id, seed_row.master_seed_hex, round_idx, (idx - 1)::integer)
        ORDER BY idx
      ) INTO round_rolls
      FROM unnest(contenders) WITH ORDINALITY AS seat(id, idx);

      rounds := rounds || jsonb_build_array(to_jsonb(round_rolls));
      IF rolls IS NULL OR cardinality(seats) = 2 THEN
        rolls := round_rolls;
      END IF;

      SELECT array_agg(id ORDER BY idx) INTO contenders
      FROM unnest(contenders, round_rolls) WITH ORDINALITY AS result(id, face, idx)
      WHERE face = (SELECT max(value) FROM unnest(round_rolls) value);

      round_idx := round_idx + 1;
      EXIT WHEN cardinality(contenders) = 1;
    END LOOP;
    chooser := contenders[1];
  ELSE
    SELECT r.* INTO prior
    FROM app.game prev
    JOIN app.game_result r ON r.game_id = prev.id
    WHERE prev.match_id = m.id AND prev.game_index = g.game_index - 1;

    IF prior.outcome = 'win' AND cardinality(prior.winner_seat_ids) = 1 THEN
      SELECT s INTO chooser FROM unnest(seats) s WHERE s <> ALL(prior.winner_seat_ids);
    ELSIF prior.outcome = 'draw' THEN
      SELECT chooser_id INTO chooser FROM app.native_opening_selection WHERE game_id = prior.game_id;
      IF chooser IS NULL THEN
        SELECT report.chooser INTO chooser
        FROM app.native_legacy_chooser_report report
        WHERE report.game_id = prior.game_id
          AND report.reporter = ANY(seats)
          AND report.chooser = ANY(seats)
        GROUP BY report.chooser
        HAVING count(*) = 2;
      END IF;
    END IF;
    IF chooser IS NULL OR NOT chooser = ANY(seats) THEN
      RETURN NULL;
    END IF;
  END IF;

  INSERT INTO app.native_opening_selection(game_id, chooser_id, rolls, roll_rounds, choice_expires_at)
  SELECT p_game, chooser, rolls, rounds,
    CASE WHEN controller_kind = 'human' THEN clock_timestamp() + interval '120 seconds' END
  FROM app.match_seat WHERE id = chooser
  RETURNING * INTO STRICT choice;
  RETURN choice;
END $$;

-- Include committed Game 1 opening d20 roll rounds in the terminal match entropy reveal.
CREATE OR REPLACE FUNCTION app.read_match_entropy_reveal(
  p_subject uuid,
  p_session uuid,
  p_game uuid
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  player app.account;
  seed_row app.native_entropy_seed;
  parent_match app.match;
  opening_row app.native_opening_selection;
  seat_ids jsonb;
  opening_payload jsonb := NULL;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  SELECT m.* INTO parent_match
  FROM app.game g
  JOIN app.match m ON m.id = g.match_id
  WHERE g.id = p_game
    AND EXISTS(SELECT 1 FROM app.match_seat s WHERE s.match_id = m.id AND s.account_id = player.id);

  IF parent_match.id IS NULL THEN
    RETURN '{"status":"fail","data":{"game":"unavailable"}}'::jsonb;
  END IF;

  IF NOT (
    parent_match.state IN ('completed', 'no_contest')
    OR EXISTS(SELECT 1 FROM app.match_result mr WHERE mr.match_id = parent_match.id)
  ) THEN
    RETURN '{"status":"fail","data":{"reveal":"seed unlocks only after the entire match ends"}}'::jsonb;
  END IF;

  SELECT * INTO seed_row FROM app.native_entropy_seed WHERE game_id = p_game;
  IF seed_row.game_id IS NULL THEN
    RETURN '{"status":"fail","data":{"game":"commitment unavailable"}}'::jsonb;
  END IF;

  SELECT * INTO opening_row FROM app.native_opening_selection WHERE game_id = p_game;
  IF FOUND AND jsonb_typeof(opening_row.roll_rounds) = 'array' AND jsonb_array_length(opening_row.roll_rounds) > 0 THEN
    SELECT coalesce(jsonb_agg(s.id ORDER BY s.seat_index), '[]'::jsonb)
    INTO seat_ids
    FROM app.match_seat s
    WHERE s.match_id = parent_match.id;

    opening_payload := jsonb_build_object(
      'seatIds', seat_ids,
      'rollRounds', opening_row.roll_rounds,
      'chooserSeatId', opening_row.chooser_id
    );
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'gameId', seed_row.game_id,
      'algorithm', 'fisher-yates-u64-tail-v1',
      'seedCommitment', seed_row.seed_commitment,
      'masterSeed', seed_row.master_seed_hex,
      'committedAt', seed_row.committed_at,
      'openingRoll', opening_payload
    )
  );
EXCEPTION WHEN invalid_authorization_specification THEN
  RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
END $$;

REVOKE ALL ON FUNCTION app.derive_committed_opening_d20(uuid, text, integer, integer),
  app.ensure_native_opening_selection(uuid),
  app.read_match_entropy_reveal(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_match_entropy_reveal(uuid, uuid, uuid) TO service_role;

COMMIT;
