-- Restore match admission gating (`started_at` + `accepted_release_id`) in
-- `app.can_read_match` and narrow `table_profile_revision` authenticated reads
-- to the `(id, key)` columns queried by `GET /v1/events/{id}`.
BEGIN;

CREATE OR REPLACE FUNCTION app.can_read_match(p_match uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT app.current_account_id() IS NOT NULL
    AND EXISTS (
      SELECT 1
      FROM app.match adm
      WHERE adm.id = p_match
        AND adm.started_at IS NOT NULL
        AND adm.accepted_release_id IS NOT NULL
    )
    AND (
      -- Seated human participant
      EXISTS (
        SELECT 1
        FROM app.match_seat seat
        WHERE seat.match_id = p_match
          AND seat.controller_kind = 'human'
          AND seat.account_id = app.current_account_id()
      )
      -- Non-seated Spectator Host of the owning unified event
      OR EXISTS (
        SELECT 1
        FROM app.match m
        JOIN app.event e ON e.id = m.event_id
        WHERE m.id = p_match
          AND e.host_account_id = app.current_account_id()
          AND e.host_is_spectator
          AND NOT EXISTS (
            SELECT 1 FROM app.match_seat ms
            WHERE ms.match_id = m.id
              AND app.current_account_id() IN (ms.account_id, ms.sponsor_id)
          )
      )
      -- Host of a non-competitive all-AI match
      OR EXISTS (
        SELECT 1
        FROM app.match m
        WHERE m.id = p_match
          AND NOT m.competitive
          AND m.host_id = app.current_account_id()
          AND EXISTS (
            SELECT 1 FROM app.match_seat ms
            WHERE ms.match_id = m.id AND ms.controller_kind = 'ai'
          )
          AND NOT EXISTS (
            SELECT 1 FROM app.match_seat ms
            WHERE ms.match_id = m.id AND ms.controller_kind = 'human'
          )
      )
      -- Non-participant viewer authorized by match spectator policy
      OR EXISTS (
        SELECT 1
        FROM app.match_spectator_policy pol
        WHERE pol.match_id = p_match
          AND pol.allow_spectators
          AND NOT EXISTS (
            SELECT 1 FROM app.match_seat ms
            WHERE ms.match_id = p_match
              AND app.current_account_id() IN (ms.account_id, ms.sponsor_id)
          )
      )
    );
$$;

REVOKE SELECT ON app.table_profile_revision FROM authenticated;
GRANT SELECT (id, key) ON app.table_profile_revision TO authenticated;

COMMIT;
