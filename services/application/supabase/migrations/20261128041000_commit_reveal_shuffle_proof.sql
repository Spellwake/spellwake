-- Cryptographic commit-reveal shuffle proof:
-- 1. Commit master_seed_hex + SHA-256("spellwake-entropy-v1:" || game_id || master_seed_hex)
--    atomically when a reserved game opens in accept_reserved_game, without mutating
--    command_receipt.normalized_source or OpeningAck wire shape (preserving
--    app.check_native_opening_receipt and Rust deny_unknown_fields OpeningAck).
-- 2. Enforce strict INSERT-once immutability (blocking UPDATE and DELETE) on app.native_entropy_seed.
-- 3. Expose pre-game commitment to match participants via read_game_entropy_commitment.
-- 4. Reveal master_seed_hex strictly once the entire parent Match is terminal
--    (state IN ('completed', 'no_contest') OR EXISTS match_result), never mid-BO3 or to
--    eliminated Commander seats while the pod is live.
BEGIN;

ALTER TABLE app.native_entropy_seed
  ADD COLUMN IF NOT EXISTS master_seed_hex text,
  ADD COLUMN IF NOT EXISTS seed_commitment text,
  ADD COLUMN IF NOT EXISTS committed_at timestamptz NOT NULL DEFAULT now();

UPDATE app.native_entropy_seed
SET master_seed_hex = lower(replace(seed_a::text, '-', '') || replace(seed_b::text, '-', '')),
    seed_commitment = encode(
      sha256(
        convert_to(
          'spellwake-entropy-v1:' || game_id::text || lower(replace(seed_a::text, '-', '') || replace(seed_b::text, '-', '')),
          'UTF8'
        )
      ),
      'hex'
    )
WHERE master_seed_hex IS NULL OR seed_commitment IS NULL;

CREATE OR REPLACE FUNCTION app.populate_native_entropy_commitment()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'committed game entropy seed cannot be deleted';
  END IF;
  IF TG_OP = 'UPDATE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'committed game entropy seed is immutable';
  END IF;
  NEW.master_seed_hex := lower(replace(NEW.seed_a::text, '-', '') || replace(NEW.seed_b::text, '-', ''));
  NEW.seed_commitment := encode(
    sha256(convert_to('spellwake-entropy-v1:' || NEW.game_id::text || NEW.master_seed_hex, 'UTF8')),
    'hex'
  );
  NEW.committed_at := coalesce(NEW.committed_at, now());
  RETURN NEW;
END $$;

DROP TRIGGER IF EXISTS native_entropy_commitment_guard ON app.native_entropy_seed;
CREATE TRIGGER native_entropy_commitment_guard
  BEFORE INSERT OR UPDATE OR DELETE ON app.native_entropy_seed
  FOR EACH ROW EXECUTE FUNCTION app.populate_native_entropy_commitment();

ALTER TABLE app.native_entropy_seed
  ALTER COLUMN master_seed_hex SET NOT NULL,
  ALTER COLUMN seed_commitment SET NOT NULL;

-- Commit entropy seed atomically inside accept_reserved_game before opening hands are drawn,
-- keeping command_receipt.normalized_source, clock policies, and OpeningAck payload 100%
-- identical to 20261106023800_native_transition_sources.sql.
CREATE OR REPLACE FUNCTION app.accept_reserved_game(
  p_match uuid,
  p_expected numeric,
  p_game uuid,
  p_owner text,
  p_opening jsonb
) RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  m app.match;
  g app.game;
  receipt app.command_receipt;
  fingerprint text;
  context_id uuid;
  at_time timestamptz;
  next_clock numeric;
  ante_source app.ante_commitment;
  original_room uuid;
  initial_waiter uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'opening acceptance requires read committed retry';
  END IF;
  IF p_match IS NULL OR p_game IS NULL OR p_owner IS NULL OR length(btrim(p_owner)) NOT BETWEEN 1 AND 256
    OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$'
    OR jsonb_typeof(p_opening) IS DISTINCT FROM 'object' OR octet_length(p_opening::text) > 16384
    OR EXISTS(SELECT 1 FROM unnest(ARRAY['snapshotRef', 'contextRevision', 'stateRef', 'factsRef', 'eventRef', 'qualificationRef']) k
              WHERE jsonb_typeof(p_opening->k) IS DISTINCT FROM 'string' OR length(btrim(p_opening->>k)) NOT BETWEEN 1 AND 2048)
    OR jsonb_typeof(p_opening->'contextId') IS DISTINCT FROM 'string'
    OR (p_opening->>'contextId') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
    OR (p_opening->>'contextId') = '00000000-0000-0000-0000-000000000000'
    OR EXISTS(SELECT 1 FROM jsonb_object_keys(p_opening) k
              WHERE k NOT IN ('contextId', 'snapshotRef', 'contextRevision', 'stateRef', 'factsRef', 'eventRef', 'qualificationRef', 'clockObservation', 'eventSchemaRevision')) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid normalized opening artifacts';
  END IF;

  IF p_opening ? 'eventSchemaRevision' AND p_opening->'eventSchemaRevision' IS DISTINCT FROM '"native-transition-v1"'::jsonb THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid opening event schema';
  END IF;
  IF p_opening ? 'clockObservation' AND (
    jsonb_typeof(p_opening->'clockObservation') IS DISTINCT FROM 'object'
    OR p_opening->'clockObservation'->'reason' IS DISTINCT FROM '"native_decision"'::jsonb
    OR p_opening->'clockObservation'->'acceptedRevision' IS DISTINCT FROM '"0"'::jsonb
    OR jsonb_typeof(p_opening->'clockObservation'->'seatId') IS DISTINCT FROM 'string'
    OR p_opening->'clockObservation'->>'seatId' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
    OR p_opening->'clockObservation'->>'proofRef' IS DISTINCT FROM p_opening->>'stateRef'
    OR EXISTS(SELECT 1 FROM jsonb_object_keys(p_opening->'clockObservation') k
              WHERE k NOT IN ('reason', 'seatId', 'acceptedRevision', 'proofRef'))
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid original opening clock observation';
  END IF;

  fingerprint := app.auth_json_hash(jsonb_build_object('match', p_match, 'game', p_game, 'owner', p_owner, 'opening', p_opening));
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('match-opening:' || p_match::text, 'game_opening_v1', p_game::text, p_game::text, fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt
    FROM app.command_receipt
    WHERE principal_key = 'match-opening:' || p_match::text
      AND scope = 'game_opening_v1'
      AND request_ref = p_game::text
    FOR UPDATE;
    IF receipt.payload_hash <> fingerprint THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'opening source was reused with different artifacts';
    END IF;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'opening pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;

  SELECT room_id INTO original_room FROM app.match WHERE id = p_match;
  PERFORM id FROM app.room WHERE id = original_room FOR NO KEY UPDATE;
  PERFORM b.id FROM app.ai_runner_binding b JOIN app.match_seat s ON s.id = b.match_seat_id
  WHERE s.match_id = p_match ORDER BY b.id FOR NO KEY UPDATE OF b;
  SELECT * INTO m FROM app.match WHERE id = p_match FOR NO KEY UPDATE;
  IF m.room_id IS DISTINCT FROM original_room THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'opening room source changed before fence';
  END IF;
  SELECT * INTO g FROM app.game WHERE id = p_game FOR NO KEY UPDATE;
  IF m.id IS NULL OR g.id IS NULL OR m.availability <> 'available' OR m.revision <> p_expected
    OR m.reserved_game_id IS DISTINCT FROM p_game OR m.current_game_id IS NOT NULL
    OR g.match_id <> m.id OR g.state <> 'reserved' OR m.state <> 'ready' OR m.accepted_release_id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'stale or unavailable game reservation; retry from current basis';
  END IF;
  IF EXISTS(
    SELECT 1 FROM app.match_seat seat
    WHERE seat.match_id = m.id AND seat.controller_kind = 'ai'
      AND NOT EXISTS(
        SELECT 1 FROM app.ai_runner_binding b
        JOIN app.room_slot s ON s.id = b.room_slot_id
        JOIN app.controller_grant grant_row
          ON grant_row.binding_id = b.id
         AND grant_row.binding_epoch = b.binding_epoch
         AND grant_row.match_seat_id = seat.id
        WHERE b.match_seat_id = seat.id
          AND b.bootstrap_receipt_id IS NOT NULL
          AND b.desired_state = 'running'
          AND app.ai_slot_ready(s.id)
          AND grant_row.state = 'active'
          AND grant_row.delivery_state = 'delivered'
          AND b.ready_deck_revision_id = seat.source_revision_id
      )
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'AI opening requires delivered adopted grant and fresh current-epoch readiness';
  END IF;
  IF EXISTS(SELECT 1 FROM app.ante_commitment WHERE match_id = m.id AND state NOT IN ('committed', 'canceled')) THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ante source is not committed; opening remains reserved';
  END IF;
  FOR ante_source IN SELECT * FROM app.ante_commitment WHERE match_id = m.id LOOP
    IF ante_source.terms IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'game opening requires source-qualified ante terms';
    END IF;
    PERFORM app.check_ante_source(ante_source.id);
  END LOOP;
  PERFORM c.id FROM app.match_clock c JOIN app.match_seat seat ON seat.id = c.match_seat_id
  WHERE seat.match_id = m.id ORDER BY c.match_seat_id FOR NO KEY UPDATE OF c;
  IF p_opening ? 'clockObservation' THEN
    SELECT id INTO initial_waiter FROM app.match_seat
    WHERE match_id = m.id AND id = (p_opening->'clockObservation'->>'seatId')::uuid;
    IF initial_waiter IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'opening chooser must belong to the copied match roster';
    END IF;
    IF m.structure = 'bo3' AND EXISTS(
      SELECT 1 FROM app.match_clock c JOIN app.match_seat s ON s.id = c.match_seat_id
      WHERE s.match_id = m.id AND c.remaining_ms = 0
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'exhausted match bank must settle before another opening';
    END IF;
  END IF;

  -- Atomically commit immutable entropy seed at game opening before opening hands are drawn.
  INSERT INTO app.native_entropy_seed(game_id) VALUES (g.id) ON CONFLICT (game_id) DO NOTHING;

  SELECT coalesce(max(c.clock_revision), 0) + 1 INTO next_clock
  FROM app.match_clock c JOIN app.match_seat seat ON seat.id = c.match_seat_id
  WHERE seat.match_id = m.id;
  INSERT INTO app.game_context(id, game_id, release_id, profile_id, snapshot_ref, context_revision)
  VALUES ((p_opening->>'contextId')::uuid, g.id, m.accepted_release_id, m.profile_id, p_opening->>'snapshotRef', p_opening->>'contextRevision')
  RETURNING id INTO context_id;
  INSERT INTO app.game_checkpoint(game_id, context_id, accepted_revision, private_state_ref, facts_ref, clock_revision, source_receipt_id)
  VALUES (g.id, context_id, 0, p_opening->>'stateRef', p_opening->>'factsRef', next_clock, receipt.id);
  INSERT INTO app.game_event(game_id, context_id, sequence, accepted_revision, private_payload_ref, source_receipt_id)
  VALUES (g.id, context_id, 0, 0, p_opening->>'eventRef', receipt.id);
  UPDATE app.game SET state = 'active' WHERE id = g.id;
  UPDATE app.match SET state = 'active', reserved_game_id = NULL, current_game_id = g.id, revision = revision + 1 WHERE id = m.id;
  INSERT INTO app.operational_state(game_id, owner_instance_ref, fence_epoch, availability, revision)
  VALUES (g.id, p_owner, 1, 'available', 0);
  at_time := clock_timestamp();
  UPDATE app.match_clock c
  SET paused = NOT (c.policy_ref = 'bo3-overall-bank-v1' AND coalesce(c.match_seat_id = initial_waiter, false) AND c.remaining_ms > 0),
      last_accounted_at = at_time,
      clock_revision = next_clock,
      eligibility_receipt_id = CASE WHEN c.policy_ref = 'bo3-overall-bank-v1' THEN receipt.id ELSE c.eligibility_receipt_id END
  FROM app.match_seat s
  WHERE s.id = c.match_seat_id AND s.match_id = m.id;
  UPDATE app.command_receipt
  SET normalized_source = jsonb_build_object('version', 'game-opening-v1') || p_opening
  WHERE id = receipt.id;
  UPDATE app.command_receipt
  SET normalized_source = coalesce(normalized_source, '{}'::jsonb)
    || jsonb_build_object(
      'matchId', m.id,
      'gameId', p_game,
      'owner', p_owner,
      'clockValues', app.match_clock_snapshot(m.id)
    )
  WHERE id = receipt.id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', g.id,
      'contextId', context_id,
      'revision', (m.revision + 1)::text
    )
  );
END $$;

-- Read pre-game SHA-256 commitment for any match participant (never leaks master_seed_hex).
CREATE OR REPLACE FUNCTION app.read_game_entropy_commitment(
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
  match_terminal boolean;
BEGIN
  player := app.lock_session_account(p_subject, p_session);
  IF NOT EXISTS(
    SELECT 1
    FROM app.game g
    JOIN app.match_seat s ON s.match_id = g.match_id
    WHERE g.id = p_game AND s.account_id = player.id
  ) THEN
    RETURN '{"status":"fail","data":{"game":"unavailable"}}'::jsonb;
  END IF;

  SELECT * INTO seed_row FROM app.native_entropy_seed WHERE game_id = p_game;
  IF seed_row.game_id IS NULL THEN
    RETURN '{"status":"fail","data":{"game":"commitment unavailable"}}'::jsonb;
  END IF;

  SELECT (m.state IN ('completed', 'no_contest') OR EXISTS(SELECT 1 FROM app.match_result mr WHERE mr.match_id = m.id))
  INTO match_terminal
  FROM app.game g
  JOIN app.match m ON m.id = g.match_id
  WHERE g.id = p_game;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'gameId', seed_row.game_id,
      'algorithm', 'fisher-yates-u64-tail-v1',
      'seedCommitment', seed_row.seed_commitment,
      'committedAt', seed_row.committed_at,
      'revealEligible', coalesce(match_terminal, false)
    )
  );
EXCEPTION WHEN invalid_authorization_specification THEN
  RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
END $$;

-- Reveal master_seed_hex strictly once the ENTIRE parent Match is terminal (never mid-BO3
-- and never to eliminated Commander seats while the pod is still active).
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

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'gameId', seed_row.game_id,
      'algorithm', 'fisher-yates-u64-tail-v1',
      'seedCommitment', seed_row.seed_commitment,
      'masterSeed', seed_row.master_seed_hex,
      'committedAt', seed_row.committed_at
    )
  );
EXCEPTION WHEN invalid_authorization_specification THEN
  RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
END $$;

REVOKE ALL ON FUNCTION app.populate_native_entropy_commitment()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.accept_reserved_game(uuid, numeric, uuid, text, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.read_game_entropy_commitment(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.read_match_entropy_reveal(uuid, uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_game_entropy_commitment(uuid, uuid, uuid) TO service_role;
GRANT EXECUTE ON FUNCTION app.read_match_entropy_reveal(uuid, uuid, uuid) TO service_role;

COMMIT;
