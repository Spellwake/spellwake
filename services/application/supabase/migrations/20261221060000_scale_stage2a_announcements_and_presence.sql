-- Stage 2A scalability migration:
-- 1. Eliminate full-table scans of app.card_definition inside app.announcement_reveal
--    caused by `(d.oracle_ref = item->>'oracle' OR (item->>'oracle' IS NULL AND lower(d.name) = ...))`
--    by splitting into indexed CASE branches + adding card_definition_oracle_ref_idx.
-- 2. Enable HOT updates on app.account_presence (fillfactor = 50) and skip redundant
--    heap/WAL writes in app.report_my_presence when the same status was written <25s ago.

BEGIN;

CREATE INDEX IF NOT EXISTS card_definition_oracle_ref_idx
  ON app.card_definition (oracle_ref)
  WHERE oracle_ref IS NOT NULL;

CREATE OR REPLACE FUNCTION app.announcement_reveal(a app.system_announcement)
RETURNS jsonb
LANGUAGE plpgsql
STABLE SECURITY INVOKER
SET search_path = ''
AS $$
DECLARE
  items jsonb := a.subjects;
  result jsonb;
BEGIN
  IF a.event_key LIKE 'crucible:%' OR a.event_key LIKE 'effective:%' THEN
    SELECT CASE
             WHEN r.kind = 'season_reveal'
              AND r.effective_at <= statement_timestamp()
              AND preview.subjects <> '[]'
             THEN preview.subjects
             ELSE app.crucible_reveal_subjects(r)
           END
    INTO items
    FROM app.crucible_scheduled_release r
    LEFT JOIN app.system_announcement preview
      ON preview.event_key = 'crucible:' || r.release_key
    WHERE r.release_key = split_part(a.event_key, ':', 2)
      AND r.canceled_at IS NULL
      AND r.notify_players
      AND r.publish_at <= statement_timestamp();
  END IF;

  SELECT jsonb_agg(
    jsonb_build_object(
      'action', item->>'action',
      'name', coalesce(s.name, item->>'name'),
      'code', item->>'code',
      'printingId', CASE
        WHEN item ? 'code' THEN
          substring(s.key_art_url FROM '/([0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12})\.jpg')
        WHEN item->>'printingId' ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' THEN
          item->>'printingId'
        WHEN item->>'oracle' IS NOT NULL THEN (
          SELECT substr(p.external_printing_ref, 10)
          FROM app.card_definition d
          JOIN app.printing p ON p.definition_id = d.id
          JOIN app.card_set ps ON ps.id = p.set_id
          WHERE d.oracle_ref = item->>'oracle'
            AND p.external_printing_ref ~ '^scryfall:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
          ORDER BY (p.language = 'en') DESC,
                   (ps.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')) DESC,
                   (p.finish = 'nonfoil') DESC,
                   ps.released_at DESC NULLS LAST,
                   length(p.collector_number),
                   p.collector_number,
                   p.id
          LIMIT 1
        )
        ELSE (
          SELECT substr(p.external_printing_ref, 10)
          FROM app.card_definition d
          JOIN app.printing p ON p.definition_id = d.id
          JOIN app.card_set ps ON ps.id = p.set_id
          WHERE lower(d.name) = lower(item->>'name')
            AND p.external_printing_ref ~ '^scryfall:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
          ORDER BY (p.language = 'en') DESC,
                   (ps.set_type IN ('expansion', 'core', 'masters', 'draft_innovation')) DESC,
                   (p.finish = 'nonfoil') DESC,
                   ps.released_at DESC NULLS LAST,
                   length(p.collector_number),
                   p.collector_number,
                   p.id
          LIMIT 1
        )
      END
    ) ORDER BY pos
  )
  INTO result
  FROM jsonb_array_elements(items) WITH ORDINALITY AS x(item, pos)
  LEFT JOIN app.card_set s ON s.code = item->>'code'
  WHERE pos <= 100;

  RETURN jsonb_build_object(
    'items', coalesce(result, '[]'),
    'summaryInItems', (a.event_key LIKE 'legality:%' OR a.event_key LIKE 'membership:%')
                      AND jsonb_array_length(a.subjects) BETWEEN 1 AND 100,
    'brackets', a.event_key = 'commander:2026-12-14'
  );
END $$;

REVOKE ALL ON FUNCTION app.announcement_reveal(app.system_announcement)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

ALTER TABLE app.account_presence SET (fillfactor = 50);

CREATE OR REPLACE FUNCTION app.report_my_presence(p_status text)
RETURNS jsonb
LANGUAGE plpgsql
VOLATILE SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  evaluated timestamptz := statement_timestamp();
BEGIN
  IF p_status IS NULL OR p_status NOT IN ('online', 'away', 'offline') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('status', 'invalid'));
  END IF;
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_status = 'offline' THEN
    DELETE FROM app.account_presence WHERE account_id = actor;
  ELSE
    INSERT INTO app.account_presence (account_id, status, updated_at)
    VALUES (actor, p_status, evaluated)
    ON CONFLICT (account_id) DO UPDATE
      SET status = EXCLUDED.status,
          updated_at = EXCLUDED.updated_at
      WHERE app.account_presence.status IS DISTINCT FROM EXCLUDED.status
         OR app.account_presence.updated_at < evaluated - interval '25 seconds';
  END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('accountId', actor, 'status', p_status)
  );
END $$;

REVOKE ALL ON FUNCTION app.report_my_presence(text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.report_my_presence(text) TO authenticated;

COMMIT;
