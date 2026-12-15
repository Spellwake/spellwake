-- Retire legacy 5-step welcome milestone payout (`evaluate_account_welcome_milestones`)
-- so new accounts receive only the unified `welcome-v2` starter Milestone (10,000 coins),
-- eliminating the 20,000-coin double-dip.
--
-- Also unify all League Milestones and Daily Quests (consumers + pg_cron sweeps) so
-- any Collection Play game (matchmade, private friend rooms, or vs AI bots) counts
-- for human participants.

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Retire legacy `app.evaluate_account_welcome_milestones`
-- ---------------------------------------------------------------------------
DROP FUNCTION IF EXISTS app.evaluate_account_welcome_milestones(uuid);

-- Update `app.read_my_onboarding()` to ensure/drain unified milestones (`welcome-v2`)
-- instead of paying out the legacy `welcome_milestone_payout` track.
CREATE OR REPLACE FUNCTION app.read_my_onboarding() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  claim_row app.starter_welcome_claim;
  ob_row app.account_onboarding;
  deck_id uuid := NULL;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_quests(actor);
  PERFORM app.drain_actor_quest_activity(actor);
  PERFORM app.ensure_account_milestones(actor);
  PERFORM app.drain_actor_milestone_activity(actor);

  SELECT * INTO claim_row FROM app.starter_welcome_claim WHERE account_id = actor;
  SELECT * INTO ob_row FROM app.account_onboarding WHERE account_id = actor;

  IF claim_row.account_id IS NOT NULL THEN
    SELECT d.id INTO deck_id
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'completed', (ob_row.completed_at IS NOT NULL),
      'starterDeckClaim', CASE
        WHEN claim_row.account_id IS NOT NULL THEN jsonb_build_object(
          'deckCodes', to_jsonb(claim_row.deck_codes),
          'deckId', deck_id,
          'claimedAt', claim_row.claimed_at
        )
        ELSE NULL
      END,
      'howHeard', ob_row.how_heard,
      'howHeardDetail', ob_row.how_heard_detail
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_my_onboarding()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_onboarding()
  TO authenticated, service_role;

-- ---------------------------------------------------------------------------
-- 2. Allow ANY Collection Play game (matchmade, private rooms, or vs AI bots)
--    in `app.consume_milestone_game_activity`
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.consume_milestone_game_activity(
  p_game uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  source_game app.game;
  source_match app.match;
  cursor_row app.activity_consumer_cursor;
  event_row app.game_event;
  fact app.game_activity_fact;
  outcome app.game_result;
  seat_row record;
  actors uuid[];
  is_limited_event boolean := false;
  processed integer := 0;
  rewarded integer := 0;
  next_sequence numeric;
BEGIN
  IF p_game IS NULL OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 1000 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'bounded game activity batch required';
  END IF;

  SELECT * INTO source_game FROM app.game WHERE id = p_game;
  IF source_game.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'game activity source missing';
  END IF;

  SELECT array_agg(account_id ORDER BY account_id) INTO actors
  FROM app.match_seat
  WHERE match_id = source_game.match_id AND controller_kind = 'human';

  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;

  INSERT INTO app.activity_consumer_cursor (consumer_key, game_id, last_sequence, revision, initialized)
  VALUES ('milestones-v1', p_game, 0, 0, false)
  ON CONFLICT (consumer_key, game_id) DO NOTHING;

  SELECT * INTO STRICT cursor_row
  FROM app.activity_consumer_cursor
  WHERE consumer_key = 'milestones-v1' AND game_id = p_game
  FOR NO KEY UPDATE;

  SELECT * INTO STRICT source_game FROM app.game WHERE id = p_game FOR SHARE;
  SELECT * INTO STRICT source_match FROM app.match WHERE id = source_game.match_id FOR SHARE;
  is_limited_event := (
    source_match.event_id IS NOT NULL
    AND EXISTS (
      SELECT 1
      FROM app.event ev
      WHERE ev.id = source_match.event_id
        AND ev.card_source IN (
          'booster_draft',
          'sealed_deck',
          'prerelease_sealed',
          'cube_draft',
          'cube_sealed'
        )
    )
  );

  -- Any Collection Play game (matchmade, friend rooms, or vs AI bots) qualifies
  -- for League Milestones for human participants.
  IF source_match.mode = 'collection' THEN
    FOR event_row IN
      SELECT * FROM app.game_event
      WHERE game_id = p_game
        AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence)
      ORDER BY sequence
      LIMIT p_limit
    LOOP
      FOR fact IN
        SELECT * FROM app.game_activity_fact
        WHERE source_event_id = event_row.id
        ORDER BY account_id, kind, fact_revision, id
      LOOP
        IF NOT EXISTS (
          SELECT 1 FROM app.account
          WHERE id = fact.account_id AND state IN ('active', 'deletion_pending')
        ) THEN
          CONTINUE;
        END IF;

        PERFORM app.ensure_account_milestones(fact.account_id);
        rewarded := rewarded + app.apply_milestone_fact(
          fact.account_id,
          fact.kind,
          fact.value::integer,
          event_row.accepted_at,
          fact.id
        );

        IF is_limited_event AND fact.kind LIKE 'native:%' AND fact.kind NOT LIKE 'native:limited:%' THEN
          rewarded := rewarded + app.apply_milestone_fact(
            fact.account_id,
            'native:limited:' || substr(fact.kind, 8),
            fact.value::integer,
            event_row.accepted_at,
            fact.id
          );
        END IF;
      END LOOP;

      SELECT * INTO outcome
      FROM app.game_result
      WHERE source_event_id = event_row.id
      LIMIT 1;

      IF outcome.game_id IS NOT NULL THEN
        FOR seat_row IN
          SELECT ms.account_id, ms.id AS seat_id
          FROM app.match_seat ms
          WHERE ms.match_id = source_match.id
            AND ms.controller_kind = 'human'
            AND ms.account_id IS NOT NULL
        LOOP
          PERFORM app.ensure_account_milestones(seat_row.account_id);
          rewarded := rewarded + app.apply_milestone_fact(
            seat_row.account_id,
            'native:match-played',
            1,
            event_row.accepted_at,
            NULL
          );
          IF outcome.winner_seat_id IS NOT NULL AND outcome.winner_seat_id = seat_row.seat_id THEN
            rewarded := rewarded + app.apply_milestone_fact(
              seat_row.account_id,
              'native:match-won',
              1,
              event_row.accepted_at,
              NULL
            );
          END IF;
        END LOOP;
      END IF;

      processed := processed + 1;
      next_sequence := event_row.sequence;
    END LOOP;
  ELSE
    SELECT max(sequence), count(*)::integer INTO next_sequence, processed
    FROM app.game_event
    WHERE game_id = p_game
      AND (NOT cursor_row.initialized OR sequence > cursor_row.last_sequence);
  END IF;

  IF processed > 0 AND next_sequence IS NOT NULL THEN
    UPDATE app.activity_consumer_cursor
    SET initialized = true,
        last_sequence = next_sequence,
        revision = revision + 1
    WHERE id = cursor_row.id;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'resourceId', cursor_row.id,
      'events', processed::text,
      'rewards', rewarded::text
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.consume_milestone_game_activity(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.consume_milestone_game_activity(uuid, integer)
  TO service_role;

-- ---------------------------------------------------------------------------
-- 3. Update pg_cron sweeps for both Daily Quests and League Milestones to
--    include Collection Play games with AI bots as well as all-human rooms.
-- ---------------------------------------------------------------------------
DO $$
BEGIN
  IF to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake_quest_activity_sweep',
      '*/2 * * * *',
      $cron$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT DISTINCT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            WHERE m.mode = 'collection'
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                LEFT JOIN app.activity_consumer_cursor c
                  ON c.consumer_key = 'quests-v1' AND c.game_id = g.id
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_quest_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $cron$
    );

    PERFORM cron.schedule(
      'spellwake_milestone_activity_sweep',
      '*/2 * * * *',
      $cron$
        DO $inner$
        DECLARE rec record;
        BEGIN
          FOR rec IN
            SELECT DISTINCT g.id AS game_id
            FROM app.game g
            JOIN app.match m ON m.id = g.match_id
            WHERE m.mode = 'collection'
              AND EXISTS (
                SELECT 1
                FROM app.game_event e
                LEFT JOIN app.activity_consumer_cursor c
                  ON c.consumer_key = 'milestones-v1' AND c.game_id = g.id
                WHERE e.game_id = g.id
                  AND (c.id IS NULL OR NOT c.initialized OR e.sequence > c.last_sequence)
              )
            LIMIT 50
          LOOP
            PERFORM app.consume_milestone_game_activity(rec.game_id, 500);
          END LOOP;
        END $inner$;
      $cron$
    );
  END IF;
END $$;

COMMIT;
