-- Carry identities alongside readable copy. Never split on commas in a card name.
BEGIN;
ALTER TABLE app.system_announcement ADD COLUMN subjects jsonb NOT NULL DEFAULT '[]'
  CHECK (jsonb_typeof(subjects)='array');

CREATE OR REPLACE FUNCTION app.announce_legality_changes(p_revision uuid, p_formats text[]) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt record;
  prev app.legality_revision;
  current_rev app.legality_revision;
  changes text;
  subjects jsonb;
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
      SELECT action, count(*) AS total, (array_agg(d.name ORDER BY d.name, d.id))[1:8] AS names,
             jsonb_agg(jsonb_build_object('action',action,'name',d.name,'oracle',d.oracle_ref)
                       ORDER BY d.name,d.id) AS entries
      FROM diff JOIN app.card_definition d ON d.id=definition_id
      WHERE action IS NOT NULL GROUP BY action
    )
    SELECT string_agg(action || ' — ' || array_to_string(names, ', ') ||
             CASE WHEN total>8 THEN ' and ' || (total-8) || ' more' ELSE '' END, E'\n' ORDER BY action), jsonb_agg(entries ORDER BY action)
      INTO changes, subjects FROM grouped;

    IF changes IS NOT NULL THEN
      INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary,subjects)
      VALUES ('legality:' || fmt.key || ':' || p_revision, 'ban_update', fmt.key,
              fmt.name || ' ban list updated', left(changes,2000), jsonb_path_query_array(subjects,'$[*][*]'));
    END IF;
  END LOOP;
END $$;

CREATE OR REPLACE FUNCTION app.publish_format_membership(
  p_format text, p_members jsonb, p_exited text[], p_observed_at timestamptz
) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  prev app.format_announcement_membership;
  members_now jsonb := p_members;
  scheduled_key text;
  removed text;
  added text;
  heading text;
  copy text;
  diff_subjects jsonb;
BEGIN
  IF p_format IS NULL OR p_format NOT IN ('standard','crucible','commander')
     OR p_observed_at IS NULL OR NOT isfinite(p_observed_at)
     OR p_members IS NULL OR jsonb_typeof(p_members)<>'object' OR p_members='{}'
     OR p_exited IS NULL OR array_position(p_exited,NULL) IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='invalid format snapshot';
  END IF;
  IF EXISTS (
    SELECT FROM jsonb_each(p_members)
    WHERE jsonb_typeof(value)<>'string' OR btrim(value #>> '{}')=''
       OR CASE WHEN p_format='commander' THEN key !~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
               ELSE key !~ '^[A-Z0-9]{2,8}$' END
  ) OR p_members ?| p_exited THEN
    RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='invalid format member';
  END IF;

  IF p_format='standard' THEN
    -- The calendar also lists digital-only sets. Only the Spellwake paper
    -- catalogue can introduce sets to the rotation notice.
    SELECT jsonb_object_agg(m.key,m.value) INTO members_now
    FROM jsonb_each(p_members) m
    WHERE EXISTS (SELECT FROM app.card_set s WHERE upper(s.code)=m.key);
    IF members_now IS NULL THEN
      RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='no Standard paper sets';
    END IF;
  END IF;

  INSERT INTO app.format_announcement_membership VALUES(p_format,members_now,p_observed_at)
    ON CONFLICT DO NOTHING;
  SELECT * INTO STRICT prev FROM app.format_announcement_membership
    WHERE format_key=p_format FOR UPDATE;
  IF prev.observed_at >= p_observed_at THEN RETURN false; END IF;

  IF p_format='standard' THEN
    -- Missing, postponed or undated entries never count as exits. Preserve
    -- their identity until the feed explicitly confirms the departure.
    members_now := (prev.members - p_exited) || members_now;
  END IF;
  UPDATE app.format_announcement_membership SET members=members_now,observed_at=p_observed_at
    WHERE format_key=p_format;
  IF prev.members=members_now THEN RETURN false; END IF;

  SELECT string_agg(value, ', ' ORDER BY value,key) INTO removed
    FROM jsonb_each_text(prev.members) WHERE NOT members_now ? key;
  SELECT string_agg(value, ', ' ORDER BY value,key) INTO added
    FROM jsonb_each_text(members_now) WHERE NOT prev.members ? key;

  IF p_format='commander' THEN
    IF removed IS NULL AND added IS NULL THEN RETURN false; END IF;
    heading := 'Commander Game Changers updated';
    copy := concat_ws(E'\n', 'Added — ' || added, 'Removed — ' || removed);
  ELSE
    IF removed IS NULL THEN RETURN false; END IF;
    heading := initcap(p_format) || ' has rotated';
    copy := concat_ws(E'\n', 'Rotated out — ' || removed, 'Rotated in — ' || added);
  END IF;

  -- Preserve exact keys even when a title contains punctuation or the text summary is capped.
  SELECT jsonb_agg(
    CASE WHEN p_format='commander' THEN
      jsonb_build_object('action',CASE WHEN entering THEN 'Added' ELSE 'Removed' END,
                         'name',value,'oracle','scryfall:oracle:'||key)
    ELSE
      jsonb_build_object('action',CASE WHEN entering THEN 'Rotated in' ELSE 'Rotated out' END,
                         'name',value,'code',key)
    END ORDER BY (entering=(p_format='commander')) DESC,value,key)
  INTO diff_subjects FROM (
    SELECT false AS entering,key,value FROM jsonb_each_text(prev.members) WHERE NOT members_now ? key
    UNION ALL
    SELECT true,key,value FROM jsonb_each_text(members_now) WHERE NOT prev.members ? key
  ) diff;

  IF p_format='crucible' THEN
    -- Persist the actual incoming AND outgoing sets with the original release.
    -- Its effective notice may be created before or after the catalogue wake.
    SELECT release_key INTO scheduled_key FROM app.crucible_scheduled_release
    WHERE kind='season_reveal' AND canceled_at IS NULL
      AND effective_at > prev.observed_at AND effective_at <= p_observed_at
    ORDER BY effective_at DESC, id DESC LIMIT 1;
    IF FOUND THEN
      UPDATE app.system_announcement SET subjects=diff_subjects
      WHERE event_key='crucible:'||scheduled_key;
      RETURN false;
    END IF;
  END IF;

  INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary,subjects)
  VALUES ('membership:' || p_format || ':' || gen_random_uuid(),
          CASE WHEN p_format='commander' THEN 'format_update' ELSE 'rotation' END,
          p_format,heading,left(copy,2000),diff_subjects);
  RETURN true;
END $$;

CREATE OR REPLACE FUNCTION app.announce_commander_manifest() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE previous text[];
BEGIN
  SELECT permanent_fast_mana_card_names INTO previous FROM app.commander_bracket_manifest
    WHERE id <> NEW.id ORDER BY published_at DESC,id DESC LIMIT 1;
  IF FOUND AND NOT (previous @> NEW.permanent_fast_mana_card_names
                    AND previous <@ NEW.permanent_fast_mana_card_names) THEN
    INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary,subjects)
    VALUES ('commander:' || NEW.id, 'format_update', 'commander', 'Commander brackets updated',
      'The permanent fast mana list changed. Check the bracket on your Commander decks before your next game.',
      (SELECT jsonb_agg(jsonb_build_object('action',action,'name',name) ORDER BY action,name)
        FROM (
          SELECT DISTINCT 'Added' AS action,name FROM unnest(NEW.permanent_fast_mana_card_names) name
            WHERE NOT name=ANY(previous)
          UNION ALL
          SELECT DISTINCT 'Removed',name FROM unnest(previous) name
            WHERE NOT name=ANY(NEW.permanent_fast_mana_card_names)
        ) changed));
  END IF;
  RETURN NULL;
END $$;

-- Only allowlisted fields from the exact published release may reach the client.
-- The advance and effective notices share the same subject list.
CREATE FUNCTION app.crucible_reveal_subjects(r app.crucible_scheduled_release)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path='' AS $$
DECLARE
  result jsonb;
  cutoff timestamptz := ((r.effective_at AT TIME ZONE 'UTC') + interval '9 months') AT TIME ZONE 'UTC';
BEGIN
  IF r.publish_at > statement_timestamp() OR r.canceled_at IS NOT NULL OR NOT r.notify_players THEN
    RETURN '[]';
  END IF;
  IF r.kind IN ('ban_update','watchlist_update') THEN
    SELECT jsonb_agg(jsonb_build_object('action',action,'name',name,'printingId',printing)
                     ORDER BY pos, name, printing)
    INTO result FROM (
      SELECT 1 AS pos, CASE WHEN r.kind='ban_update' THEN 'Banned' ELSE 'Watching' END AS action,
             entry->>'cardName' AS name, entry->>'printingId' AS printing
      FROM jsonb_array_elements(r.payload->(CASE WHEN r.kind='ban_update' THEN 'addBans' ELSE 'addWatchlist' END)) entry
      UNION ALL
      SELECT 2, CASE WHEN r.kind='ban_update' THEN 'Now legal' ELSE 'Off watchlist' END, name, NULL
      FROM jsonb_array_elements_text(r.payload->(CASE WHEN r.kind='ban_update' THEN 'removeBans' ELSE 'removeWatchlist' END)) name
    ) changes WHERE btrim(name)<>'';
  ELSIF r.kind='season_reveal' THEN
    -- Same override and UTC block cutoff as the quarterly supply publisher.
    WITH incoming AS (
      SELECT upper(btrim(code)) AS code FROM jsonb_array_elements_text(r.payload->'incomingSetCodes') code
    ), codes AS (
      SELECT code FROM incoming
      UNION
      SELECT upper(btrim(s->>'code')) FROM jsonb_array_elements(r.payload#>'{season,blocks}') b
      CROSS JOIN LATERAL jsonb_array_elements(b->'sets') s
      WHERE NOT EXISTS (SELECT FROM incoming)
        AND CASE WHEN b->>'rotatesOutAt' ~ '^\d{4}-\d{2}-\d{2}$'
                 THEN (b->>'rotatesOutAt')::timestamp AT TIME ZONE 'UTC'
                 ELSE (b->>'rotatesOutAt')::timestamptz END > cutoff
    )
    SELECT jsonb_agg(jsonb_build_object('action','Rotated in','code',code,'name',code) ORDER BY code)
    INTO result FROM codes WHERE code ~ '^[A-Z0-9]{2,8}$';
  END IF;
  RETURN coalesce(result,'[]');
EXCEPTION WHEN data_exception THEN
  -- Legacy editorial payloads can be incomplete. Always keep the notice readable.
  RETURN '[]';
END $$;
REVOKE ALL ON FUNCTION app.crucible_reveal_subjects(app.crucible_scheduled_release)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Resolve imagery only for visible, unread rows. Keep the name when the catalogue
-- has not caught up yet. No arbitrary remote URLs or private release data leave Postgres.
CREATE FUNCTION app.announcement_reveal(a app.system_announcement)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY INVOKER SET search_path='' AS $$
DECLARE
  items jsonb := a.subjects;
  result jsonb;
BEGIN
  IF a.event_key LIKE 'crucible:%' OR a.event_key LIKE 'effective:%' THEN
    SELECT CASE WHEN r.kind='season_reveal' AND r.effective_at<=statement_timestamp()
                      AND preview.subjects<>'[]' THEN preview.subjects
                ELSE app.crucible_reveal_subjects(r) END INTO items
    FROM app.crucible_scheduled_release r
    LEFT JOIN app.system_announcement preview ON preview.event_key='crucible:'||r.release_key
    WHERE r.release_key=split_part(a.event_key,':',2) AND r.canceled_at IS NULL
      AND r.notify_players AND r.publish_at<=statement_timestamp();
  END IF;
  SELECT jsonb_agg(jsonb_build_object(
    'action',item->>'action',
    'name',coalesce(s.name,item->>'name'),
    'code',item->>'code',
    'printingId',CASE WHEN item ? 'code' THEN
        substring(s.key_art_url FROM '/([0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12})\.jpg')
      WHEN item->>'printingId' ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' THEN item->>'printingId'
      ELSE (
        SELECT substr(p.external_printing_ref,10)
        FROM app.card_definition d JOIN app.printing p ON p.definition_id=d.id
        JOIN app.card_set ps ON ps.id=p.set_id
        WHERE (d.oracle_ref=item->>'oracle' OR
               (item->>'oracle' IS NULL AND lower(d.name)=lower(item->>'name')))
          AND p.external_printing_ref ~ '^scryfall:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
        ORDER BY (p.language='en') DESC, (ps.set_type IN ('expansion','core','masters','draft_innovation')) DESC,
                 (p.finish='nonfoil') DESC, ps.released_at DESC NULLS LAST, length(p.collector_number),
                 p.collector_number, p.id
        LIMIT 1
      ) END
    ) ORDER BY pos)
  INTO result FROM jsonb_array_elements(items) WITH ORDINALITY AS x(item,pos)
  LEFT JOIN app.card_set s ON s.code=item->>'code'
  WHERE pos<=100;
  RETURN jsonb_build_object(
    'items',coalesce(result,'[]'),
    'summaryInItems',(a.event_key LIKE 'legality:%' OR a.event_key LIKE 'membership:%')
                     AND jsonb_array_length(a.subjects) BETWEEN 1 AND 100,
    'brackets',a.event_key='commander:2026-12-14'
  );
END $$;
REVOKE ALL ON FUNCTION app.announcement_reveal(app.system_announcement)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.read_my_system_announcements() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id();
BEGIN
  IF NOT EXISTS (SELECT FROM app.account WHERE id=actor AND state='active') THEN RETURN NULL; END IF;
  RETURN jsonb_build_object('accountId', actor, 'items', coalesce((
    SELECT jsonb_agg(jsonb_build_object(
      'id', a.id, 'kind', a.kind, 'formatKey', a.format_key, 'title', a.title,
      'reveal', app.announcement_reveal(a::app.system_announcement), 'summary', a.summary, 'printingId', a.printing_id,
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
COMMIT;
