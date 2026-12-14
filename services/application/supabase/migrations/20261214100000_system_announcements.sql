-- Publication and presentation are independent of the paginated Messages inbox.
BEGIN;

CREATE TABLE app.system_announcement (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_key text NOT NULL UNIQUE,
  kind text NOT NULL CHECK (kind IN ('announcement','ban_update','format_update','rotation','watchlist_update','season_reveal')),
  format_key text REFERENCES app.format(key),
  title text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 160),
  summary text NOT NULL CHECK (length(btrim(summary)) BETWEEN 1 AND 2000),
  printing_id uuid,
  publish_at timestamptz NOT NULL DEFAULT statement_timestamp() CHECK (isfinite(publish_at)),
  effective_at timestamptz CHECK (isfinite(effective_at)),
  expires_at timestamptz CHECK (isfinite(expires_at) AND expires_at > publish_at)
);
CREATE INDEX system_announcement_publication ON app.system_announcement(publish_at DESC, id DESC);
CREATE TABLE app.system_announcement_seen (
  account_id uuid NOT NULL REFERENCES app.account ON DELETE CASCADE,
  announcement_id uuid NOT NULL REFERENCES app.system_announcement ON DELETE CASCADE,
  seen_at timestamptz NOT NULL DEFAULT statement_timestamp(),
  PRIMARY KEY (account_id, announcement_id)
);
ALTER TABLE app.system_announcement ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.system_announcement FORCE ROW LEVEL SECURITY;
ALTER TABLE app.system_announcement_seen ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.system_announcement_seen FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.system_announcement, app.system_announcement_seen
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- A stable operator key makes retries safe. Only unpublished copy can be revised.
CREATE FUNCTION app.publish_system_announcement(
  p_key text, p_title text, p_summary text, p_kind text DEFAULT 'announcement',
  p_format text DEFAULT NULL, p_publish_at timestamptz DEFAULT statement_timestamp(),
  p_expires_at timestamptz DEFAULT NULL, p_printing_id uuid DEFAULT NULL
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE result uuid;
BEGIN
  IF p_key IS NULL OR p_key !~ '^[a-z0-9][a-z0-9_-]{2,80}$' THEN
    RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='invalid announcement key';
  END IF;
  INSERT INTO app.system_announcement AS a
    (event_key, kind, format_key, title, summary, printing_id, publish_at, expires_at)
  VALUES ('manual:' || p_key, p_kind, p_format, btrim(p_title), btrim(p_summary),
          p_printing_id, p_publish_at, p_expires_at)
  ON CONFLICT (event_key) DO UPDATE SET
    kind=excluded.kind, format_key=excluded.format_key, title=excluded.title, summary=excluded.summary,
    printing_id=excluded.printing_id, publish_at=excluded.publish_at, expires_at=excluded.expires_at
  WHERE a.publish_at > statement_timestamp()
  RETURNING id INTO result;
  RETURN coalesce(result, (SELECT id FROM app.system_announcement WHERE event_key='manual:' || p_key));
END $$;

-- Fetching never consumes a notice. Only an actually presented ID gets a receipt.
CREATE FUNCTION app.read_my_system_announcements() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id();
BEGIN
  IF NOT EXISTS (SELECT FROM app.account WHERE id=actor AND state='active') THEN RETURN NULL; END IF;
  RETURN jsonb_build_object('accountId', actor, 'items', coalesce((
    SELECT jsonb_agg(jsonb_build_object(
      'id', a.id, 'kind', a.kind, 'formatKey', a.format_key, 'title', a.title,
      'summary', a.summary, 'printingId', a.printing_id,
      'publishAt', a.publish_at, 'effectiveAt', a.effective_at
    ) ORDER BY a.publish_at DESC, a.id DESC)
    FROM (
      SELECT * FROM app.system_announcement n
      WHERE n.publish_at <= statement_timestamp()
        AND (n.expires_at IS NULL OR n.expires_at > statement_timestamp())
        AND NOT EXISTS (SELECT FROM app.system_announcement_seen s
                        WHERE s.account_id=actor AND s.announcement_id=n.id)
      ORDER BY n.publish_at DESC, n.id DESC LIMIT 10
    ) a
  ), '[]'::jsonb));
END $$;

CREATE FUNCTION app.acknowledge_system_announcement(p_account uuid, p_id uuid) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF p_account IS DISTINCT FROM app.current_account_id() OR
     NOT EXISTS (SELECT FROM app.account WHERE id=p_account AND state='active') THEN RETURN false; END IF;
  INSERT INTO app.system_announcement_seen(account_id, announcement_id)
    SELECT p_account, id FROM app.system_announcement
    WHERE id=p_id AND publish_at <= statement_timestamp()
      AND (expires_at IS NULL OR expires_at > statement_timestamp())
    ON CONFLICT DO NOTHING;
  RETURN EXISTS (SELECT FROM app.system_announcement_seen WHERE account_id=p_account AND announcement_id=p_id);
END $$;
REVOKE ALL ON FUNCTION
  app.publish_system_announcement(text,text,text,text,text,timestamptz,timestamptz,uuid),
  app.read_my_system_announcements(), app.acknowledge_system_announcement(uuid,uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.publish_system_announcement(text,text,text,text,text,timestamptz,timestamptz,uuid)
  TO service_role;
GRANT EXECUTE ON FUNCTION app.read_my_system_announcements(), app.acknowledge_system_announcement(uuid,uuid)
  TO authenticated;

-- Mirror scheduled copy transactionally. The read gate uses database time, even
-- when cron has not yet delivered the personalized Crucible inbox entries.
CREATE FUNCTION app.sync_crucible_announcement() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_OP='DELETE' THEN
    DELETE FROM app.system_announcement WHERE event_key='crucible:' || OLD.release_key;
  ELSIF NEW.canceled_at IS NOT NULL OR NOT NEW.notify_players THEN
    DELETE FROM app.system_announcement WHERE event_key='crucible:' || NEW.release_key;
  ELSIF TG_OP='UPDATE' AND OLD.legality_synced_at IS NULL AND NEW.legality_synced_at IS NOT NULL
        AND NEW.kind IN ('season_reveal','ban_update') AND NEW.effective_at > NEW.publish_at THEN
    -- An advance reveal and the actual rule change are distinct. Retire the
    -- preview so returning players only get the live version.
    UPDATE app.system_announcement SET expires_at=NEW.effective_at
      WHERE event_key='crucible:' || NEW.release_key;
    INSERT INTO app.system_announcement
      (event_key, kind, format_key, title, summary, printing_id, publish_at)
    VALUES ('effective:' || NEW.release_key,
            CASE WHEN NEW.kind='season_reveal' THEN 'rotation' ELSE 'ban_update' END,
            'crucible', CASE WHEN NEW.kind='season_reveal' THEN 'Crucible has rotated'
                            ELSE 'Crucible ban list updated' END,
            NEW.title || ' is now in effect. Check your Crucible decks before your next game.',
            NEW.printing_id, NEW.effective_at)
    ON CONFLICT DO NOTHING;
  ELSE
    INSERT INTO app.system_announcement
      (event_key, kind, format_key, title, summary, printing_id, publish_at, effective_at)
    VALUES ('crucible:' || NEW.release_key, NEW.kind, 'crucible', NEW.title, NEW.summary,
            NEW.printing_id, NEW.publish_at, NEW.effective_at)
    ON CONFLICT (event_key) DO UPDATE SET
      kind=excluded.kind, title=excluded.title, summary=excluded.summary,
      printing_id=excluded.printing_id, publish_at=excluded.publish_at, effective_at=excluded.effective_at;
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.sync_crucible_announcement()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER sync_crucible_announcement
  AFTER INSERT OR DELETE OR UPDATE OF kind,title,summary,printing_id,publish_at,effective_at,notify_players,canceled_at,legality_synced_at
  ON app.crucible_scheduled_release FOR EACH ROW EXECUTE FUNCTION app.sync_crucible_announcement();
INSERT INTO app.system_announcement
  (event_key, kind, format_key, title, summary, printing_id, publish_at, effective_at)
SELECT 'crucible:' || release_key, kind, 'crucible', title, summary, printing_id, publish_at, effective_at
FROM app.crucible_scheduled_release
WHERE notify_players AND canceled_at IS NULL AND published_notified_at IS NULL;

-- Announce the rules revision shipped alongside the December bracket migration.
INSERT INTO app.system_announcement(event_key, kind, format_key, title, summary, publish_at, expires_at)
VALUES ('commander:2026-12-14','format_update','commander','Commander brackets have changed',
        'One permanent fast mana Game Changer puts a deck in Bracket 4 or higher. Four of those cards or seven Game Changers total put it in Bracket 5. Sol Ring doesn’t count toward either limit.',
        '2026-12-14 00:00:00Z','2027-01-14 00:00:00Z');

CREATE FUNCTION app.announce_commander_manifest() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE previous app.commander_bracket_manifest;
BEGIN
  SELECT * INTO previous FROM app.commander_bracket_manifest WHERE id <> NEW.id
    ORDER BY published_at DESC, id DESC LIMIT 1;
  IF FOUND AND (previous.game_changer_count <> NEW.game_changer_count OR
    NOT (previous.permanent_fast_mana_card_names @> NEW.permanent_fast_mana_card_names
     AND previous.permanent_fast_mana_card_names <@ NEW.permanent_fast_mana_card_names)) THEN
    INSERT INTO app.system_announcement(event_key, kind, format_key, title, summary)
    VALUES ('commander:' || NEW.id, 'format_update', 'commander', 'Commander brackets updated',
      'The Game Changer or permanent fast mana list changed. Check the bracket on your Commander decks before your next game.');
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.announce_commander_manifest()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE TRIGGER announce_commander_manifest AFTER INSERT ON app.commander_bracket_manifest
  FOR EACH ROW EXECUTE FUNCTION app.announce_commander_manifest();

-- Keep only a pointer per format. An interrupted chunked import is never a baseline.
CREATE TABLE app.system_announcement_baseline (
  format_id uuid PRIMARY KEY REFERENCES app.format,
  revision_id uuid NOT NULL REFERENCES app.legality_revision
);
ALTER TABLE app.system_announcement_baseline ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.system_announcement_baseline FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.system_announcement_baseline
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
INSERT INTO app.system_announcement_baseline
SELECT f.id, latest.id FROM app.format f
CROSS JOIN LATERAL (
  SELECT r.id FROM app.legality_revision r
  WHERE EXISTS (SELECT FROM app.card_legality c WHERE c.format_id=f.id AND c.legality_revision_id=r.id)
  ORDER BY r.effective_at DESC, r.imported_at DESC, r.id DESC LIMIT 1
) latest;

-- The restricted subset is small. Avoid joining every legal card in all
-- constructed formats on the final chunk of each daily import.
CREATE INDEX card_legality_restrictions ON app.card_legality(legality_revision_id,format_id,definition_id)
  INCLUDE(status) WHERE status IN ('banned','restricted');

CREATE FUNCTION app.announce_legality_changes(p_revision uuid, p_formats text[]) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt record;
  prev app.legality_revision;
  current_rev app.legality_revision;
  changes text;
  departures integer;
BEGIN
  SELECT * INTO STRICT current_rev FROM app.legality_revision WHERE id=p_revision;
  FOR fmt IN SELECT id, key, name FROM app.format WHERE key=ANY(p_formats) ORDER BY id LOOP
    IF NOT EXISTS (SELECT FROM app.card_legality WHERE legality_revision_id=p_revision AND format_id=fmt.id)
      THEN CONTINUE; END IF;
    INSERT INTO app.system_announcement_baseline VALUES(fmt.id, p_revision) ON CONFLICT DO NOTHING;
    SELECT r.* INTO STRICT prev FROM app.system_announcement_baseline b
      JOIN app.legality_revision r ON r.id=b.revision_id WHERE b.format_id=fmt.id FOR UPDATE OF b;
    IF (prev.effective_at, prev.imported_at, prev.id) >=
       (current_rev.effective_at, current_rev.imported_at, current_rev.id) THEN CONTINUE; END IF;
    UPDATE app.system_announcement_baseline SET revision_id=p_revision WHERE format_id=fmt.id;

    -- The scheduled copy owns these changes, including an explicit notify_players=false.
    IF fmt.key='crucible' AND EXISTS (
      SELECT FROM app.crucible_scheduled_release WHERE canceled_at IS NULL
      AND kind IN ('ban_update','season_reveal') AND effective_at > prev.effective_at
      AND effective_at <= current_rev.effective_at
    ) THEN CONTINUE; END IF;

    WITH before_pool AS (
      SELECT definition_id, status FROM app.card_legality
      WHERE legality_revision_id=prev.id AND format_id=fmt.id
        AND status IN ('banned','restricted')
    ), after_pool AS (
      SELECT definition_id, status FROM app.card_legality
      WHERE legality_revision_id=p_revision AND format_id=fmt.id
        AND status IN ('banned','restricted')
    ), diff AS (
      SELECT definition_id, CASE
        WHEN n.status='banned' THEN 'Banned'
        WHEN n.status='restricted' THEN 'Restricted'
        WHEN EXISTS (SELECT FROM app.card_legality c WHERE c.definition_id=o.definition_id
                     AND c.format_id=fmt.id AND c.legality_revision_id=p_revision AND c.status='legal')
          THEN 'Now legal'
      END AS action
      FROM before_pool o FULL JOIN after_pool n USING (definition_id)
      WHERE n.status IS DISTINCT FROM o.status
    ), grouped AS (
      SELECT action, count(*) AS total, (array_agg(d.name ORDER BY d.name, d.id))[1:8] AS names
      FROM diff JOIN app.card_definition d ON d.id=definition_id
      WHERE action IS NOT NULL GROUP BY action
    )
    SELECT string_agg(action || ' — ' || array_to_string(names, ', ') ||
             CASE WHEN total>8 THEN ' and ' || (total-8) || ' more' ELSE '' END, E'\n' ORDER BY action)
      INTO changes FROM grouped;

    -- Ignore individual catalogue corrections and new sets entering the pool.
    IF fmt.key IN ('standard','crucible') THEN
      SELECT count(*) INTO departures FROM app.card_legality o
      WHERE o.legality_revision_id=prev.id AND o.format_id=fmt.id AND o.status='legal'
        AND NOT EXISTS (SELECT FROM app.card_legality n WHERE n.definition_id=o.definition_id
                        AND n.legality_revision_id=p_revision AND n.format_id=fmt.id);
    ELSE
      departures := 0;
    END IF;
    IF departures >= 50 THEN
      INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary)
      VALUES ('rotation:' || fmt.key || ':' || p_revision, 'rotation', fmt.key, fmt.name || ' has rotated',
        departures || ' cards have rotated out of ' || fmt.name || '. Check your decks before your next game.');
    END IF;
    IF changes IS NOT NULL THEN
      INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary)
      VALUES ('legality:' || fmt.key || ':' || p_revision, 'ban_update', fmt.key,
              fmt.name || ' ban list updated', left(changes,2000));
    END IF;
  END LOOP;
END $$;
REVOKE ALL ON FUNCTION app.announce_legality_changes(uuid,text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Extend the two existing publishers in place, preserving their signatures, grants
-- and existing reconciliation. Fail migration if the insertion points ever drift.
DO $patch$
DECLARE
  src text;
  marker text := 'IF coalesce(p_finalize, false) THEN';
BEGIN
  src := pg_get_functiondef('app.publish_dynamic_card_legalities_chunk(uuid,text,text[],jsonb,boolean)'::regprocedure);
  IF strpos(src,marker)=0 THEN RAISE EXCEPTION 'dynamic legality finalize hook missing'; END IF;
  EXECUTE replace(src,marker,marker || E'\n    PERFORM app.announce_legality_changes(v_rev_id,p_format_keys);');
  src := pg_get_functiondef('app.publish_crucible_legality(text,text[],text[])'::regprocedure);
  marker := 'INTO v_legal_count, v_banned_count';
  IF strpos(src,marker)=0 THEN RAISE EXCEPTION 'Crucible legality hook missing'; END IF;
  marker := 'IF to_regprocedure(''app.reconcile_ai_system_pool_legality()'') IS NOT NULL THEN';
  IF strpos(src,marker)=0 THEN RAISE EXCEPTION 'Crucible reconciliation hook missing'; END IF;
  EXECUTE replace(src,marker, E'PERFORM app.announce_legality_changes(v_target_rev,ARRAY[''crucible'']);\n  ' || marker);
END $patch$;
COMMIT;
