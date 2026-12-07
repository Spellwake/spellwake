-- Include newly launched sets in the Standard Limited (`current_play`) pool
-- as soon as their Spellwake Release Thursday (`released_at - 8 days` /
-- `global_release_date - 8`) has occurred by the event's `target_date` (`p_as_of`),
-- rather than waiting 8 extra days for paper `released_at`.

BEGIN;

CREATE OR REPLACE FUNCTION app.pick_weekly_limited_set(
  p_pool_mode text,
  p_week_idx integer,
  p_as_of date
) RETURNS text
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  picked_code text;
BEGIN
  IF p_pool_mode = 'chaos' THEN
    RETURN 'CHAOS';
  ELSIF p_pool_mode = 'current_play' THEN
    -- Random set from the 10 most recent flagship Standard play_booster expansions
    -- whose Spellwake Release Thursday (released_at - 8 days) has occurred on or before p_as_of.
    SELECT code INTO picked_code
    FROM (
      SELECT upper(cs.code) AS code
      FROM app.card_set cs
      WHERE cs.set_type = 'expansion'
        AND cs.released_at IS NOT NULL
        AND (
          (cs.released_at - interval '8 days')::date <= p_as_of
          OR EXISTS (
            SELECT 1 FROM app.automated_release_schedule r
            WHERE upper(r.set_code) = upper(cs.code)
              AND (r.global_release_date - 8) <= p_as_of
          )
        )
        AND EXISTS (
          SELECT 1 FROM app.sealed_product sp
          WHERE upper(sp.set_code) = upper(cs.code)
            AND sp.active = true
            AND NOT sp.is_container
            AND sp.product_line = 'play_booster'
        )
      ORDER BY cs.released_at DESC
      LIMIT 10
    ) recent_ten
    ORDER BY md5('pool-play:' || p_week_idx::text || ':' || code)
    LIMIT 1;
    RETURN coalesce(picked_code, 'FDN');
  ELSIF p_pool_mode = 'flashback_draft' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core', 'masters')
      AND cs.released_at IS NOT NULL
      AND cs.released_at < (p_as_of - interval '3 years')
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY md5('pool-flashback:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'KTK');
  ELSIF p_pool_mode = 'historical' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE cs.set_type IN ('expansion', 'core')
      AND cs.released_at IS NOT NULL
      AND cs.released_at <= date '2005-12-31'
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line = 'draft_booster'
      )
    ORDER BY md5('pool-historical:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'RAV');
  ELSIF p_pool_mode = 'weird' THEN
    SELECT upper(cs.code) INTO picked_code
    FROM app.card_set cs
    WHERE (
      cs.set_type = 'funny'
      OR upper(cs.code) IN ('CNS', 'CN2', 'BBD', 'MB1', 'MB2', 'MBC', 'JMP', 'J22', 'J25', 'LEA', 'LEB', '2ED')
    )
      AND EXISTS (
        SELECT 1 FROM app.sealed_product sp
        WHERE upper(sp.set_code) = upper(cs.code)
          AND sp.active = true
          AND NOT sp.is_container
          AND sp.product_line IN ('draft_booster', 'play_booster')
      )
    ORDER BY md5('pool-weird:' || p_week_idx::text || ':' || upper(cs.code))
    LIMIT 1;
    RETURN coalesce(picked_code, 'UNF');
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.pick_weekly_limited_set(text, integer, date)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
