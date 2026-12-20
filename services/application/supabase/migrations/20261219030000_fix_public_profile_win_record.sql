-- Fix app.read_player_public_summary win/loss record calculation:
-- app.match_result.outcome stores 'win' (not 'winner'), causing public profiles
-- to report 0W / 0L / No matches even when players have completed ranked matches.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_player_public_summary(p_player uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  player app.account;
  prof app.profile;
  supporter_slug text;
  ranks_json jsonb;
  wins_count bigint;
  losses_count bigint;
  draws_count bigint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO player FROM app.account WHERE id = p_player AND (id = actor OR state = 'active');
  IF player.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('player', 'unavailable'));
  END IF;
  SELECT * INTO prof FROM app.profile WHERE account_id = player.id;
  supporter_slug := app.active_supporter_tier_slug(player.id);

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', r.id,
    'formatId', r.format_id,
    'seasonId', r.season_id,
    'tier', r.tier,
    'division', app.rank_division_from_rating(r.tier, r.rating),
    'rating', r.rating::text,
    'finalized', r.finalized
  ) ORDER BY app.rank_tier_order(r.tier) DESC, r.rating DESC), '[]'::jsonb) INTO ranks_json
  FROM app.rank r WHERE r.account_id = player.id;

  SELECT
    count(*) FILTER (
      WHERE mr.outcome IN ('win', 'winner')
        AND (
          ms.id = ANY(COALESCE(mr.winner_seat_ids, ARRAY[]::uuid[]))
          OR COALESCE(mr.winners_ref, '') LIKE '%' || ms.id::text || '%'
        )
    ),
    count(*) FILTER (
      WHERE mr.outcome IN ('win', 'winner')
        AND NOT (
          ms.id = ANY(COALESCE(mr.winner_seat_ids, ARRAY[]::uuid[]))
          OR COALESCE(mr.winners_ref, '') LIKE '%' || ms.id::text || '%'
        )
    ),
    count(*) FILTER (WHERE mr.outcome = 'draw')
  INTO wins_count, losses_count, draws_count
  FROM app.match_seat ms
  JOIN app.match_result mr ON mr.match_id = ms.match_id
  WHERE ms.account_id = player.id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'viewerAccountId', actor,
      'person', app.account_identity_json(player),
      'cardArtProfile', app.profile_art_snapshot(prof),
      'selectedBadge', prof.selected_badge,
      'supporter', supporter_slug IS NOT NULL,
      'supporterTier', supporter_slug,
      'highestRank', app.highest_account_rank_json(player.id),
      'ranks', ranks_json,
      'record', jsonb_build_object('wins', wins_count, 'losses', losses_count, 'draws', draws_count)
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_player_public_summary(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_player_public_summary(uuid) TO authenticated;

COMMIT;
