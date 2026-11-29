-- Zero-Upkeep Platform Automation, Unified Supabase pg_cron Scheduler,
-- Commander Bracket Manifest, Judge Rulings, Hidden AI system_pool,
-- Quarterly 7-Slot 1/m Approval Ballot & Ranked Watermark Reconciliation.
BEGIN;

-- 1. Seed Penny Dreadful paper format (completes Scryfall paper format coverage).
INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES ('penny', 'Penny Dreadful', 1, 0)
ON CONFLICT (key) DO NOTHING;

-- 2. Additive catalogue metadata columns for zero-upkeep new-set visuals, DFCs, foils, and filters.
ALTER TABLE app.card_set
  ADD COLUMN IF NOT EXISTS code text,
  ADD COLUMN IF NOT EXISTS set_type text,
  ADD COLUMN IF NOT EXISTS released_at date,
  ADD COLUMN IF NOT EXISTS key_art_url text,
  ADD COLUMN IF NOT EXISTS icon_svg_url text;

ALTER TABLE app.card_definition
  ADD COLUMN IF NOT EXISTS type_line text,
  ADD COLUMN IF NOT EXISTS mana_value numeric(10,2),
  ADD COLUMN IF NOT EXISTS colors text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS color_identity text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS oracle_tags text[] NOT NULL DEFAULT ARRAY[]::text[];

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS promo_types text[] NOT NULL DEFAULT ARRAY[]::text[],
  ADD COLUMN IF NOT EXISTS border_color text,
  ADD COLUMN IF NOT EXISTS layout text,
  ADD COLUMN IF NOT EXISTS square_corners boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS back_image_ref text;

GRANT SELECT (code, set_type, released_at, key_art_url, icon_svg_url)
  ON app.card_set TO authenticated;
GRANT SELECT (type_line, mana_value, colors, color_identity, oracle_tags)
  ON app.card_definition TO authenticated;
GRANT SELECT (promo_types, border_color, layout, square_corners, back_image_ref)
  ON app.printing TO authenticated;

-- 3. Official Scryfall judge rulings synced every 6 hours.
CREATE TABLE app.card_ruling (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  definition_id uuid NOT NULL REFERENCES app.card_definition(id) ON DELETE CASCADE,
  source text NOT NULL CHECK (source IN ('wotc', 'scryfall')),
  published_at date NOT NULL,
  comment text NOT NULL CHECK (length(btrim(comment)) BETWEEN 1 AND 8192),
  comment_sha256 text NOT NULL CHECK (comment_sha256 ~ '^[0-9a-f]{64}$'),
  synced_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  UNIQUE (definition_id, source, published_at, comment_sha256)
);

CREATE INDEX card_ruling_definition_published_idx
  ON app.card_ruling (definition_id, published_at DESC);

ALTER TABLE app.card_ruling ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.card_ruling FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.card_ruling FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (id, definition_id, source, published_at, comment, synced_at)
  ON app.card_ruling TO authenticated;
GRANT SELECT ON app.card_ruling TO service_role;

CREATE POLICY authenticated_card_ruling_read ON app.card_ruling
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- 4. Versioned Commander Bracket rule manifest (Scryfall oracle_tags + Commander Spellbook combos).
CREATE TABLE app.commander_bracket_manifest (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  source_digest text NOT NULL UNIQUE CHECK (source_digest ~ '^sha256:[0-9a-f]{64}$'),
  mld_card_names text[] NOT NULL DEFAULT ARRAY[]::text[],
  extra_turn_card_names text[] NOT NULL DEFAULT ARRAY[]::text[],
  nonland_tutor_card_names text[] NOT NULL DEFAULT ARRAY[]::text[],
  two_card_combos jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(two_card_combos) = 'array'),
  game_changer_count integer NOT NULL DEFAULT 0 CHECK (game_changer_count >= 0),
  scryfall_tags_updated_at timestamptz,
  spellbook_updated_at timestamptz,
  published_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

CREATE INDEX commander_bracket_manifest_published_idx
  ON app.commander_bracket_manifest (published_at DESC);

ALTER TABLE app.commander_bracket_manifest ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.commander_bracket_manifest FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.commander_bracket_manifest FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (
  id, source_digest, mld_card_names, extra_turn_card_names, nonland_tutor_card_names,
  two_card_combos, game_changer_count, scryfall_tags_updated_at, spellbook_updated_at, published_at
) ON app.commander_bracket_manifest TO authenticated;
GRANT SELECT ON app.commander_bracket_manifest TO service_role;

CREATE POLICY authenticated_commander_bracket_manifest_read ON app.commander_bracket_manifest
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

CREATE TRIGGER commander_bracket_manifest_history
  BEFORE UPDATE OR DELETE ON app.commander_bracket_manifest
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();

CREATE FUNCTION app.read_active_commander_bracket_manifest() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  row_data app.commander_bracket_manifest;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO row_data
  FROM app.commander_bracket_manifest
  ORDER BY published_at DESC, id DESC
  LIMIT 1;

  IF row_data.id IS NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('manifest', NULL));
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'manifest', jsonb_build_object(
        'id', row_data.id,
        'sourceDigest', row_data.source_digest,
        'mldCardNames', to_jsonb(row_data.mld_card_names),
        'extraTurnCardNames', to_jsonb(row_data.extra_turn_card_names),
        'nonlandTutorCardNames', to_jsonb(row_data.nonland_tutor_card_names),
        'twoCardCombos', row_data.two_card_combos,
        'gameChangerCount', row_data.game_changer_count,
        'publishedAt', to_char(row_data.published_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
      )
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_active_commander_bracket_manifest()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_active_commander_bracket_manifest() TO authenticated;

-- 5. Authenticated read RPC for the active synced Canadian Highlander points manifest.
CREATE FUNCTION app.read_active_canlander_points() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  session_check jsonb;
  sync_row app.canlander_points_sync_run;
  entries jsonb;
BEGIN
  IF actor IS NULL THEN
    session_check := app.read_current_session();
    IF session_check->>'status' = 'fail' THEN
      RETURN session_check;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT * INTO sync_row
  FROM app.canlander_points_sync_run
  WHERE status = 'published' AND legality_revision_id IS NOT NULL
  ORDER BY checked_at DESC, id DESC
  LIMIT 1;

  IF sync_row.id IS NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('manifest', NULL));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'cardName', d.name,
    'normalizedName', lower(btrim(d.name)),
    'points', p.points
  ) ORDER BY p.points DESC, lower(btrim(d.name)) ASC), '[]'::jsonb)
  INTO entries
  FROM app.format_card_points p
  JOIN app.format f ON f.id = p.format_id AND f.key = 'canadian-highlander'
  JOIN app.card_definition d ON d.id = p.definition_id
  WHERE p.legality_revision_id = sync_row.legality_revision_id;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'manifest', jsonb_build_object(
        'sourceUrl', sync_row.source_url,
        'fetchedAtRfc3339', to_char(sync_row.checked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
        'contentDigest', sync_row.content_digest,
        'entries', entries
      )
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_active_canlander_points()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_active_canlander_points() TO authenticated;

-- 6. Strictly hidden server-only AI system_pool metadata (NEVER readable by clients).
CREATE TABLE app.ai_system_pool_entry (
  deck_id uuid PRIMARY KEY REFERENCES app.deck(id) ON DELETE RESTRICT,
  format_key text NOT NULL CHECK (length(btrim(format_key)) BETWEEN 1 AND 64),
  source_provider text NOT NULL CHECK (source_provider IN (
    'mtgjson_precon',
    'edhrec_bracket',
    'mtggoldfish',
    'mtgtop8'
  )),
  source_deck_ref text NOT NULL CHECK (length(btrim(source_deck_ref)) BETWEEN 1 AND 256),
  tier text NOT NULL CHECK (tier IN ('starter', 'competitive')),
  commander_bracket smallint CHECK (commander_bracket IS NULL OR commander_bracket BETWEEN 1 AND 5),
  commander_name text,
  stage2_verified boolean NOT NULL DEFAULT false,
  active boolean NOT NULL DEFAULT false,
  legality_revision_id uuid REFERENCES app.legality_revision(id) ON DELETE RESTRICT,
  deactivation_reason text,
  synced_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (NOT active OR (stage2_verified AND legality_revision_id IS NOT NULL)),
  UNIQUE (source_provider, format_key, source_deck_ref)
);

CREATE INDEX ai_system_pool_lookup_idx
  ON app.ai_system_pool_entry (format_key, tier, commander_bracket)
  WHERE active;

ALTER TABLE app.ai_system_pool_entry ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_system_pool_entry FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.ai_system_pool_entry FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.ai_system_pool_entry TO service_role;

-- Immediately deactivate any hidden AI system_pool deck invalidated by a legality revision
-- (handles banned cards, restricted over-copies, empty decks, and CanLander Vintage + 10-pt rules).
CREATE FUNCTION app.prune_illegal_ai_system_pool_decks(
  p_format_id uuid,
  p_legality_revision_id uuid
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt_key text;
  effective_format_id uuid;
  deactivated integer := 0;
BEGIN
  IF p_format_id IS NULL OR p_legality_revision_id IS NULL THEN
    RETURN 0;
  END IF;

  SELECT key INTO fmt_key FROM app.format WHERE id = p_format_id;
  IF fmt_key IS NULL THEN
    RETURN 0;
  END IF;

  IF fmt_key = 'canadian-highlander' THEN
    SELECT id INTO effective_format_id FROM app.format WHERE key = 'vintage';
  ELSE
    effective_format_id := p_format_id;
  END IF;

  IF effective_format_id IS NULL OR NOT EXISTS (
    SELECT 1 FROM app.card_legality
    WHERE format_id = effective_format_id
      AND legality_revision_id = p_legality_revision_id
  ) THEN
    -- Refuse to prune against an unpopulated legality revision.
    RETURN 0;
  END IF;

  UPDATE app.ai_system_pool_entry e
  SET active = false,
      deactivation_reason = 'legality_revision_pruned',
      updated_at = clock_timestamp()
  FROM app.deck d
  WHERE d.id = e.deck_id
    AND d.format_id = p_format_id
    AND e.active
    AND (
      d.current_revision_id IS NULL
      OR NOT EXISTS (
        SELECT 1 FROM app.deck_entry de WHERE de.revision_id = d.current_revision_id
      )
      OR EXISTS (
        SELECT 1
        FROM (
          SELECT de.definition_id, sum(de.quantity) AS total_qty
          FROM app.deck_entry de
          WHERE de.revision_id = d.current_revision_id
          GROUP BY de.definition_id
        ) grouped
        LEFT JOIN app.card_legality cl
          ON cl.definition_id = grouped.definition_id
         AND cl.format_id = effective_format_id
         AND cl.legality_revision_id = p_legality_revision_id
        WHERE coalesce(cl.status, 'not_legal') NOT IN ('legal', 'restricted')
           OR (cl.status = 'restricted' AND grouped.total_qty > 1)
      )
      OR (
        fmt_key = 'canadian-highlander'
        AND (
          (SELECT coalesce(sum(fcp.points * de.quantity), 0)
           FROM app.deck_entry de
           JOIN app.format_card_points fcp
             ON fcp.format_id = p_format_id
            AND fcp.legality_revision_id = p_legality_revision_id
            AND fcp.definition_id = de.definition_id
           WHERE de.revision_id = d.current_revision_id) > 10
        )
      )
    );

  GET DIAGNOSTICS deactivated = ROW_COUNT;

  UPDATE app.ai_system_pool_entry e
  SET legality_revision_id = p_legality_revision_id,
      updated_at = clock_timestamp()
  FROM app.deck d
  WHERE d.id = e.deck_id
    AND d.format_id = p_format_id
    AND e.active;

  RETURN deactivated;
END $$;

REVOKE ALL ON FUNCTION app.prune_illegal_ai_system_pool_decks(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.prune_illegal_ai_system_pool_decks(uuid, uuid) TO service_role;

-- 7. Unified automation sync state (single-flight leases + consecutive failure tracking)
--    and deduplicated alert log (GitHub Issue + Resend email fingerprints).
CREATE TABLE app.automation_sync_state (
  domain text PRIMARY KEY CHECK (domain ~ '^[a-z0-9_]{3,64}$'),
  remote_etag text,
  remote_updated_at text,
  lease_owner text,
  lease_expires_at timestamptz,
  consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
  last_error text,
  last_attempt_at timestamptz,
  last_success_at timestamptz,
  last_alert_fingerprint text,
  last_alerted_at timestamptz,
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);

ALTER TABLE app.automation_sync_state ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.automation_sync_state FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.automation_sync_state FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.automation_sync_state TO service_role;

INSERT INTO app.automation_sync_state (domain) VALUES
  ('scryfall_catalog'),
  ('mtgjson_sealed'),
  ('daily_prices'),
  ('sealed_msrp'),
  ('commander_brackets'),
  ('canlander_points'),
  ('ai_system_pool')
ON CONFLICT (domain) DO NOTHING;

CREATE TABLE app.automation_alert_log (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  fingerprint text NOT NULL UNIQUE CHECK (length(btrim(fingerprint)) BETWEEN 3 AND 256),
  alert_kind text NOT NULL CHECK (alert_kind IN ('wotc_drift', 'ops_sync_failure')),
  severity text NOT NULL CHECK (severity IN ('info', 'warning', 'critical')),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 240),
  details jsonb NOT NULL DEFAULT '{}'::jsonb,
  github_issue_number integer,
  resend_email_id text,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  resolved_at timestamptz
);

ALTER TABLE app.automation_alert_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.automation_alert_log FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.automation_alert_log FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT ON app.automation_alert_log TO service_role;

-- Service-role SECURITY DEFINER RPCs (preserves zero raw runtime table mutations).
CREATE FUNCTION app.acquire_automation_sync_lease(
  p_domain text,
  p_owner text,
  p_lease_seconds integer DEFAULT 900
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  acquired integer := 0;
BEGIN
  IF p_domain IS NULL OR p_owner IS NULL OR length(btrim(p_owner)) = 0
     OR p_lease_seconds IS NULL OR p_lease_seconds NOT BETWEEN 30 AND 3600 THEN
    RETURN false;
  END IF;

  UPDATE app.automation_sync_state
  SET lease_owner = p_owner,
      lease_expires_at = clock_timestamp() + make_interval(secs => p_lease_seconds),
      last_attempt_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE domain = p_domain
    AND (lease_expires_at IS NULL OR lease_expires_at <= clock_timestamp());

  GET DIAGNOSTICS acquired = ROW_COUNT;
  RETURN acquired = 1;
END $$;

CREATE FUNCTION app.finish_automation_sync_lease(
  p_domain text,
  p_owner text,
  p_ok boolean,
  p_remote_etag text DEFAULT NULL,
  p_remote_updated_at text DEFAULT NULL,
  p_error text DEFAULT NULL
) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  failures integer := 0;
BEGIN
  IF p_ok THEN
    UPDATE app.automation_sync_state
    SET lease_owner = NULL,
        lease_expires_at = NULL,
        consecutive_failures = 0,
        last_error = NULL,
        last_success_at = clock_timestamp(),
        remote_etag = coalesce(p_remote_etag, remote_etag),
        remote_updated_at = coalesce(p_remote_updated_at, remote_updated_at),
        updated_at = clock_timestamp()
    WHERE domain = p_domain AND lease_owner = p_owner
    RETURNING consecutive_failures INTO failures;
  ELSE
    UPDATE app.automation_sync_state
    SET lease_owner = NULL,
        lease_expires_at = NULL,
        consecutive_failures = consecutive_failures + 1,
        last_error = left(coalesce(p_error, 'unknown sync error'), 2000),
        updated_at = clock_timestamp()
    WHERE domain = p_domain AND lease_owner = p_owner
    RETURNING consecutive_failures INTO failures;
  END IF;
  RETURN coalesce(failures, 0);
END $$;

CREATE FUNCTION app.record_automation_alert(
  p_fingerprint text,
  p_alert_kind text,
  p_severity text,
  p_title text,
  p_details jsonb,
  p_github_issue_number integer DEFAULT NULL,
  p_resend_email_id text DEFAULT NULL
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  inserted_count integer := 0;
BEGIN
  INSERT INTO app.automation_alert_log (
    fingerprint, alert_kind, severity, title, details, github_issue_number, resend_email_id
  ) VALUES (
    p_fingerprint,
    p_alert_kind,
    p_severity,
    left(p_title, 240),
    coalesce(p_details, '{}'::jsonb),
    p_github_issue_number,
    p_resend_email_id
  )
  ON CONFLICT (fingerprint) DO NOTHING;

  GET DIAGNOSTICS inserted_count = ROW_COUNT;
  RETURN inserted_count = 1;
END $$;

CREATE FUNCTION app.upsert_card_sets_metadata(p_sets jsonb) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item jsonb;
  updated_count integer := 0;
BEGIN
  IF jsonb_typeof(p_sets) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'sets array required';
  END IF;
  FOR item IN SELECT * FROM jsonb_array_elements(p_sets) LOOP
    UPDATE app.card_set
    SET code = coalesce(nullif(btrim(item->>'code'), ''), code),
        set_type = coalesce(nullif(btrim(item->>'setType'), ''), set_type),
        released_at = coalesce((nullif(btrim(item->>'releasedAt'), ''))::date, released_at),
        key_art_url = coalesce(nullif(btrim(item->>'keyArtUrl'), ''), key_art_url),
        icon_svg_url = coalesce(nullif(btrim(item->>'iconSvgUrl'), ''), icon_svg_url)
    WHERE external_set_ref = item->>'externalSetRef';
    IF FOUND THEN
      updated_count := updated_count + 1;
    END IF;
  END LOOP;
  RETURN updated_count;
END $$;

CREATE FUNCTION app.upsert_automated_release_schedules(p_schedules jsonb) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  item jsonb;
  upserted integer := 0;
BEGIN
  IF jsonb_typeof(p_schedules) IS DISTINCT FROM 'array' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'schedules array required';
  END IF;
  FOR item IN SELECT * FROM jsonb_array_elements(p_schedules) LOOP
    INSERT INTO app.automated_release_schedule (
      set_code, set_name, set_type, global_release_date, supply_tier,
      relative_supply_ratio_bps, spoiled_card_count, expected_set_size,
      has_verified_collation_sheets, phase, updated_at
    ) VALUES (
      upper(btrim(item->>'setCode')),
      left(btrim(item->>'setName'), 200),
      left(btrim(item->>'setType'), 64),
      (item->>'globalReleaseDate')::date,
      item->>'supplyTier',
      (item->>'relativeSupplyRatioBps')::integer,
      (item->>'spoiledCardCount')::integer,
      (item->>'expectedSetSize')::integer,
      (item->>'hasVerifiedCollationSheets')::boolean,
      item->>'phase',
      clock_timestamp()
    )
    ON CONFLICT (set_code) DO UPDATE
    SET set_name = EXCLUDED.set_name,
        set_type = EXCLUDED.set_type,
        global_release_date = EXCLUDED.global_release_date,
        supply_tier = EXCLUDED.supply_tier,
        relative_supply_ratio_bps = EXCLUDED.relative_supply_ratio_bps,
        spoiled_card_count = EXCLUDED.spoiled_card_count,
        expected_set_size = EXCLUDED.expected_set_size,
        has_verified_collation_sheets = EXCLUDED.has_verified_collation_sheets,
        phase = EXCLUDED.phase,
        updated_at = clock_timestamp();
    upserted := upserted + 1;
  END LOOP;
  RETURN upserted;
END $$;

CREATE FUNCTION app.publish_commander_bracket_manifest(
  p_source_digest text,
  p_mld text[],
  p_extra_turns text[],
  p_tutors text[],
  p_two_card_combos jsonb,
  p_game_changer_count integer,
  p_scryfall_updated_at timestamptz,
  p_spellbook_updated_at timestamptz
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  manifest_id uuid;
BEGIN
  INSERT INTO app.commander_bracket_manifest (
    source_digest, mld_card_names, extra_turn_card_names, nonland_tutor_card_names,
    two_card_combos, game_changer_count, scryfall_tags_updated_at, spellbook_updated_at
  ) VALUES (
    p_source_digest,
    coalesce(p_mld, ARRAY[]::text[]),
    coalesce(p_extra_turns, ARRAY[]::text[]),
    coalesce(p_tutors, ARRAY[]::text[]),
    coalesce(p_two_card_combos, '[]'::jsonb),
    coalesce(p_game_changer_count, 0),
    p_scryfall_updated_at,
    p_spellbook_updated_at
  )
  ON CONFLICT (source_digest) DO NOTHING
  RETURNING id INTO manifest_id;

  IF manifest_id IS NULL THEN
    SELECT id INTO STRICT manifest_id
    FROM app.commander_bracket_manifest
    WHERE source_digest = p_source_digest;
  END IF;
  RETURN manifest_id;
END $$;

CREATE FUNCTION app.record_canlander_sync_run(
  p_source_url text,
  p_content_digest text,
  p_entry_count integer,
  p_status text,
  p_legality_revision_id uuid DEFAULT NULL
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  run_id uuid;
BEGIN
  INSERT INTO app.canlander_points_sync_run (
    source_url, content_digest, entry_count, status, legality_revision_id
  ) VALUES (
    p_source_url, p_content_digest, p_entry_count, p_status, p_legality_revision_id
  )
  RETURNING id INTO run_id;
  RETURN run_id;
END $$;

REVOKE ALL ON FUNCTION
  app.acquire_automation_sync_lease(text, text, integer),
  app.finish_automation_sync_lease(text, text, boolean, text, text, text),
  app.record_automation_alert(text, text, text, text, jsonb, integer, text),
  app.upsert_card_sets_metadata(jsonb),
  app.upsert_automated_release_schedules(jsonb),
  app.publish_commander_bracket_manifest(text, text[], text[], text[], jsonb, integer, timestamptz, timestamptz),
  app.record_canlander_sync_run(text, text, integer, text, uuid)
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

GRANT EXECUTE ON FUNCTION
  app.acquire_automation_sync_lease(text, text, integer),
  app.finish_automation_sync_lease(text, text, boolean, text, text, text),
  app.record_automation_alert(text, text, text, text, jsonb, integer, text),
  app.upsert_card_sets_metadata(jsonb),
  app.upsert_automated_release_schedules(jsonb),
  app.publish_commander_bracket_manifest(text, text[], text[], text[], jsonb, integer, timestamptz, timestamptz),
  app.record_canlander_sync_run(text, text, integer, text, uuid)
TO service_role;

-- 8. Expand app.collection_scheduled_occurrence event_kind to support Phantom Previews and Prerelease Drafts.
ALTER TABLE app.collection_scheduled_occurrence
  DROP CONSTRAINT IF EXISTS collection_scheduled_occurrence_event_kind_check;

ALTER TABLE app.collection_scheduled_occurrence
  ADD CONSTRAINT collection_scheduled_occurrence_event_kind_check CHECK (event_kind IN (
    'weekly_swiss',
    'spotlight_flashback_draft',
    'friday_night_draft',
    'weekend_major_swiss',
    'commander_bracket_showcase',
    'sealed_challenge',
    'phantom_preview_constructed',
    'quarterly_prerelease_sealed',
    'quarterly_prerelease_draft',
    'quarterly_prerelease_two_headed_giant'
  ));

-- 9. Reconcile Quarterly Supply Ballot & Drop Integrity with Macroeconomics v5:
--    - Allow optional `slotKind` ('premier' | 'supplemental' | 'deep_cut') in open_supply_ballot
--    - Allow both 'quarterly-real-game-v1' (5 equal legacy) and 'quarterly-real-game-v5' (7-slot 1/m weighted)
--    - Preserve the `clock_timestamp() < season_row.start_at` quarter-start activation gate
--    - Keep 5-candidate legacy v1 normalized_source byte-for-byte compatible
ALTER TABLE app.supply_drop
  DROP CONSTRAINT IF EXISTS supported_quarterly_source_policy;

ALTER TABLE app.supply_drop
  ADD CONSTRAINT supported_quarterly_source_policy
  CHECK (policy_ref IN ('quarterly-real-game-v1', 'quarterly-real-game-v5'));

CREATE OR REPLACE FUNCTION app.open_supply_ballot(p_season uuid, p_manifest jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  receipt app.command_receipt;
  candidate jsonb;
  product jsonb;
  fingerprint text;
  previous uuid;
  candidate_id uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ballot opening requires read committed retry';
  END IF;
  IF p_season IS NULL OR jsonb_typeof(p_manifest) IS DISTINCT FROM 'object' OR octet_length(p_manifest::text) > 1048576
     OR p_manifest->>'version' IS DISTINCT FROM 'supply-ballot-v1'
     OR jsonb_typeof(p_manifest->'supplyCoefficient') IS DISTINCT FROM 'string' OR p_manifest->>'supplyCoefficient' !~ '^[1-9][0-9]{0,8}$'
     OR jsonb_typeof(p_manifest->'sourceRef') IS DISTINCT FROM 'string' OR p_manifest->>'sourceRef' !~ '^sha256:[0-9a-f]{64}$'
     OR jsonb_typeof(p_manifest->'tieSeed') IS DISTINCT FROM 'string' OR p_manifest->>'tieSeed' !~ '^[0-9a-f]{64}$'
     OR jsonb_typeof(p_manifest->'candidates') IS DISTINCT FROM 'array'
     OR EXISTS (SELECT 1 FROM jsonb_object_keys(p_manifest) k WHERE k NOT IN ('version', 'supplyCoefficient', 'sourceRef', 'tieSeed', 'candidates')) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid normalized ballot configuration';
  END IF;
  fingerprint := app.auth_json_hash(p_manifest);
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'ballot season missing';
  END IF;
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES ('supply-season:' || p_season::text, 'supply_ballot_open_v1', p_season::text, 'initial', fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_open_v1' AND request_ref = 'initial' FOR UPDATE;
    IF receipt.payload_hash <> fingerprint THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'ballot configuration is frozen';
    END IF;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'ballot opening pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;
  IF clock_timestamp() < ((season_row.start_at AT TIME ZONE 'UTC') - interval '3 months') AT TIME ZONE 'UTC'
     OR clock_timestamp() >= season_row.start_at - interval '168 hours' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'outside current-quarter ballot opening window';
  END IF;
  IF jsonb_array_length(p_manifest->'candidates') NOT BETWEEN 5 AND 10000
     OR (SELECT count(DISTINCT x->>'setId') FROM jsonb_array_elements(p_manifest->'candidates') x) <> jsonb_array_length(p_manifest->'candidates') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'at least five distinct eligible winners are required';
  END IF;
  SELECT id INTO previous FROM app.season WHERE end_at = season_row.start_at;
  IF previous IS NOT NULL
     AND EXISTS (SELECT 1 FROM app.command_receipt WHERE principal_key = 'supply-season:' || previous::text AND scope = 'supply_ballot_open_v1' AND state = 'accepted')
     AND NOT EXISTS (SELECT 1 FROM app.command_receipt WHERE principal_key = 'supply-season:' || previous::text AND scope = 'supply_ballot_result_v1' AND state = 'accepted') THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'previous drop must finalize before its successor candidate list freezes';
  END IF;
  FOR candidate IN SELECT * FROM jsonb_array_elements(p_manifest->'candidates') LOOP
    IF jsonb_typeof(candidate) IS DISTINCT FROM 'object'
       OR jsonb_typeof(candidate->'setId') IS DISTINCT FROM 'string'
       OR candidate->>'setId' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
       OR jsonb_typeof(candidate->'products') IS DISTINCT FROM 'array'
       OR (candidate ? 'slotKind' AND (jsonb_typeof(candidate->'slotKind') IS DISTINCT FROM 'string' OR candidate->>'slotKind' NOT IN ('premier', 'supplemental', 'deep_cut')))
       OR EXISTS (SELECT 1 FROM jsonb_object_keys(candidate) k WHERE k NOT IN ('setId', 'products', 'slotKind')) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid ballot candidate';
    END IF;
    candidate_id := (candidate->>'setId')::uuid;
    IF NOT EXISTS (SELECT 1 FROM app.card_set WHERE id = candidate_id)
       OR EXISTS (SELECT 1 FROM app.supply_drop WHERE season_id = previous AND set_id = candidate_id) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate missing or under previous-drop cooldown';
    END IF;
    IF jsonb_array_length(candidate->'products') NOT BETWEEN 1 AND 1000
       OR (SELECT count(DISTINCT p->>'recipeId') FROM jsonb_array_elements(candidate->'products') p) <> jsonb_array_length(candidate->'products') THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate needs distinct qualified products';
    END IF;
    FOR product IN SELECT * FROM jsonb_array_elements(candidate->'products') LOOP
      IF jsonb_typeof(product) IS DISTINCT FROM 'object'
         OR EXISTS (SELECT 1 FROM unnest(ARRAY['recipeId', 'weight', 'normalQuantity', 'modifierN', 'modifierD', 'modifierRef']) k WHERE jsonb_typeof(product->k) IS DISTINCT FROM 'string')
         OR EXISTS (SELECT 1 FROM jsonb_object_keys(product) k WHERE k NOT IN ('recipeId', 'weight', 'normalQuantity', 'modifierN', 'modifierD', 'modifierRef'))
         OR product->>'recipeId' !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
         OR product->>'weight' !~ '^[1-9][0-9]{0,8}$' OR product->>'normalQuantity' !~ '^[1-9][0-9]{0,29}$'
         OR product->>'modifierN' !~ '^[1-9][0-9]{0,29}$' OR product->>'modifierD' !~ '^[1-9][0-9]{0,29}$'
         OR product->>'modifierRef' !~ '^sha256:[0-9a-f]{64}$' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid weighted ballot product';
      END IF;
      IF NOT EXISTS (
        SELECT 1 FROM app.booster_recipe r
        JOIN app.booster_product p ON p.id = r.product_id
        WHERE r.id = (product->>'recipeId')::uuid AND p.set_id = candidate_id
          AND r.qualified_at IS NOT NULL AND r.opening_qualified_at IS NOT NULL
        FOR SHARE OF r, p
      ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'candidate product lacks qualified collation/opening';
      END IF;
    END LOOP;
  END LOOP;
  UPDATE app.command_receipt
  SET normalized_source = p_manifest || jsonb_build_object('openedAt', to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'))
  WHERE id = receipt.id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', p_season,
      'candidates', jsonb_array_length(p_manifest->'candidates')::text,
      'cutoff', to_char((season_row.start_at - interval '168 hours') AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.finalize_quarterly_supply(p_season uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  opening app.command_receipt;
  receipt app.command_receipt;
  cutoff timestamptz;
  month_start timestamp;
  month_index integer;
  count_value numeric;
  total_population numeric := 0;
  members_hash text;
  population jsonb := '[]';
  tallies jsonb;
  winners jsonb;
  candidate_count integer;
  is_v5 boolean;
  target_slots integer;
  quantity numeric;
  source jsonb;
  allocation_ref text;
  candidate jsonb;
  selected jsonb;
  product jsonb;
  drop_id uuid;
  share numeric;
  set_index bigint := 0;
  total_weight numeric;
  assigned numeric;
  leftovers numeric;
  product_quantity numeric;
  product_index bigint;
  windows jsonb := '[]';
  window_id uuid;
  total_weighted_approvals numeric := 0;
  assigned_set_qty numeric := 0;
  set_leftover numeric := 0;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply requires read committed retry';
  END IF;
  IF p_season IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'supply season required';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('supply-population-cutoff-v1', 0));
  PERFORM app.lock_valuation_catalogue(true);
  SELECT * INTO season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23503', MESSAGE = 'supply season missing';
  END IF;
  cutoff := season_row.start_at - interval '168 hours';
  IF clock_timestamp() < season_row.start_at THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'supply quarter has not started';
  END IF;
  SELECT * INTO opening FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || p_season::text
    AND scope = 'supply_ballot_open_v1'
    AND state = 'accepted';
  IF opening.id IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified frozen ballot required';
  END IF;
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES (
    'supply-season:' || p_season::text,
    'supply_ballot_result_v1',
    p_season::text,
    'initial',
    app.auth_json_hash(jsonb_build_object('season', p_season, 'opening', opening.id)),
    'pending',
    ''
  )
  ON CONFLICT DO NOTHING
  RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'supply-season:' || p_season::text
      AND scope = 'supply_ballot_result_v1'
      AND request_ref = 'initial'
    FOR UPDATE;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quarterly supply pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;

  month_start := date_trunc('month', cutoff AT TIME ZONE 'UTC');
  FOR month_index IN REVERSE 3..1 LOOP
    SELECT count(*), encode(sha256(convert_to(coalesce(string_agg(account_id::text, ',' ORDER BY account_id), ''), 'UTF8')), 'hex')
    INTO count_value, members_hash
    FROM (
      SELECT DISTINCT account_id
      FROM app.game_participation
      WHERE real_game
        AND own_turns >= 3
        AND completed_at >= (month_start - make_interval(months => month_index)) AT TIME ZONE 'UTC'
        AND completed_at < (month_start - make_interval(months => month_index - 1)) AT TIME ZONE 'UTC'
    ) accounts;
    total_population := total_population + count_value;
    population := population || jsonb_build_array(jsonb_build_object(
      'month', to_char(month_start - make_interval(months => month_index), 'YYYY-MM'),
      'accounts', count_value::text,
      'accountSetHash', 'sha256:' || members_hash
    ));
  END LOOP;

  quantity := div((opening.normalized_source->>'supplyCoefficient')::numeric * total_population, 3);
  candidate_count := jsonb_array_length(opening.normalized_source->'candidates');
  -- Activate v5 7-slot 1/m approval ballot whenever slotKind buckets are declared (with >= 7 candidates).
  is_v5 := candidate_count >= 7 AND EXISTS (
    SELECT 1 FROM jsonb_array_elements(opening.normalized_source->'candidates') c WHERE c ? 'slotKind'
  );
  target_slots := CASE WHEN is_v5 THEN 7 ELSE 5 END;

  IF NOT is_v5 THEN
    -- Preserve exact legacy v1 normalized_source and equal-5 allocation schema.
    SELECT jsonb_agg(jsonb_build_object('setId', set_id, 'approvals', approvals::text, 'draw', draw) ORDER BY approvals DESC, draw, set_id)
    INTO tallies
    FROM (
      SELECT
        (candidate_value->>'setId')::uuid AS set_id,
        (SELECT count(*) FROM app.set_ballot b WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid) AS approvals,
        encode(sha256(convert_to((opening.normalized_source->>'tieSeed') || ':' || (candidate_value->>'setId'), 'UTF8')), 'hex') AS draw
      FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate_value
    ) counts;
    SELECT jsonb_agg(value ORDER BY ordinal) INTO winners
    FROM jsonb_array_elements(tallies) WITH ORDINALITY rows(value, ordinal)
    WHERE ordinal <= 5;
    IF coalesce(jsonb_array_length(winners), 0) <> 5 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'five eligible winners required';
    END IF;
    source := jsonb_build_object(
      'version', 'quarterly-supply-v1',
      'seasonId', p_season,
      'openingReceiptId', opening.id,
      'openingHash', opening.payload_hash,
      'cutoff', to_char(cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'population', population,
      'populationSum', total_population::text,
      'coefficient', opening.normalized_source->>'supplyCoefficient',
      'quantity', quantity::text,
      'tallies', tallies,
      'winners', winners
    );
  ELSE
    -- Macroeconomics v5: exact 1/m proportional approval weight scaled by lcm(1..10) = 2520,
    -- selecting 3 Premier + 2 Supplemental + 2 Deep-Cut (backfilling any short bucket by weight).
    WITH voter_weights AS (
      SELECT account_id, div(2520::numeric, count(*)::numeric) AS w
      FROM app.set_ballot
      WHERE season_id = p_season
      GROUP BY account_id
    ),
    counts AS (
      SELECT
        (candidate_value->>'setId')::uuid AS set_id,
        coalesce(candidate_value->>'slotKind', 'premier') AS slot_kind,
        coalesce((SELECT count(*) FROM app.set_ballot b WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid), 0) AS approvals,
        coalesce((SELECT sum(vw.w) FROM app.set_ballot b JOIN voter_weights vw ON vw.account_id = b.account_id WHERE b.season_id = p_season AND b.set_id = (candidate_value->>'setId')::uuid), 0) AS weighted_approvals,
        encode(sha256(convert_to((opening.normalized_source->>'tieSeed') || ':' || (candidate_value->>'setId'), 'UTF8')), 'hex') AS draw
      FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate_value
    )
    SELECT jsonb_agg(jsonb_build_object(
      'setId', set_id,
      'slotKind', slot_kind,
      'approvals', approvals::text,
      'weightedApprovals', weighted_approvals::text,
      'draw', draw
    ) ORDER BY weighted_approvals DESC, approvals DESC, draw, set_id)
    INTO tallies
    FROM counts;

    WITH ranked AS (
      SELECT
        value,
        value->>'slotKind' AS slot_kind,
        row_number() OVER (PARTITION BY value->>'slotKind' ORDER BY ordinal) AS bucket_rank,
        ordinal
      FROM jsonb_array_elements(tallies) WITH ORDINALITY AS t(value, ordinal)
    ),
    bucket_picks AS (
      SELECT value, ordinal FROM ranked
      WHERE (slot_kind = 'premier' AND bucket_rank <= 3)
         OR (slot_kind = 'supplemental' AND bucket_rank <= 2)
         OR (slot_kind = 'deep_cut' AND bucket_rank <= 2)
    ),
    backfill AS (
      SELECT r.value, r.ordinal FROM ranked r
      WHERE NOT EXISTS (SELECT 1 FROM bucket_picks bp WHERE bp.ordinal = r.ordinal)
      ORDER BY r.ordinal
      LIMIT greatest(0, 7 - (SELECT count(*) FROM bucket_picks))
    ),
    combined AS (
      SELECT value, ordinal FROM bucket_picks
      UNION ALL
      SELECT value, ordinal FROM backfill
    )
    SELECT jsonb_agg(value ORDER BY ordinal) INTO winners FROM combined;

    IF coalesce(jsonb_array_length(winners), 0) <> 7 THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'seven eligible winners required';
    END IF;
    source := jsonb_build_object(
      'version', 'quarterly-supply-v5',
      'seasonId', p_season,
      'openingReceiptId', opening.id,
      'openingHash', opening.payload_hash,
      'cutoff', to_char(cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
      'population', population,
      'populationSum', total_population::text,
      'coefficient', opening.normalized_source->>'supplyCoefficient',
      'quantity', quantity::text,
      'slotCount', 7,
      'tallies', tallies,
      'winners', winners
    );
  END IF;

  allocation_ref := 'sha256:' || app.auth_json_hash(source);

  IF is_v5 THEN
    SELECT coalesce(sum((w->>'weightedApprovals')::numeric), 0) INTO total_weighted_approvals
    FROM jsonb_array_elements(winners) w;
    IF total_weighted_approvals > 0 THEN
      SELECT coalesce(sum(div(quantity * (w->>'weightedApprovals')::numeric, total_weighted_approvals)), 0)
      INTO assigned_set_qty
      FROM jsonb_array_elements(winners) w;
      set_leftover := quantity - assigned_set_qty;
    ELSE
      set_leftover := mod(quantity, 7);
    END IF;
  ELSE
    set_leftover := mod(quantity, 5);
  END IF;

  -- Distribute leftovers to highest-ranked winners first in v5 (preserving setId order for v1).
  FOR selected IN
    SELECT value FROM jsonb_array_elements(winners) WITH ORDINALITY AS w(value, ord)
    ORDER BY CASE WHEN is_v5 THEN ord ELSE 0 END ASC, value->>'setId' ASC
  LOOP
    IF is_v5 AND total_weighted_approvals > 0 THEN
      share := div(quantity * (selected->>'weightedApprovals')::numeric, total_weighted_approvals)
        + CASE WHEN set_index < set_leftover THEN 1 ELSE 0 END;
    ELSE
      share := div(quantity, target_slots) + CASE WHEN set_index < set_leftover THEN 1 ELSE 0 END;
    END IF;
    set_index := set_index + 1;

    INSERT INTO app.supply_drop(season_id, set_id, population_snapshot_ref, quantity, policy_ref)
    VALUES (
      p_season,
      (selected->>'setId')::uuid,
      allocation_ref,
      share,
      CASE WHEN is_v5 THEN 'quarterly-real-game-v5' ELSE 'quarterly-real-game-v1' END
    ) RETURNING id INTO drop_id;

    SELECT value INTO STRICT candidate FROM jsonb_array_elements(opening.normalized_source->'candidates')
    WHERE value->>'setId' = selected->>'setId';
    SELECT sum((p->>'weight')::numeric) INTO total_weight FROM jsonb_array_elements(candidate->'products') p;
    SELECT sum(div(share * (p->>'weight')::numeric, total_weight)) INTO assigned FROM jsonb_array_elements(candidate->'products') p;
    leftovers := share - assigned;
    product_index := 0;

    FOR product IN
      SELECT p FROM jsonb_array_elements(candidate->'products') p
      JOIN app.booster_recipe r ON r.id = (p->>'recipeId')::uuid
      ORDER BY r.product_id
    LOOP
      product_quantity := div(share * (product->>'weight')::numeric, total_weight)
        + CASE WHEN product_index < leftovers THEN 1 ELSE 0 END;
      product_index := product_index + 1;
      IF product_quantity > 0 THEN
        window_id := app.publish_supply_window(
          (product->>'recipeId')::uuid,
          product_quantity,
          (product->>'normalQuantity')::numeric,
          (product->>'modifierN')::numeric,
          (product->>'modifierD')::numeric,
          product->>'modifierRef',
          'quarterly-v1:' || receipt.id::text || ':' || (product->>'recipeId'),
          'quarterly',
          drop_id,
          allocation_ref,
          NULL
        );
        windows := windows || jsonb_build_array(jsonb_build_object(
          'recipeId', product->>'recipeId',
          'windowId', window_id,
          'quantity', product_quantity::text
        ));
      END IF;
    END LOOP;
  END LOOP;

  UPDATE app.command_receipt SET normalized_source = source WHERE id = receipt.id;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object(
      'resourceId', p_season,
      'allocationRef', allocation_ref,
      'quantity', quantity::text,
      'windows', windows::text
    )
  );
END $$;

CREATE OR REPLACE FUNCTION app.check_quarterly_drop_source() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  expected_share numeric;
  set_order bigint;
  total_quantity numeric;
  source_version text;
  expected_slots integer;
  expected_policy text;
  winner_weight numeric;
  total_w numeric;
  assigned_w numeric;
  leftover_w numeric;
BEGIN
  SELECT * INTO receipt FROM app.command_receipt
  WHERE principal_key = 'supply-season:' || NEW.season_id::text
    AND scope = 'supply_ballot_result_v1'
    AND state = 'accepted';
  source_version := receipt.normalized_source->>'version';
  IF receipt.id IS NULL
     OR source_version NOT IN ('quarterly-supply-v1', 'quarterly-supply-v5')
     OR NEW.population_snapshot_ref IS DISTINCT FROM 'sha256:' || app.auth_json_hash(receipt.normalized_source) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly allocation requires its accepted normalized source';
  END IF;
  total_quantity := (receipt.normalized_source->>'quantity')::numeric;

  IF source_version = 'quarterly-supply-v5' THEN
    expected_slots := 7;
    expected_policy := 'quarterly-real-game-v5';
    SELECT ord - 1, (val->>'weightedApprovals')::numeric
    INTO set_order, winner_weight
    FROM (
      SELECT value AS val, ordinal AS ord
      FROM jsonb_array_elements(receipt.normalized_source->'winners') WITH ORDINALITY AS t(value, ordinal)
    ) selected
    WHERE val->>'setId' = NEW.set_id::text;
    IF set_order IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'drop set is outside the seven accepted winners';
    END IF;
    SELECT coalesce(sum((w->>'weightedApprovals')::numeric), 0) INTO total_w
    FROM jsonb_array_elements(receipt.normalized_source->'winners') w;
    IF total_w > 0 THEN
      SELECT coalesce(sum(div(total_quantity * (w->>'weightedApprovals')::numeric, total_w)), 0) INTO assigned_w
      FROM jsonb_array_elements(receipt.normalized_source->'winners') w;
      leftover_w := total_quantity - assigned_w;
      expected_share := div(total_quantity * winner_weight, total_w)
        + CASE WHEN set_order < leftover_w THEN 1 ELSE 0 END;
    ELSE
      expected_share := div(total_quantity, 7) + CASE WHEN set_order < mod(total_quantity, 7) THEN 1 ELSE 0 END;
    END IF;
  ELSE
    expected_slots := 5;
    expected_policy := 'quarterly-real-game-v1';
    SELECT ordinal - 1 INTO set_order
    FROM (
      SELECT value, row_number() OVER (ORDER BY value->>'setId') AS ordinal
      FROM jsonb_array_elements(receipt.normalized_source->'winners')
    ) selected
    WHERE value->>'setId' = NEW.set_id::text;
    IF set_order IS NULL THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'drop set is outside the five accepted winners';
    END IF;
    expected_share := div(total_quantity, 5) + CASE WHEN set_order < mod(total_quantity, 5) THEN 1 ELSE 0 END;
  END IF;

  IF NEW.quantity <> expected_share
     OR (SELECT coalesce(sum(starting_quantity), 0) FROM app.supply_stock WHERE drop_id = NEW.id AND origin = 'quarterly' AND allocation_ref = NEW.population_snapshot_ref) <> expected_share THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly set quantity and product stock must conserve the accepted allocation';
  END IF;
  IF (SELECT count(*) FROM app.supply_drop WHERE season_id = NEW.season_id AND policy_ref = expected_policy) <> expected_slots THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'quarterly result requires the exact accepted drop slot count';
  END IF;
  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION
  app.open_supply_ballot(uuid, jsonb),
  app.finalize_quarterly_supply(uuid),
  app.check_quarterly_drop_source()
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 10. Reconcile app.finalize_rank_season & app.check_rank_finalization_source:
--     - Restores retired/deleted account handling (`retired_rank_reward_source` / `rank_season_retired_v1`)
--     - Deducts account-wide 40% instant-peak watermark (`account_season_peak_payout.immediate_paid_coins`)
--       ONCE per account (never multiplied across formats) and locks the watermark row
--     - Updates deferred trigger `check_rank_finalization_source` in lockstep
CREATE OR REPLACE FUNCTION app.finalize_rank_season(p_season uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  season_row app.season;
  receipt app.command_receipt;
  manifest jsonb;
  rank_row app.rank;
  reward numeric;
  current_account uuid := NULL;
  remaining_watermark numeric := 0;
  applied_watermark numeric := 0;
  net_reward numeric;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  rank_count bigint := 0;
  manifest_hash text;
  retired_source jsonb;
  retired_receipt uuid;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'rank finalization requires read committed retry';
  END IF;
  IF p_season IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'season source required';
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('rank-season:' || p_season::text, 0));
  SELECT * INTO season_row FROM app.season WHERE id = p_season;
  IF season_row.id IS NULL OR season_row.end_at > clock_timestamp() THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'rank season has not ended';
  END IF;
  INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref)
  VALUES (
    'rank-season:' || p_season::text,
    'rank_season_v1',
    p_season::text,
    p_season::text,
    app.auth_json_hash(jsonb_build_object('seasonId', p_season)),
    'pending',
    ''
  ) ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt
    WHERE principal_key = 'rank-season:' || p_season::text
      AND scope = 'rank_season_v1'
      AND request_ref = p_season::text
    FOR UPDATE;
    IF receipt.state = 'pending' THEN
      RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'season finalization pending';
    END IF;
    RETURN receipt.response_payload;
  END IF;

  PERFORM a.id FROM app.account a
  WHERE EXISTS (SELECT 1 FROM app.rank r WHERE r.account_id = a.id AND r.season_id = p_season)
  ORDER BY a.id FOR NO KEY UPDATE;
  PERFORM account_id FROM app.account_season_peak_payout
  WHERE season_id = p_season
  ORDER BY account_id FOR NO KEY UPDATE;
  PERFORM id FROM app.format ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO STRICT season_row FROM app.season WHERE id = p_season FOR NO KEY UPDATE;
  IF season_row.ranks_finalized_at IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'finalized season is missing its source receipt';
  END IF;
  IF EXISTS (
    SELECT 1 FROM app.match_result r
    JOIN app.format f ON f.id = r.ranking_format_id
    WHERE r.committed_at >= season_row.start_at
      AND r.committed_at < season_row.end_at
      AND r.rank_sequence > f.last_ranked_sequence
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'season cutoff cannot finalize before every accepted format result drains';
  END IF;

  SELECT jsonb_build_object(
    'version', 'rank-cutoff-v1',
    'seasonId', p_season,
    'formats', coalesce(jsonb_agg(jsonb_build_object(
      'formatId', format_id,
      'lastSequence', sequence::text,
      'resultIds', ids,
      'count', count_value::text
    ) ORDER BY format_id), '[]'::jsonb)
  ) INTO manifest
  FROM (
    SELECT ranking_format_id AS format_id, max(rank_sequence) AS sequence,
           jsonb_agg(id ORDER BY rank_sequence) AS ids, count(*) AS count_value
    FROM app.match_result
    WHERE ranking_format_id IS NOT NULL
      AND committed_at >= season_row.start_at
      AND committed_at < season_row.end_at
    GROUP BY ranking_format_id
  ) grouped;
  manifest_hash := app.auth_json_hash(manifest);

  FOR rank_row IN SELECT * FROM app.rank WHERE season_id = p_season ORDER BY account_id, format_id FOR NO KEY UPDATE LOOP
    IF NOT EXISTS (
      SELECT 1 FROM app.competitive_result c
      WHERE c.account_id = rank_row.account_id
        AND c.format_id = rank_row.format_id
        AND c.season_id = p_season
        AND c.rating_before IS NOT NULL
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'rank reward requires actual consumed season participation';
    END IF;
    SELECT (item->>'reward')::numeric INTO STRICT reward
    FROM jsonb_array_elements(season_row.ranking_policy->'tiers') item
    WHERE item->>'tier' = rank_row.tier;

    retired_source := app.retired_rank_reward_source(rank_row.id, 'sha256:' || manifest_hash, receipt.id);
    IF retired_source IS NOT NULL THEN
      INSERT INTO app.command_receipt(principal_key, scope, target_ref, request_ref, payload_hash, state, result_ref, normalized_source)
      VALUES (
        receipt.principal_key,
        'rank_season_retired_v1',
        rank_row.id::text,
        rank_row.id::text,
        app.auth_json_hash(retired_source),
        'pending',
        '',
        retired_source
      ) RETURNING id INTO retired_receipt;
      PERFORM app.finish_account_command(
        retired_receipt,
        true,
        jsonb_build_object('resourceId', rank_row.id, 'disposition', 'retired without issuance')
      );
    ELSE
      IF current_account IS DISTINCT FROM rank_row.account_id THEN
        current_account := rank_row.account_id;
        SELECT coalesce(immediate_paid_coins, 0) INTO remaining_watermark
        FROM app.account_season_peak_payout
        WHERE account_id = rank_row.account_id AND season_id = p_season;
        remaining_watermark := coalesce(remaining_watermark, 0);
      END IF;

      applied_watermark := least(reward, remaining_watermark);
      remaining_watermark := remaining_watermark - applied_watermark;
      net_reward := reward - applied_watermark;

      SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = rank_row.account_id AND state = 'active';
      PERFORM app.lock_asset_account_for_write(owner);
      INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
      VALUES ('rank_season', rank_row.id::text, 'rank_season_v1', rank_row.account_id, clock_timestamp(), 'pending')
      RETURNING id INTO operation;
      IF net_reward > 0 THEN
        SELECT id INTO STRICT coin FROM app.asset_definition WHERE currency_key = 'coin';
        inventory := app.ensure_inventory(owner, coin);
        INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
        VALUES (operation, inventory, 'credit', net_reward, 'rank_season_v1', rank_row.id::text);
      END IF;
      UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;
      IF net_reward > 0 THEN
        UPDATE app.account_season_peak_payout
        SET season_end_paid_coins = season_end_paid_coins + net_reward,
            revision = revision + 1,
            updated_at = clock_timestamp()
        WHERE account_id = rank_row.account_id AND season_id = p_season;
      END IF;
    END IF;
    UPDATE app.rank SET finalized = true, revision = revision + 1 WHERE id = rank_row.id;
    rank_count := rank_count + 1;
  END LOOP;

  UPDATE app.season
  SET result_cutoff_manifest = manifest,
      result_cutoff_ref = 'sha256:' || manifest_hash,
      ranks_finalized_at = clock_timestamp()
  WHERE id = p_season;
  RETURN app.finish_account_command(
    receipt.id,
    true,
    jsonb_build_object('resourceId', p_season, 'cutoffRef', 'sha256:' || manifest_hash, 'ranks', rank_count::text)
  );
END $$;

CREATE OR REPLACE FUNCTION app.check_rank_finalization_source() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  s app.season;
  expected_manifest jsonb;
  row_rank app.rank;
  expected_reward numeric;
  credits numeric;
  acct_row record;
  acct_expected_total numeric;
  acct_credits_total numeric;
  acct_immediate_paid numeric;
BEGIN
  SELECT * INTO STRICT s FROM app.season WHERE id = NEW.id;
  IF s.ranks_finalized_at IS NULL THEN RETURN NULL; END IF;
  IF s.end_at > s.ranks_finalized_at
     OR s.ranks_finalized_at > clock_timestamp()
     OR s.result_cutoff_ref IS DISTINCT FROM 'sha256:' || app.auth_json_hash(s.result_cutoff_manifest)
     OR NOT EXISTS (
       SELECT 1 FROM app.command_receipt r
       WHERE r.principal_key = 'rank-season:' || s.id::text
         AND r.scope = 'rank_season_v1'
         AND r.target_ref = s.id::text
         AND r.state = 'accepted'
         AND r.response_payload->'data'->>'cutoffRef' = s.result_cutoff_ref
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'season finalization requires its accepted cutoff receipt';
  END IF;
  SELECT jsonb_build_object(
    'version', 'rank-cutoff-v1',
    'seasonId', s.id,
    'formats', coalesce(jsonb_agg(jsonb_build_object(
      'formatId', format_id,
      'lastSequence', sequence::text,
      'resultIds', ids,
      'count', count_value::text
    ) ORDER BY format_id), '[]'::jsonb)
  ) INTO expected_manifest
  FROM (
    SELECT ranking_format_id AS format_id, max(rank_sequence) AS sequence,
           jsonb_agg(id ORDER BY rank_sequence) AS ids, count(*) AS count_value
    FROM app.match_result
    WHERE ranking_format_id IS NOT NULL
      AND committed_at >= s.start_at
      AND committed_at < s.end_at
    GROUP BY ranking_format_id
  ) grouped;
  IF s.result_cutoff_manifest IS DISTINCT FROM expected_manifest
     OR EXISTS (
       SELECT 1 FROM app.match_result r
       JOIN app.format f ON f.id = r.ranking_format_id
       WHERE r.committed_at >= s.start_at
         AND r.committed_at < s.end_at
         AND r.rank_sequence > f.last_ranked_sequence
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'final rank manifest must contain every drained accepted source';
  END IF;

  FOR row_rank IN SELECT * FROM app.rank WHERE season_id = s.id LOOP
    IF NOT row_rank.finalized
       OR NOT EXISTS (
         SELECT 1 FROM app.competitive_result c
         WHERE c.account_id = row_rank.account_id
           AND c.format_id = row_rank.format_id
           AND c.season_id = s.id
           AND c.rating_before IS NOT NULL
       )
       OR (
         NOT EXISTS (
           SELECT 1 FROM app.ledger_operation o
           WHERE o.source_scope = 'rank_season_v1'
             AND o.source_ref = row_rank.id::text
             AND o.actor_account_id = row_rank.account_id
             AND o.state = 'committed'
         )
         AND NOT app.check_retired_rank_reward(row_rank.id, s.result_cutoff_ref)
       ) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'season rank requires finalized participation and once-only reward disposition';
    END IF;
    SELECT (item->>'reward')::numeric INTO STRICT expected_reward
    FROM jsonb_array_elements(s.ranking_policy->'tiers') item
    WHERE item->>'tier' = row_rank.tier;
    SELECT coalesce(sum(p.quantity), 0) INTO credits
    FROM app.ledger_operation o
    JOIN app.ledger_posting p ON p.operation_id = o.id
    JOIN app.inventory_asset inventory ON inventory.id = p.inventory_asset_id
    JOIN app.asset_owner owner ON owner.id = inventory.owner_id
    JOIN app.asset_definition asset ON asset.id = inventory.asset_definition_id
    WHERE o.source_scope = 'rank_season_v1'
      AND o.source_ref = row_rank.id::text
      AND p.direction = 'credit'
      AND owner.account_id = row_rank.account_id
      AND asset.currency_key = 'coin';
    IF app.check_retired_rank_reward(row_rank.id, s.result_cutoff_ref) THEN
      IF credits <> 0 OR EXISTS (SELECT 1 FROM app.ledger_operation WHERE source_scope = 'rank_season_v1' AND source_ref = row_rank.id::text) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'retired season award cannot also issue coins';
      END IF;
    ELSIF credits > expected_reward THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'final seasonal coin reward exceeds the pinned tier';
    END IF;
  END LOOP;

  -- Account-wide conservation check: total active credits = greatest(0, sum(tier_rewards) - immediate_paid_coins).
  FOR acct_row IN SELECT DISTINCT account_id FROM app.rank WHERE season_id = s.id LOOP
    SELECT coalesce(sum((item->>'reward')::numeric), 0) INTO acct_expected_total
    FROM app.rank r
    CROSS JOIN LATERAL jsonb_array_elements(s.ranking_policy->'tiers') item
    WHERE r.season_id = s.id
      AND r.account_id = acct_row.account_id
      AND item->>'tier' = r.tier
      AND NOT app.check_retired_rank_reward(r.id, s.result_cutoff_ref);

    SELECT coalesce(sum(p.quantity), 0) INTO acct_credits_total
    FROM app.rank r
    JOIN app.ledger_operation o ON o.source_scope = 'rank_season_v1' AND o.source_ref = r.id::text
    JOIN app.ledger_posting p ON p.operation_id = o.id AND p.direction = 'credit'
    JOIN app.inventory_asset inv ON inv.id = p.inventory_asset_id
    JOIN app.asset_owner own ON own.id = inv.owner_id AND own.account_id = acct_row.account_id
    JOIN app.asset_definition asset ON asset.id = inv.asset_definition_id AND asset.currency_key = 'coin'
    WHERE r.season_id = s.id AND r.account_id = acct_row.account_id;

    SELECT coalesce(immediate_paid_coins, 0) INTO acct_immediate_paid
    FROM app.account_season_peak_payout
    WHERE account_id = acct_row.account_id AND season_id = s.id;

    IF acct_credits_total <> greatest(0, acct_expected_total - coalesce(acct_immediate_paid, 0)) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'final seasonal coin reward differs from the pinned tier net of instant peak payout';
    END IF;
  END LOOP;

  RETURN NULL;
END $$;

REVOKE ALL ON FUNCTION app.finalize_rank_season(uuid), app.check_rank_finalization_source()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 11. In-Postgres automated Collection Play Event Calendar materializer
--     (weekly recurring slots + 4-week Saturday Major rotation + Spoiler Phantom Previews
--      + Pre-Prerelease Thursday Sealed / Draft / Two-Headed Giant launch windows).
CREATE FUNCTION app.materialize_collection_calendar_horizon(p_days integer DEFAULT 14) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  horizon_days integer := least(greatest(coalesce(p_days, 14), 1), 60);
  base_date date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  day_offset integer;
  target_date date;
  iso_dow integer;
  slot_row app.collection_event_schedule;
  rel_row app.automated_release_schedule;
  major_formats text[] := ARRAY['legacy', 'pioneer', 'canadian-highlander', 'vintage'];
  major_titles text[] := ARRAY[
    'Saturday Legacy Major',
    'Saturday Pioneer Major',
    'Saturday Canadian Highlander Major',
    'Saturday Vintage Major'
  ];
  week_idx integer;
  eff_format text;
  eff_title text;
  safe_set_name text;
  event_ts timestamptz;
  inserted_count integer := 0;
  row_added integer := 0;
BEGIN
  FOR day_offset IN 0..horizon_days LOOP
    target_date := base_date + day_offset;
    iso_dow := extract(isodow FROM target_date)::integer - 1;
    week_idx := ((target_date - date '1970-01-05') / 7)::integer;

    FOR slot_row IN
      SELECT * FROM app.collection_event_schedule WHERE enabled AND weekday = iso_dow
    LOOP
      eff_format := slot_row.format_key;
      eff_title := slot_row.title;
      IF slot_row.event_kind = 'weekend_major_swiss' THEN
        eff_format := major_formats[(mod(abs(week_idx), 4)) + 1];
        eff_title := major_titles[(mod(abs(week_idx), 4)) + 1];
      END IF;
      event_ts := (target_date::timestamp + make_interval(hours => slot_row.utc_hour)) AT TIME ZONE 'UTC';

      INSERT INTO app.collection_scheduled_occurrence (
        idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at
      ) VALUES (
        slot_row.slot_key || ':' || to_char(target_date, 'YYYY-MM-DD'),
        slot_row.id,
        slot_row.event_kind,
        left(eff_title, 160),
        eff_format,
        NULL,
        event_ts
      ) ON CONFLICT (idempotency_key) DO NOTHING;

      GET DIAGNOSTICS row_added = ROW_COUNT;
      inserted_count := inserted_count + row_added;
    END LOOP;

    FOR rel_row IN SELECT * FROM app.automated_release_schedule LOOP
      safe_set_name := left(rel_row.set_name, 120);

      IF rel_row.phase = 'spoiler_phantom_preview'
         AND target_date < (rel_row.global_release_date - 8)
         AND iso_dow IN (4, 6) THEN
        event_ts := (target_date::timestamp + interval '19 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at
        ) VALUES (
          'phantom-preview:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'phantom_preview_constructed',
          safe_set_name || ' Phantom Preview Constructed',
          'future',
          rel_row.set_code,
          event_ts
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;
      END IF;

      IF rel_row.phase = 'pre_prerelease_live'
         AND target_date BETWEEN (rel_row.global_release_date - 8) AND (rel_row.global_release_date - 5) THEN
        event_ts := (target_date::timestamp + interval '18 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at
        ) VALUES (
          'prerelease-sealed:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_sealed',
          safe_set_name || ' Pre-Prerelease Sealed',
          'sealed',
          rel_row.set_code,
          event_ts
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        event_ts := (target_date::timestamp + interval '21 hours') AT TIME ZONE 'UTC';
        INSERT INTO app.collection_scheduled_occurrence (
          idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at
        ) VALUES (
          'prerelease-draft:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
          NULL,
          'quarterly_prerelease_draft',
          safe_set_name || ' Pre-Prerelease Draft',
          'draft',
          rel_row.set_code,
          event_ts
        ) ON CONFLICT (idempotency_key) DO NOTHING;
        GET DIAGNOSTICS row_added = ROW_COUNT;
        inserted_count := inserted_count + row_added;

        IF iso_dow IN (5, 6) THEN
          event_ts := (target_date::timestamp + interval '20 hours') AT TIME ZONE 'UTC';
          INSERT INTO app.collection_scheduled_occurrence (
            idempotency_key, schedule_id, event_kind, title, format_key, set_code, starts_at
          ) VALUES (
            'prerelease-2hg:' || lower(rel_row.set_code) || ':' || to_char(target_date, 'YYYY-MM-DD'),
            NULL,
            'quarterly_prerelease_two_headed_giant',
            safe_set_name || ' Pre-Prerelease 2HG',
            'sealed',
            rel_row.set_code,
            event_ts
          ) ON CONFLICT (idempotency_key) DO NOTHING;
          GET DIAGNOSTICS row_added = ROW_COUNT;
          inserted_count := inserted_count + row_added;
        END IF;
      END IF;
    END LOOP;
  END LOOP;

  RETURN inserted_count;
END $$;

-- 12. In-Postgres autonomous quarterly Ranked Season rollover & Quarterly Supply finalizer sweep.
CREATE FUNCTION app.sweep_quarterly_seasons_and_supply() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  now_ts timestamptz := clock_timestamp();
  cur_q_utc timestamp := date_trunc('quarter', now_ts AT TIME ZONE 'UTC');
  next_q_utc timestamp := cur_q_utc + interval '3 months';
  after_q_utc timestamp := cur_q_utc + interval '6 months';
  cur_q_start timestamptz := cur_q_utc AT TIME ZONE 'UTC';
  next_q_start timestamptz := next_q_utc AT TIME ZONE 'UTC';
  after_q_start timestamptz := after_q_utc AT TIME ZONE 'UTC';
  template_row record;
  ended_season record;
  open_ballot record;
  seasons_created integer := 0;
  seasons_finalized integer := 0;
  ballots_finalized integer := 0;
  sweep_errors integer := 0;
  added integer := 0;
BEGIN
  SELECT policy_ref, ranking_policy INTO template_row
  FROM app.season
  ORDER BY start_at DESC
  LIMIT 1;

  IF FOUND AND template_row.policy_ref IS NOT NULL AND template_row.ranking_policy IS NOT NULL THEN
    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM cur_q_utc)::bigint,
      extract(quarter FROM cur_q_utc)::bigint,
      cur_q_start,
      next_q_start,
      template_row.policy_ref,
      'active',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;

    INSERT INTO app.season (year, quarter, start_at, end_at, policy_ref, state, ranking_policy)
    VALUES (
      extract(year FROM next_q_utc)::bigint,
      extract(quarter FROM next_q_utc)::bigint,
      next_q_start,
      after_q_start,
      template_row.policy_ref,
      'planned',
      template_row.ranking_policy
    )
    ON CONFLICT (year, quarter) DO NOTHING;
    GET DIAGNOSTICS added = ROW_COUNT;
    seasons_created := seasons_created + added;
  END IF;

  FOR ended_season IN
    SELECT id FROM app.season
    WHERE end_at <= now_ts AND ranks_finalized_at IS NULL
    ORDER BY start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_rank_season(ended_season.id);
      seasons_finalized := seasons_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_rank_season(%) failed: % (%)', ended_season.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  -- Quarter-start activation gate: only finalize quarterly supply once s.start_at is reached.
  FOR open_ballot IN
    SELECT s.id
    FROM app.season s
    JOIN app.command_receipt r
      ON r.principal_key = 'supply-season:' || s.id::text
     AND r.scope = 'supply_ballot_open_v1'
     AND r.state = 'accepted'
    WHERE now_ts >= s.start_at
      AND NOT EXISTS (
        SELECT 1 FROM app.command_receipt done
        WHERE done.principal_key = 'supply-season:' || s.id::text
          AND done.scope = 'supply_ballot_result_v1'
          AND done.state = 'accepted'
      )
    ORDER BY s.start_at ASC
  LOOP
    BEGIN
      PERFORM app.finalize_quarterly_supply(open_ballot.id);
      ballots_finalized := ballots_finalized + 1;
    EXCEPTION
      WHEN serialization_failure THEN
        NULL;
      WHEN OTHERS THEN
        sweep_errors := sweep_errors + 1;
        RAISE WARNING 'finalize_quarterly_supply(%) failed: % (%)', open_ballot.id, SQLERRM, SQLSTATE;
    END;
  END LOOP;

  RETURN jsonb_build_object(
    'seasonsCreated', seasons_created,
    'seasonsFinalized', seasons_finalized,
    'ballotsFinalized', ballots_finalized,
    'errors', sweep_errors
  );
END $$;

-- 13. Unified Fly scale-to-zero wake helper for external data sync domains.
CREATE FUNCTION app.enqueue_automation_sync_wake(p_domains text[]) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  secret_value text;
BEGIN
  IF p_domains IS NULL OR cardinality(p_domains) = 0 THEN
    RETURN NULL;
  END IF;

  SELECT decrypted_secret INTO secret_value
  FROM vault.decrypted_secrets
  WHERE name = 'spellwake_reconcile_secret'
  LIMIT 1;

  IF secret_value IS NULL OR length(secret_value) < 32 THEN
    RETURN NULL;
  END IF;

  RETURN net.http_post(
    url := 'https://spellwake-api.fly.dev/v1/internal/reconcile',
    headers := jsonb_build_object(
      'Content-Type', 'application/json',
      'x-spellwake-reconcile', secret_value
    ),
    body := jsonb_build_object('domains', to_jsonb(p_domains)),
    timeout_milliseconds := 25000
  );
END $$;

REVOKE ALL ON FUNCTION
  app.materialize_collection_calendar_horizon(integer),
  app.sweep_quarterly_seasons_and_supply(),
  app.enqueue_automation_sync_wake(text[])
FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- 14. Register unified Supabase pg_cron jobs (zero Temporal Cloud, zero GitHub Actions DB ops).
DO $schedule_zero_upkeep$
BEGIN
  IF to_regclass('cron.job') IS NOT NULL
     AND to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule(
      'spellwake-sync-6h-mtg-data',
      '15 */6 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['scryfall_catalog', 'mtgjson_sealed']);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-calendar-daily',
      '5 0 * * *',
      $cmd$SELECT app.materialize_collection_calendar_horizon(14);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-prices-daily',
      '0 12 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['daily_prices']);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-msrp-daily',
      '30 12 * * *',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['sealed_msrp']);$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-supply-and-seasons-hourly',
      '0 * * * *',
      $cmd$SELECT app.sweep_quarterly_seasons_and_supply();$cmd$
    );
    PERFORM cron.schedule(
      'spellwake-weekly-community-rules',
      '0 5 * * 1',
      $cmd$SELECT app.enqueue_automation_sync_wake(ARRAY['commander_brackets', 'canlander_points', 'ai_system_pool']);$cmd$
    );
  END IF;
END $schedule_zero_upkeep$;

COMMIT;
