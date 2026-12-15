-- Zero-leak private scheduled Crucible format releases (B&R drops, watchlist updates,
-- season reveals, and announcements), fast Postgres Crucible legality publishing,
-- automatic in-app player notifications, and 1-minute pg_cron wake trigger.
BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Private scheduled release table (service_role / SECURITY DEFINER only)
-- ---------------------------------------------------------------------------
CREATE TABLE app.crucible_scheduled_release (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  release_key text NOT NULL UNIQUE CHECK (release_key ~ '^[a-z0-9][a-z0-9_-]{2,80}$'),
  kind text NOT NULL CHECK (kind IN ('ban_update', 'watchlist_update', 'season_reveal', 'announcement')),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  summary text NOT NULL CHECK (length(btrim(summary)) BETWEEN 1 AND 2000),
  printing_id uuid,
  publish_at timestamptz NOT NULL,
  effective_at timestamptz NOT NULL,
  payload jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(payload) = 'object'),
  notify_players boolean NOT NULL DEFAULT true,
  published_notified_at timestamptz,
  legality_synced_at timestamptz,
  canceled_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (effective_at >= publish_at),
  CHECK (isfinite(publish_at) AND isfinite(effective_at))
);

CREATE INDEX crucible_scheduled_release_due_idx
  ON app.crucible_scheduled_release (publish_at, effective_at)
  WHERE canceled_at IS NULL;

ALTER TABLE app.crucible_scheduled_release ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.crucible_scheduled_release FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.crucible_scheduled_release
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.crucible_scheduled_release TO service_role;

-- ---------------------------------------------------------------------------
-- 2. Operator CRUD & public-safe published-only read RPCs
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.upsert_crucible_scheduled_release(
  p_release_key text,
  p_kind text,
  p_title text,
  p_summary text,
  p_printing_id uuid,
  p_publish_at timestamptz,
  p_effective_at timestamptz,
  p_payload jsonb,
  p_notify_players boolean
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_key text := lower(btrim(coalesce(p_release_key, '')));
  v_kind text := lower(btrim(coalesce(p_kind, '')));
  v_title text := btrim(coalesce(p_title, ''));
  v_summary text := btrim(coalesce(p_summary, ''));
  v_effective timestamptz := coalesce(p_effective_at, p_publish_at);
  v_payload jsonb := coalesce(p_payload, '{}'::jsonb);
  v_notify boolean := coalesce(p_notify_players, true);
  v_existing app.crucible_scheduled_release;
  v_saved app.crucible_scheduled_release;
BEGIN
  IF v_key !~ '^[a-z0-9][a-z0-9_-]{2,80}$' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('releaseKey', 'invalid'));
  END IF;
  IF v_kind NOT IN ('ban_update', 'watchlist_update', 'season_reveal', 'announcement') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('kind', 'invalid'));
  END IF;
  IF length(v_title) < 1 OR length(v_title) > 160 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('title', 'invalid'));
  END IF;
  IF length(v_summary) < 1 OR length(v_summary) > 2000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('summary', 'invalid'));
  END IF;
  IF p_publish_at IS NULL OR NOT isfinite(p_publish_at) OR NOT isfinite(v_effective) OR v_effective < p_publish_at THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('effectiveAt', 'invalid'));
  END IF;
  IF jsonb_typeof(v_payload) <> 'object' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('payload', 'invalid'));
  END IF;

  SELECT * INTO v_existing
  FROM app.crucible_scheduled_release
  WHERE release_key = v_key
  FOR UPDATE;

  IF FOUND AND v_existing.canceled_at IS NULL AND v_existing.publish_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('releaseKey', 'already_published'));
  END IF;

  INSERT INTO app.crucible_scheduled_release (
    release_key, kind, title, summary, printing_id,
    publish_at, effective_at, payload, notify_players,
    published_notified_at, legality_synced_at, canceled_at, updated_at
  )
  VALUES (
    v_key, v_kind, v_title, v_summary, p_printing_id,
    p_publish_at, v_effective, v_payload, v_notify,
    NULL, NULL, NULL, clock_timestamp()
  )
  ON CONFLICT (release_key) DO UPDATE SET
    kind = EXCLUDED.kind,
    title = EXCLUDED.title,
    summary = EXCLUDED.summary,
    printing_id = EXCLUDED.printing_id,
    publish_at = EXCLUDED.publish_at,
    effective_at = EXCLUDED.effective_at,
    payload = EXCLUDED.payload,
    notify_players = EXCLUDED.notify_players,
    published_notified_at = NULL,
    legality_synced_at = NULL,
    canceled_at = NULL,
    updated_at = clock_timestamp()
  RETURNING * INTO v_saved;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'id', v_saved.id,
      'releaseKey', v_saved.release_key,
      'kind', v_saved.kind,
      'title', v_saved.title,
      'summary', v_saved.summary,
      'printingId', v_saved.printing_id,
      'publishAt', to_char(v_saved.publish_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
      'effectiveAt', to_char(v_saved.effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
      'payload', v_saved.payload,
      'notifyPlayers', v_saved.notify_players,
      'published', (v_saved.publish_at <= clock_timestamp())
    )
  );
END $$;

CREATE FUNCTION app.cancel_crucible_scheduled_release(p_release_key text) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_key text := lower(btrim(coalesce(p_release_key, '')));
  v_row app.crucible_scheduled_release;
BEGIN
  SELECT * INTO v_row
  FROM app.crucible_scheduled_release
  WHERE release_key = v_key
  FOR UPDATE;

  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('releaseKey', 'not_found'));
  END IF;

  IF v_row.canceled_at IS NOT NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('releaseKey', v_key, 'canceled', true));
  END IF;

  IF v_row.publish_at <= clock_timestamp() THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('releaseKey', 'already_published'));
  END IF;

  UPDATE app.crucible_scheduled_release
  SET canceled_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE id = v_row.id;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('releaseKey', v_key, 'canceled', true));
END $$;

CREATE FUNCTION app.list_crucible_scheduled_releases(p_include_canceled boolean DEFAULT false) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'id', r.id,
        'releaseKey', r.release_key,
        'kind', r.kind,
        'title', r.title,
        'summary', r.summary,
        'printingId', r.printing_id,
        'publishAt', to_char(r.publish_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'effectiveAt', to_char(r.effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'payload', r.payload,
        'notifyPlayers', r.notify_players,
        'published', (r.canceled_at IS NULL AND r.publish_at <= clock_timestamp()),
        'publishedNotifiedAt', CASE WHEN r.published_notified_at IS NOT NULL THEN to_char(r.published_notified_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') ELSE NULL END,
        'legalitySyncedAt', CASE WHEN r.legality_synced_at IS NOT NULL THEN to_char(r.legality_synced_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') ELSE NULL END,
        'canceledAt', CASE WHEN r.canceled_at IS NOT NULL THEN to_char(r.canceled_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"') ELSE NULL END
      )
      ORDER BY r.publish_at ASC, r.id ASC
    ),
    '[]'::jsonb
  )
  FROM app.crucible_scheduled_release r
  WHERE coalesce(p_include_canceled, false) OR r.canceled_at IS NULL;
$$;

-- Strictly returns ONLY published (publish_at <= now), non-canceled rows so unpublished
-- releases can never leak into GET /v1/formats/crucible or spellwake.com/crucible.
CREATE FUNCTION app.read_published_crucible_releases() RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT coalesce(
    jsonb_agg(
      jsonb_build_object(
        'releaseKey', r.release_key,
        'kind', r.kind,
        'title', r.title,
        'summary', r.summary,
        'printingId', r.printing_id,
        'publishAt', to_char(r.publish_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'effectiveAt', to_char(r.effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"'),
        'payload', r.payload
      )
      ORDER BY r.publish_at ASC, r.id ASC
    ),
    '[]'::jsonb
  )
  FROM app.crucible_scheduled_release r
  WHERE r.canceled_at IS NULL
    AND r.publish_at <= clock_timestamp();
$$;

-- ---------------------------------------------------------------------------
-- 3. In-app player notification fan-out on publish_at
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.dispatch_due_crucible_release_notifications() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_rel app.crucible_scheduled_release;
  v_crucible_fmt uuid;
  v_banned_norms text[];
  v_base_body text;
  v_affected_body text;
  v_releases_processed integer := 0;
  v_notifications_inserted integer := 0;
  v_row_count integer := 0;
BEGIN
  SELECT id INTO v_crucible_fmt FROM app.format WHERE key = 'crucible' LIMIT 1;

  FOR v_rel IN
    SELECT *
    FROM app.crucible_scheduled_release
    WHERE canceled_at IS NULL
      AND publish_at <= clock_timestamp()
      AND published_notified_at IS NULL
    ORDER BY publish_at ASC, id ASC
    FOR UPDATE SKIP LOCKED
  LOOP
    IF v_rel.notify_players THEN
      v_base_body := left('Crucible — ' || v_rel.title || ': ' || v_rel.summary, 280);

      SELECT coalesce(array_agg(DISTINCT app.normalize_card_lookup_name(elem->>'cardName')), ARRAY[]::text[])
      INTO v_banned_norms
      FROM jsonb_array_elements(coalesce(v_rel.payload->'addBans', '[]'::jsonb)) AS elem
      WHERE coalesce(elem->>'cardName', '') <> '';

      v_affected_body := left(
        'Crucible — ' || v_rel.title || ': One of your Crucible decks contains a newly banned card. ' || v_rel.summary,
        280
      );

      INSERT INTO app.notification (recipient_id, source_kind, source_ref, body)
      SELECT
        a.id,
        'crucible_update',
        v_rel.release_key,
        CASE
          WHEN v_crucible_fmt IS NOT NULL
               AND cardinality(v_banned_norms) > 0
               AND EXISTS (
                 SELECT 1
                 FROM app.deck d
                 JOIN app.deck_entry e ON e.revision_id = d.current_revision_id
                 JOIN app.card_definition cd ON cd.id = e.definition_id
                 WHERE d.account_id = a.id
                   AND d.format_id = v_crucible_fmt
                   AND app.normalize_card_lookup_name(cd.name) = ANY(v_banned_norms)
               )
          THEN v_affected_body
          ELSE v_base_body
        END
      FROM app.account a
      WHERE a.state = 'active'
      ON CONFLICT (recipient_id, source_kind, source_ref) DO NOTHING;

      GET DIAGNOSTICS v_row_count = ROW_COUNT;
      v_notifications_inserted := v_notifications_inserted + v_row_count;
    END IF;

    UPDATE app.crucible_scheduled_release
    SET published_notified_at = clock_timestamp(),
        updated_at = clock_timestamp()
    WHERE id = v_rel.id;

    v_releases_processed := v_releases_processed + 1;
  END LOOP;

  RETURN jsonb_build_object(
    'releasesProcessed', v_releases_processed,
    'notificationsInserted', v_notifications_inserted
  );
END $$;

-- ---------------------------------------------------------------------------
-- 4. Fast Postgres Crucible legality publish (no 20s Scryfall download needed)
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.publish_crucible_legality(
  p_source_ref text,
  p_set_codes text[],
  p_banned_names text[]
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_source_ref text := btrim(coalesce(p_source_ref, ''));
  v_crucible_fmt uuid;
  v_latest_rev uuid;
  v_latest_ref text;
  v_target_rev uuid;
  v_upper_sets text[];
  v_banned_norms text[];
  v_legal_count integer := 0;
  v_banned_count integer := 0;
  v_ai_reconciled jsonb := NULL;
BEGIN
  IF v_source_ref = '' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'source_ref required';
  END IF;

  SELECT id INTO v_crucible_fmt FROM app.format WHERE key = 'crucible' LIMIT 1;
  IF v_crucible_fmt IS NULL THEN
    RETURN jsonb_build_object('skipped', true, 'reason', 'crucible_format_missing');
  END IF;

  SELECT lr.id, lr.source_ref INTO v_latest_rev, v_latest_ref
  FROM app.legality_revision lr
  WHERE EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id)
  ORDER BY lr.effective_at DESC, lr.imported_at DESC, lr.id DESC
  LIMIT 1;

  IF v_latest_rev IS NULL THEN
    RETURN jsonb_build_object('skipped', true, 'reason', 'no_base_legality_revision');
  END IF;

  IF v_latest_ref = v_source_ref THEN
    RETURN jsonb_build_object(
      'skipped', true,
      'reason', 'already_published',
      'revisionId', v_latest_rev,
      'sourceRef', v_source_ref
    );
  END IF;

  SELECT coalesce(array_agg(DISTINCT upper(btrim(code))), ARRAY[]::text[])
  INTO v_upper_sets
  FROM unnest(coalesce(p_set_codes, ARRAY[]::text[])) AS code
  WHERE btrim(code) <> '';

  SELECT coalesce(array_agg(DISTINCT app.normalize_card_lookup_name(n)), ARRAY[]::text[])
  INTO v_banned_norms
  FROM unnest(coalesce(p_banned_names, ARRAY[]::text[])) AS n
  WHERE btrim(n) <> '';

  PERFORM set_config('statement_timeout', '120000', true);

  INSERT INTO app.legality_revision (source_ref, effective_at, imported_at)
  VALUES (v_source_ref, statement_timestamp(), statement_timestamp())
  RETURNING id INTO v_target_rev;

  -- Copy all non-Crucible formats verbatim from the latest revision.
  INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
  SELECT cl.definition_id, cl.format_id, v_target_rev, cl.status
  FROM app.card_legality cl
  WHERE cl.legality_revision_id = v_latest_rev
    AND cl.format_id <> v_crucible_fmt
  ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;

  -- Preserve format card points (e.g., Canadian Highlander) verbatim.
  INSERT INTO app.format_card_points (format_id, legality_revision_id, definition_id, points)
  SELECT fcp.format_id, v_target_rev, fcp.definition_id, fcp.points
  FROM app.format_card_points fcp
  WHERE fcp.legality_revision_id = v_latest_rev
  ON CONFLICT (format_id, legality_revision_id, definition_id) DO NOTHING;

  -- Publish fresh Crucible legality for the active set pool and banlist.
  INSERT INTO app.card_legality (definition_id, format_id, legality_revision_id, status)
  SELECT DISTINCT
    d.id,
    v_crucible_fmt,
    v_target_rev,
    CASE
      WHEN app.normalize_card_lookup_name(d.name) = ANY(v_banned_norms) THEN 'banned'
      ELSE 'legal'
    END AS status
  FROM app.printing p
  JOIN app.card_set cs ON cs.id = p.set_id
  JOIN app.card_definition d ON d.id = p.definition_id
  WHERE upper(coalesce(cs.code, '')) = ANY(v_upper_sets)
    AND coalesce(d.type_line, '') NOT IN ('Card', 'Card // Card', '')
    AND coalesce(d.type_line, '') NOT LIKE 'Token %'
    AND coalesce(d.type_line, '') NOT LIKE 'Emblem%'
    AND coalesce(d.type_line, '') NOT LIKE 'Plane — %'
    AND coalesce(d.type_line, '') NOT LIKE 'Phenomenon%'
    AND coalesce(d.type_line, '') NOT LIKE 'Scheme%'
    AND coalesce(d.type_line, '') NOT LIKE 'Vanguard%'
  ON CONFLICT (definition_id, format_id, legality_revision_id) DO NOTHING;

  SELECT
    count(*) FILTER (WHERE status = 'legal')::integer,
    count(*) FILTER (WHERE status = 'banned')::integer
  INTO v_legal_count, v_banned_count
  FROM app.card_legality
  WHERE legality_revision_id = v_target_rev
    AND format_id = v_crucible_fmt;

  IF to_regprocedure('app.reconcile_ai_system_pool_legality()') IS NOT NULL THEN
    v_ai_reconciled := app.reconcile_ai_system_pool_legality();
  END IF;

  RETURN jsonb_build_object(
    'skipped', false,
    'revisionId', v_target_rev,
    'sourceRef', v_source_ref,
    'legalCount', v_legal_count,
    'bannedCount', v_banned_count,
    'aiReconciled', v_ai_reconciled
  );
END $$;

CREATE FUNCTION app.mark_crucible_releases_legality_synced(p_release_keys text[]) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_updated integer := 0;
BEGIN
  UPDATE app.crucible_scheduled_release
  SET legality_synced_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE canceled_at IS NULL
    AND effective_at <= clock_timestamp()
    AND legality_synced_at IS NULL
    AND (
      p_release_keys IS NULL
      OR cardinality(p_release_keys) = 0
      OR release_key = ANY(p_release_keys)
    );
  GET DIAGNOSTICS v_updated = ROW_COUNT;
  RETURN v_updated;
END $$;

-- ---------------------------------------------------------------------------
-- 5. Minutely pg_cron sweep (zero-cost no-op unless a release just came due)
-- ---------------------------------------------------------------------------
CREATE FUNCTION app.sweep_due_crucible_releases() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_has_due_notify boolean;
  v_has_due_legality boolean;
  v_notify_result jsonb := jsonb_build_object('releasesProcessed', 0, 'notificationsInserted', 0);
  v_wake_id bigint := NULL;
BEGIN
  SELECT EXISTS (
    SELECT 1 FROM app.crucible_scheduled_release
    WHERE canceled_at IS NULL
      AND publish_at <= clock_timestamp()
      AND published_notified_at IS NULL
  ) INTO v_has_due_notify;

  -- Non-legality releases (announcement / watchlist_update) never need a legality revision.
  UPDATE app.crucible_scheduled_release
  SET legality_synced_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE canceled_at IS NULL
    AND effective_at <= clock_timestamp()
    AND legality_synced_at IS NULL
    AND kind IN ('announcement', 'watchlist_update');

  SELECT EXISTS (
    SELECT 1 FROM app.crucible_scheduled_release
    WHERE canceled_at IS NULL
      AND effective_at <= clock_timestamp()
      AND legality_synced_at IS NULL
      AND kind IN ('ban_update', 'season_reveal')
  ) INTO v_has_due_legality;

  IF NOT v_has_due_notify AND NOT v_has_due_legality THEN
    RETURN jsonb_build_object('idle', true);
  END IF;

  IF v_has_due_notify THEN
    v_notify_result := app.dispatch_due_crucible_release_notifications();
  END IF;

  IF v_has_due_legality AND to_regprocedure('app.enqueue_automation_sync_wake(text[])') IS NOT NULL THEN
    v_wake_id := app.enqueue_automation_sync_wake(ARRAY['crucible_releases']);
  END IF;

  RETURN jsonb_build_object(
    'idle', false,
    'notifications', v_notify_result,
    'wakeRequestId', v_wake_id
  );
END $$;

REVOKE ALL ON FUNCTION
  app.upsert_crucible_scheduled_release(text, text, text, text, uuid, timestamptz, timestamptz, jsonb, boolean),
  app.cancel_crucible_scheduled_release(text),
  app.list_crucible_scheduled_releases(boolean),
  app.read_published_crucible_releases(),
  app.dispatch_due_crucible_release_notifications(),
  app.publish_crucible_legality(text, text[], text[]),
  app.mark_crucible_releases_legality_synced(text[]),
  app.sweep_due_crucible_releases()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.upsert_crucible_scheduled_release(text, text, text, text, uuid, timestamptz, timestamptz, jsonb, boolean),
  app.cancel_crucible_scheduled_release(text),
  app.list_crucible_scheduled_releases(boolean),
  app.read_published_crucible_releases(),
  app.dispatch_due_crucible_release_notifications(),
  app.publish_crucible_legality(text, text[], text[]),
  app.mark_crucible_releases_legality_synced(text[]),
  app.sweep_due_crucible_releases()
TO service_role;

DO $schedule_crucible_releases$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-crucible-releases-minutely',
      '* * * * *',
      $cmd$SELECT app.sweep_due_crucible_releases();$cmd$
    );
  END IF;
END $schedule_crucible_releases$;

NOTIFY pgrst, 'reload schema';
COMMIT;
