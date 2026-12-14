-- A ballot is open only after its manifest has been accepted. Replays of
-- open_supply_ballot return the prior receipt without opening a second vote.
BEGIN;

ALTER TABLE app.system_announcement DROP CONSTRAINT system_announcement_kind_check,
  ADD CONSTRAINT system_announcement_kind_check CHECK (
    kind IN ('announcement','ban_update','format_update','rotation','watchlist_update','season_reveal')
    OR (kind='supply_vote' AND event_key LIKE 'supply-vote:%' AND expires_at IS NOT NULL)
  );

CREATE FUNCTION app.announce_supply_vote() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  notice_key text := 'supply-vote:' || NEW.target_ref;
  cutoff timestamptz;
BEGIN
  IF NEW.scope='supply_ballot_result_v1' THEN
    -- A finalized ballot is never actionable, even if it was closed early.
    UPDATE app.system_announcement SET expires_at=clock_timestamp()
      WHERE event_key=notice_key AND expires_at>clock_timestamp();
    RETURN NULL;
  END IF;

  -- Match read_supply_ballot's deadline. The normal opener also returns this
  -- cutoff, but replay fixtures can settle a historical receipt without it.
  SELECT start_at - interval '168 hours' INTO cutoff FROM app.season WHERE id::text=NEW.target_ref;
  IF cutoff > statement_timestamp() AND NOT EXISTS (
    SELECT FROM app.command_receipt WHERE principal_key=NEW.principal_key
      AND scope='supply_ballot_result_v1' AND state='accepted'
  ) THEN
    INSERT INTO app.system_announcement(event_key,kind,title,summary,expires_at)
    VALUES (notice_key,'supply_vote','Supply voting is open',
      'Choose up to five sets for the next supply drop.',cutoff)
    ON CONFLICT (event_key) DO NOTHING;
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.announce_supply_vote()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TRIGGER announce_supply_vote AFTER UPDATE OF state ON app.command_receipt
  FOR EACH ROW WHEN (
    NEW.scope IN ('supply_ballot_open_v1','supply_ballot_result_v1')
    AND OLD.state='pending' AND NEW.state='accepted'
    AND NEW.principal_key='supply-season:'||NEW.target_ref
  ) EXECUTE FUNCTION app.announce_supply_vote();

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
    ) || CASE WHEN a.kind='supply_vote' THEN jsonb_build_object('closesAt',a.expires_at)
              ELSE '{}'::jsonb END ORDER BY a.publish_at DESC, a.id DESC)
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
