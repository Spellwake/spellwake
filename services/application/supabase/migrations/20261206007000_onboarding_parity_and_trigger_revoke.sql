-- Batch 3 infrastructure fixes:
-- 1. Align `app.read_my_onboarding` qualifying_games count with `app.evaluate_account_welcome_milestones`
--    (counts all completed Collection Play games including friend rooms and AI bot games).
-- 2. Add explicit REVOKE ALL on SECURITY DEFINER trigger functions added in recent migrations.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_my_onboarding() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  claim_row app.starter_welcome_claim;
  ob_row app.account_onboarding;
  deck_id uuid := NULL;
  qualifying_games integer := 0;
  steps_json jsonb := '[]'::jsonb;
  total_earned numeric(78, 0) := 0;
  all_claimed boolean := false;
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
  PERFORM app.evaluate_account_welcome_milestones(actor);

  SELECT * INTO claim_row FROM app.starter_welcome_claim WHERE account_id = actor;
  SELECT * INTO ob_row FROM app.account_onboarding WHERE account_id = actor;

  IF claim_row.account_id IS NOT NULL THEN
    SELECT d.id INTO deck_id
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;
  END IF;

  SELECT coalesce(count(DISTINCT g.id), 0)::integer INTO qualifying_games
  FROM app.match_seat ms
  JOIN app.match m ON m.id = ms.match_id
  JOIN app.game g ON g.match_id = m.id
  JOIN app.game_result gr ON gr.game_id = g.id
  WHERE ms.account_id = actor
    AND ms.controller_kind = 'human'
    AND m.mode = 'collection';

  SELECT
    coalesce(jsonb_agg(
      jsonb_build_object(
        'gamesRequired', s.games_req,
        'rewardCoins', s.coins::integer,
        'claimed', (p.account_id IS NOT NULL),
        'awardedAt', p.awarded_at
      )
      ORDER BY s.games_req
    ), '[]'::jsonb),
    coalesce(sum(CASE WHEN p.account_id IS NOT NULL THEN s.coins ELSE 0 END), 0),
    (count(*) FILTER (WHERE p.account_id IS NOT NULL) = 5)
  INTO steps_json, total_earned, all_claimed
  FROM (VALUES (1, 1000::numeric), (3, 1500::numeric), (6, 2000::numeric), (10, 2500::numeric), (15, 3000::numeric)) AS s(games_req, coins)
  LEFT JOIN app.welcome_milestone_payout p
    ON p.account_id = actor AND p.milestone_games = s.games_req;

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
      'howHeardDetail', ob_row.how_heard_detail,
      'welcomeMilestones', jsonb_build_object(
        'qualifyingGames', qualifying_games,
        'totalEarnedCoins', total_earned::integer,
        'totalPossibleCoins', 10000,
        'allClaimed', all_claimed,
        'steps', steps_json
      )
    )
  );
END $$;

REVOKE ALL ON FUNCTION
  app.guard_event_participant_integrity(),
  app.guard_active_account_on_cube_insert(),
  app.guard_active_account_on_trade_session_insert(),
  app.tg_sync_patreon_tier_cosmetics()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
