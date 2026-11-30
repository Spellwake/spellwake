BEGIN;

-- ---------------------------------------------------------------------------
-- Portrait Badge System:
--   - Default badge is NULL ("none" -> slim weathered pewter ring)
--   - "rank" dynamically displays the player's highest competitive rank across
--     all formats in the active season (matching seasonal peak payout rules)
--   - "patreon:<tier>" displays any unlocked Patreon supporter seal with
--     downward tier inheritance (e.g. Benefactor may equip Initiate..Benefactor)
--   - Competitive lobbies & matches include per-format `formatRank` so competitive
--     surfaces always display each player's actual rank for that specific format.
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION app.patreon_tier_slug(p_name text) RETURNS text
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT CASE
    WHEN p_name IS NULL THEN NULL
    WHEN lower(p_name) LIKE '%benefactor%' THEN 'benefactor'
    WHEN lower(p_name) LIKE '%archmage%' THEN 'archmage'
    WHEN lower(p_name) LIKE '%mage%' THEN 'mage'
    WHEN lower(p_name) LIKE '%adept%' THEN 'adept'
    WHEN lower(p_name) LIKE '%initiate%' THEN 'initiate'
    ELSE NULL
  END
$$;

CREATE OR REPLACE FUNCTION app.patreon_tier_rank(p_slug text) RETURNS integer
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT CASE lower(COALESCE(p_slug, ''))
    WHEN 'initiate' THEN 1
    WHEN 'adept' THEN 2
    WHEN 'mage' THEN 3
    WHEN 'archmage' THEN 4
    WHEN 'benefactor' THEN 5
    ELSE 0
  END
$$;

CREATE OR REPLACE FUNCTION app.active_supporter_tier_slug(p_account uuid) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  tier_id uuid;
  tier_row app.supporter_tier;
  slug text;
BEGIN
  IF p_account IS NULL THEN
    RETURN NULL;
  END IF;
  tier_id := app.active_supporter_tier(p_account);
  IF tier_id IS NULL THEN
    RETURN NULL;
  END IF;
  SELECT * INTO tier_row FROM app.supporter_tier WHERE id = tier_id;
  IF tier_row.id IS NULL THEN
    RETURN NULL;
  END IF;
  slug := app.patreon_tier_slug(tier_row.name);
  IF slug IS NOT NULL THEN
    RETURN slug;
  END IF;
  RETURN CASE
    WHEN tier_row.rank >= 5 THEN 'benefactor'
    WHEN tier_row.rank = 4 THEN 'archmage'
    WHEN tier_row.rank = 3 THEN 'mage'
    WHEN tier_row.rank = 2 THEN 'adept'
    WHEN tier_row.rank >= 1 THEN 'initiate'
    ELSE NULL
  END;
END $$;

CREATE OR REPLACE FUNCTION app.rank_tier_order(p_tier text) RETURNS integer
LANGUAGE sql IMMUTABLE SET search_path = '' AS $$
  SELECT CASE lower(COALESCE(p_tier, ''))
    WHEN 'bronze' THEN 1
    WHEN 'silver' THEN 2
    WHEN 'gold' THEN 3
    WHEN 'platinum' THEN 4
    WHEN 'diamond' THEN 5
    WHEN 'mythic' THEN 6
    ELSE 0
  END
$$;

CREATE OR REPLACE FUNCTION app.rank_division_from_rating(p_tier text, p_rating numeric) RETURNS integer
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  t text := lower(COALESCE(p_tier, ''));
  lo numeric;
  hi numeric;
  frac numeric;
BEGIN
  IF t = 'mythic' THEN
    RETURN NULL;
  END IF;
  IF t = 'bronze' THEN
    lo := 0; hi := 1100;
  ELSIF t = 'silver' THEN
    lo := 1100; hi := 1300;
  ELSIF t = 'gold' THEN
    lo := 1300; hi := 1500;
  ELSIF t = 'platinum' THEN
    lo := 1500; hi := 1700;
  ELSIF t = 'diamond' THEN
    lo := 1700; hi := 1900;
  ELSE
    RETURN NULL;
  END IF;
  IF p_rating IS NULL OR p_rating <= lo THEN
    RETURN 4;
  END IF;
  IF p_rating >= hi THEN
    RETURN 1;
  END IF;
  frac := (p_rating - lo) / (hi - lo);
  IF frac >= 0.75 THEN RETURN 1;
  ELSIF frac >= 0.50 THEN RETURN 2;
  ELSIF frac >= 0.25 THEN RETURN 3;
  ELSE RETURN 4;
  END IF;
END $$;

CREATE OR REPLACE FUNCTION app.active_season_id() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT id
  FROM app.season
  ORDER BY (state = 'active') DESC, start_at DESC
  LIMIT 1
$$;

CREATE OR REPLACE FUNCTION app.highest_account_rank_json(p_account uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  eff_season uuid;
  row_rec app.rank;
BEGIN
  IF p_account IS NULL THEN
    RETURN NULL;
  END IF;
  eff_season := app.active_season_id();
  SELECT r.* INTO row_rec
  FROM app.rank r
  WHERE r.account_id = p_account
    AND (eff_season IS NULL OR r.season_id = eff_season)
  ORDER BY app.rank_tier_order(r.tier) DESC, r.rating DESC, r.id ASC
  LIMIT 1;

  IF row_rec.id IS NULL THEN
    RETURN NULL;
  END IF;

  RETURN jsonb_build_object(
    'tier', lower(row_rec.tier),
    'division', app.rank_division_from_rating(row_rec.tier, row_rec.rating),
    'rating', row_rec.rating::text,
    'formatId', row_rec.format_id,
    'seasonId', row_rec.season_id
  );
END $$;

CREATE OR REPLACE FUNCTION app.format_account_rank_json(p_account uuid, p_format uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  eff_season uuid;
  row_rec app.rank;
BEGIN
  IF p_account IS NULL OR p_format IS NULL THEN
    RETURN NULL;
  END IF;
  eff_season := app.active_season_id();
  SELECT r.* INTO row_rec
  FROM app.rank r
  WHERE r.account_id = p_account
    AND r.format_id = p_format
    AND (eff_season IS NULL OR r.season_id = eff_season)
  ORDER BY app.rank_tier_order(r.tier) DESC, r.rating DESC, r.id ASC
  LIMIT 1;

  IF row_rec.id IS NULL THEN
    RETURN NULL;
  END IF;

  RETURN jsonb_build_object(
    'tier', lower(row_rec.tier),
    'division', app.rank_division_from_rating(row_rec.tier, row_rec.rating),
    'rating', row_rec.rating::text,
    'formatId', row_rec.format_id,
    'seasonId', row_rec.season_id
  );
END $$;

-- ---------------------------------------------------------------------------
-- 1. Profile badge persistence with downward Patreon tier enforcement
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.set_my_profile_badge(p_badge text) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  raw_badge text := NULLIF(lower(btrim(COALESCE(p_badge, ''))), '');
  clean text;
  active_slug text;
  requested_slug text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF raw_badge IS NOT NULL AND length(raw_badge) > 64 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('badge', 'invalid'));
  END IF;

  IF raw_badge IS NULL OR raw_badge = 'none' THEN
    clean := NULL;
  ELSIF raw_badge = 'rank' THEN
    clean := 'rank';
  ELSIF raw_badge IN ('supporter', 'patron') THEN
    active_slug := app.active_supporter_tier_slug(actor);
    IF active_slug IS NULL THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('badge', 'unavailable'));
    END IF;
    clean := 'patreon:' || active_slug;
  ELSIF raw_badge LIKE 'patreon:%' THEN
    requested_slug := substr(raw_badge, 9);
    IF app.patreon_tier_rank(requested_slug) = 0 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('badge', 'invalid'));
    END IF;
    active_slug := app.active_supporter_tier_slug(actor);
    IF active_slug IS NULL OR app.patreon_tier_rank(active_slug) < app.patreon_tier_rank(requested_slug) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('badge', 'unavailable'));
    END IF;
    clean := 'patreon:' || requested_slug;
  ELSE
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('badge', 'invalid'));
  END IF;

  UPDATE app.profile SET selected_badge = clean WHERE account_id = actor;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('accountId', actor, 'selectedBadge', clean)
  );
END $$;

-- ---------------------------------------------------------------------------
-- 2. Own & public profile reads with badge, active supporter tier & highest rank
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_my_profile_art() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  current_profile app.profile;
  supporter_slug text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO current_profile FROM app.profile WHERE account_id = actor;
  IF current_profile.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  supporter_slug := app.active_supporter_tier_slug(actor);
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'cardArtProfile', app.profile_art_snapshot(current_profile),
      'supporter', supporter_slug IS NOT NULL,
      'supporterTier', supporter_slug,
      'selectedBadge', current_profile.selected_badge,
      'highestRank', app.highest_account_rank_json(actor)
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_public_profile_art(p_player uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  player app.account;
  current_profile app.profile;
  supporter_slug text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_player IS NULL OR p_player = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('player', 'unavailable'));
  END IF;
  SELECT * INTO player
  FROM app.account a
  WHERE a.id = p_player
    AND (a.id = actor OR a.state = 'active' OR EXISTS (SELECT 1 FROM app.social_thread_candidates(actor, statement_timestamp(), p_player)));
  IF player.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('player', 'unavailable'));
  END IF;
  IF player.state = 'active' THEN
    SELECT * INTO current_profile FROM app.profile WHERE account_id = player.id;
    supporter_slug := app.active_supporter_tier_slug(player.id);
  ELSE
    supporter_slug := NULL;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'viewerAccountId', actor,
      'person', jsonb_build_object(
        'id', player.id,
        'username', CASE WHEN player.state = 'deleted' THEN 'Deleted player' ELSE player.username END,
        'isDeleted', player.state = 'deleted'
      ),
      'cardArtProfile', app.profile_art_snapshot(current_profile),
      'supporter', supporter_slug IS NOT NULL,
      'supporterTier', supporter_slug,
      'selectedBadge', CASE WHEN player.state = 'active' THEN current_profile.selected_badge ELSE NULL END,
      'highestRank', CASE WHEN player.state = 'active' THEN app.highest_account_rank_json(player.id) ELSE NULL END
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 3. Player public summary & league leaderboard
-- ---------------------------------------------------------------------------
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
    count(*) FILTER (WHERE mr.outcome = 'winner' AND (ms.id = ANY(COALESCE(mr.winner_seat_ids, ARRAY[]::uuid[])) OR COALESCE(mr.winners_ref, '') LIKE '%' || ms.id::text || '%')),
    count(*) FILTER (WHERE mr.outcome = 'winner' AND NOT (ms.id = ANY(COALESCE(mr.winner_seat_ids, ARRAY[]::uuid[])) OR COALESCE(mr.winners_ref, '') LIKE '%' || ms.id::text || '%')),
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

CREATE OR REPLACE FUNCTION app.read_league_leaderboard(
  p_format uuid,
  p_season uuid,
  p_offset integer,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  eff_season uuid := p_season;
  eff_offset integer := GREATEST(COALESCE(p_offset, 0), 0);
  items jsonb;
  total_count bigint;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF eff_season IS NULL THEN
    eff_season := app.active_season_id();
  END IF;
  IF eff_season IS NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
      'seasonId', NULL, 'formatId', p_format, 'offset', eff_offset, 'total', 0, 'items', '[]'::jsonb
    ));
  END IF;

  SELECT count(*) INTO total_count
  FROM app.rank r
  JOIN app.account a ON a.id = r.account_id
  WHERE r.season_id = eff_season
    AND (p_format IS NULL OR r.format_id = p_format)
    AND a.state = 'active';

  WITH ranked AS (
    SELECT
      row_number() OVER (ORDER BY r.rating DESC, r.id ASC) AS pos,
      r.id,
      r.account_id,
      a.username,
      r.format_id,
      r.season_id,
      r.tier,
      app.rank_division_from_rating(r.tier, r.rating) AS division,
      r.rating,
      r.finalized,
      p.selected_badge,
      app.profile_art_snapshot(p) AS card_art,
      app.active_supporter_tier_slug(a.id) AS supporter_tier,
      COALESCE(rec.wins, 0) AS wins,
      COALESCE(rec.losses, 0) AS losses,
      COALESCE(rec.draws, 0) AS draws
    FROM app.rank r
    JOIN app.account a ON a.id = r.account_id
    LEFT JOIN app.profile p ON p.account_id = a.id
    LEFT JOIN LATERAL (
      SELECT
        count(*) FILTER (WHERE cr.win) AS wins,
        count(*) FILTER (WHERE NOT cr.win) AS losses,
        0::bigint AS draws
      FROM app.competitive_result cr
      WHERE cr.account_id = r.account_id
        AND cr.season_id = r.season_id
        AND cr.format_id = r.format_id
    ) rec ON true
    WHERE r.season_id = eff_season
      AND (p_format IS NULL OR r.format_id = p_format)
      AND a.state = 'active'
    ORDER BY r.rating DESC, r.id ASC
    OFFSET eff_offset
    LIMIT p_limit
  )
  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'rankPosition', pos,
    'id', id,
    'accountId', account_id,
    'username', username,
    'formatId', format_id,
    'seasonId', season_id,
    'tier', tier,
    'division', division,
    'rating', rating::text,
    'finalized', finalized,
    'selectedBadge', selected_badge,
    'cardArtProfile', card_art,
    'supporter', supporter_tier IS NOT NULL,
    'supporterTier', supporter_tier,
    'wins', wins,
    'losses', losses,
    'draws', draws
  ) ORDER BY pos), '[]'::jsonb)
  INTO items
  FROM ranked;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'seasonId', eff_season,
      'formatId', p_format,
      'offset', eff_offset,
      'total', total_count,
      'items', items
    )
  );
END $$;

-- ---------------------------------------------------------------------------
-- 4. Enriched room lobby & match seats (with per-format competitive rank!)
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION app.read_room_enriched(p_room uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  r app.room;
  fmt app.format;
  slots jsonb;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO r FROM app.room WHERE id = p_room;
  IF r.id IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.room_slot s WHERE s.room_id = p_room AND s.account_id = actor AND s.retired_at IS NULL
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('room', 'unavailable'));
  END IF;
  SELECT * INTO fmt FROM app.format WHERE id = r.format_id;

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'slotId', s.id,
    'seatIndex', s.seat_index,
    'controllerKind', s.controller_kind,
    'aiTier', CASE WHEN s.controller_kind = 'ai' THEN s.ai_tier ELSE NULL END,
    'accountId', s.account_id,
    'username', CASE WHEN a.state = 'deleted' THEN 'Deleted player' ELSE a.username END,
    'supporter', CASE WHEN a.id IS NOT NULL AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) IS NOT NULL ELSE false END,
    'supporterTier', CASE WHEN a.id IS NOT NULL AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) ELSE NULL END,
    'selectedBadge', CASE WHEN a.id IS NOT NULL AND a.state = 'active' THEN prof.selected_badge ELSE NULL END,
    'highestRank', CASE WHEN a.id IS NOT NULL AND a.state = 'active' THEN app.highest_account_rank_json(a.id) ELSE NULL END,
    'formatRank', CASE WHEN a.id IS NOT NULL AND a.state = 'active' THEN app.format_account_rank_json(a.id, r.format_id) ELSE NULL END,
    'cardArtProfile', CASE WHEN prof.id IS NOT NULL AND a.state = 'active' THEN app.profile_art_snapshot(prof) ELSE NULL END,
    'deckRevisionId', CASE
      WHEN s.controller_kind = 'human' AND s.account_id = actor THEN s.deck_revision_id
      WHEN r.mode = 'open' AND NOT r.competitive AND s.controller_kind = 'ai' AND (actor = r.host_id OR actor = s.sponsor_id) THEN s.deck_revision_id
      ELSE NULL
    END,
    'deckName', CASE
      WHEN s.deck_revision_id IS NULL THEN NULL
      WHEN s.controller_kind = 'human' AND s.account_id = actor THEN d.name
      WHEN r.mode = 'open' AND NOT r.competitive AND s.controller_kind = 'ai' AND (actor = r.host_id OR actor = s.sponsor_id) THEN d.name
      WHEN r.mode = 'open' AND NOT r.competitive AND r.share_host_decks AND d.account_id = r.host_id THEN d.name
      ELSE NULL
    END,
    'ready', s.ready,
    'teamRef', s.team_ref
  ) ORDER BY s.seat_index), '[]'::jsonb)
  INTO slots
  FROM app.room_slot s
  LEFT JOIN app.account a ON a.id = s.account_id
  LEFT JOIN app.profile prof ON prof.account_id = a.id
  LEFT JOIN app.deck_revision dr ON dr.id = s.deck_revision_id
  LEFT JOIN app.deck d ON d.id = dr.deck_id
  WHERE s.room_id = p_room AND s.retired_at IS NULL;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'room', jsonb_build_object(
        'id', r.id,
        'hostId', r.host_id,
        'formatId', r.format_id,
        'formatKey', fmt.key,
        'formatName', fmt.name,
        'profileId', r.profile_id,
        'mode', r.mode,
        'competitive', r.competitive,
        'visibility', r.visibility,
        'state', r.state,
        'revision', r.revision::text,
        'countdownAt', CASE WHEN r.countdown_at IS NOT NULL THEN to_char(r.countdown_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') ELSE NULL END,
        'aiDifficulty', COALESCE(r.ai_difficulty, 'standard'),
        'planechaseEnabled', r.planechase_enabled,
        'rangeOfInfluence', r.range_of_influence,
        'allowCustomCards', r.allow_custom_cards,
        'shareHostDecks', r.share_host_decks
      ),
      'slots', slots,
      'hostLentDecks', app.read_host_shared_decks(p_room)
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.read_match_seats(p_match uuid, p_after uuid, p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  m app.match;
  items jsonb;
  cursor_id uuid;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  IF p_match IS NULL OR p_match = '00000000-0000-0000-0000-000000000000'::uuid OR NOT app.can_read_match(p_match) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('match', 'unavailable'));
  END IF;

  SELECT * INTO m FROM app.match WHERE id = p_match;

  SELECT COALESCE(jsonb_agg(body ORDER BY id), '[]'::jsonb)
  INTO items
  FROM (
    SELECT
      s.id,
      jsonb_build_object(
        'id', s.id,
        'seatIndex', s.seat_index::text,
        'controllerKind', s.controller_kind,
        'person', CASE WHEN s.controller_kind = 'human' THEN jsonb_build_object(
          'id', a.id,
          'username', CASE WHEN a.state = 'deleted' THEN 'Deleted player' ELSE a.username END,
          'isDeleted', a.state = 'deleted'
        ) END,
        'clock', CASE WHEN c.id IS NOT NULL THEN jsonb_build_object(
          'remainingMs', c.remaining_ms::text,
          'revision', c.clock_revision::text,
          'policyRef', c.policy_ref,
          'paused', c.paused,
          'lastAccountedAt', c.last_accounted_at
        ) END,
        'cardArtProfile', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' AND prof.id IS NOT NULL THEN app.profile_art_snapshot(prof) ELSE NULL END,
        'selectedBadge', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN prof.selected_badge ELSE NULL END,
        'supporter', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) IS NOT NULL ELSE false END,
        'supporterTier', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.active_supporter_tier_slug(a.id) ELSE NULL END,
        'highestRank', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.highest_account_rank_json(a.id) ELSE NULL END,
        'formatRank', CASE WHEN s.controller_kind = 'human' AND a.state = 'active' THEN app.format_account_rank_json(a.id, m.format_id) ELSE NULL END
      ) AS body
    FROM app.match_seat s
    LEFT JOIN app.account a ON a.id = s.account_id
    LEFT JOIN app.profile prof ON prof.account_id = a.id
    LEFT JOIN app.match_clock c ON c.match_seat_id = s.id
    WHERE s.match_id = p_match
      AND (p_after IS NULL OR s.id > p_after)
    ORDER BY s.id
    LIMIT p_limit
  ) page;

  IF jsonb_array_length(items) = p_limit THEN
    cursor_id := (items->-1->>'id')::uuid;
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'matchId', p_match,
      'items', items,
      'nextCursor', cursor_id
    )
  );
END $$;

-- Lock down internal helper functions and grant execute strictly to authenticated RPC callers
REVOKE ALL ON FUNCTION
  app.patreon_tier_slug(text),
  app.patreon_tier_rank(text),
  app.active_supporter_tier_slug(uuid),
  app.rank_tier_order(text),
  app.rank_division_from_rating(text, numeric),
  app.active_season_id(),
  app.highest_account_rank_json(uuid),
  app.format_account_rank_json(uuid, uuid),
  app.set_my_profile_badge(text),
  app.read_my_profile_art(),
  app.read_public_profile_art(uuid),
  app.read_player_public_summary(uuid),
  app.read_league_leaderboard(uuid, uuid, integer, integer),
  app.read_room_enriched(uuid),
  app.read_match_seats(uuid, uuid, integer)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.set_my_profile_badge(text),
  app.read_my_profile_art(),
  app.read_public_profile_art(uuid),
  app.read_player_public_summary(uuid),
  app.read_league_leaderboard(uuid, uuid, integer, integer),
  app.read_room_enriched(uuid),
  app.read_match_seats(uuid, uuid, integer)
TO authenticated;

COMMIT;
