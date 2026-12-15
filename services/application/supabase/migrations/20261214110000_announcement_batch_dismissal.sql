BEGIN;

-- Dismiss exactly the snapshot that opened, including skipped items. An update
-- published later stays unread even if its publication date was backdated.
CREATE FUNCTION app.acknowledge_system_announcement_batch(p_account uuid,p_ids uuid[]) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF p_account IS DISTINCT FROM app.current_account_id()
     OR NOT EXISTS (SELECT FROM app.account WHERE id=p_account AND state='active')
     OR coalesce(cardinality(p_ids),0)=0 THEN RETURN false; END IF;
  INSERT INTO app.system_announcement_seen(account_id,announcement_id)
    SELECT p_account,id FROM app.system_announcement
    WHERE id=ANY(p_ids) AND publish_at<=statement_timestamp()
      AND (expires_at IS NULL OR expires_at>statement_timestamp())
    ORDER BY id
    ON CONFLICT DO NOTHING;
  RETURN true;
END $$;
REVOKE ALL ON FUNCTION app.acknowledge_system_announcement_batch(uuid,uuid[])
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.acknowledge_system_announcement_batch(uuid,uuid[]) TO authenticated;

CREATE OR REPLACE FUNCTION app.read_my_system_announcements() RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE actor uuid := app.current_account_id();
BEGIN
  IF NOT EXISTS (SELECT FROM app.account WHERE id=actor AND state='active') THEN RETURN NULL; END IF;
  -- Bound full artwork resolution to ten. Include only the identities beyond
  -- that page so a dismissal cannot immediately open an older page of banners.
  RETURN (
    WITH pending AS MATERIALIZED (
      SELECT n.* FROM app.system_announcement n
      WHERE n.publish_at <= statement_timestamp()
        AND (n.expires_at IS NULL OR n.expires_at > statement_timestamp())
        AND NOT EXISTS (SELECT FROM app.system_announcement_seen s
                        WHERE s.account_id=actor AND s.announcement_id=n.id)
      ORDER BY n.publish_at DESC,n.id DESC
    )
    SELECT jsonb_build_object('accountId',actor,
      'olderIds', ARRAY(SELECT id FROM pending ORDER BY publish_at DESC,id DESC OFFSET 10),
      'items', coalesce((
    SELECT jsonb_agg(jsonb_build_object(
      'id', a.id, 'kind', a.kind, 'formatKey', a.format_key, 'title', a.title,
      'reveal', app.announcement_reveal(a::app.system_announcement), 'summary', a.summary, 'printingId', a.printing_id,
      'publishAt', a.publish_at, 'effectiveAt', a.effective_at
    ) || CASE WHEN a.kind='supply_vote' THEN jsonb_build_object('closesAt',a.expires_at)
              ELSE '{}'::jsonb END ORDER BY a.publish_at DESC, a.id DESC)
    FROM (SELECT * FROM pending ORDER BY publish_at DESC,id DESC LIMIT 10) a
    ), '[]'::jsonb))
  );
END $$;
COMMIT;
