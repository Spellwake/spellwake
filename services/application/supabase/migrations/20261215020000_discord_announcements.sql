BEGIN;

-- No row means delivery is off. The activation time excludes previously published
-- notices, including evergreen news still visible to new accounts.
CREATE TABLE app.discord_announcement_channel (
  singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
  enabled_at timestamptz NOT NULL DEFAULT statement_timestamp(),
  available_at timestamptz NOT NULL DEFAULT statement_timestamp()
);

CREATE TABLE app.discord_announcement_delivery (
  announcement_id uuid PRIMARY KEY REFERENCES app.system_announcement ON DELETE CASCADE,
  claim uuid NOT NULL UNIQUE,
  attempts integer NOT NULL DEFAULT 1 CHECK (attempts BETWEEN 1 AND 6),
  state text NOT NULL CHECK (state IN ('unconfirmed','retry','sent','failed')),
  updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
  retry_at timestamptz,
  http_status integer,
  CHECK ((state = 'retry') = (retry_at IS NOT NULL))
);

ALTER TABLE app.discord_announcement_channel ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.discord_announcement_channel FORCE ROW LEVEL SECURITY;
ALTER TABLE app.discord_announcement_delivery ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.discord_announcement_delivery FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.discord_announcement_channel, app.discord_announcement_delivery
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Re-evaluate visibility for every wake and retry. The original row remains the
-- authority for scheduled edits, cancellations, expirations and muted releases.
CREATE FUNCTION app.next_discord_announcement() RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT a.id FROM app.discord_announcement_channel c
  JOIN app.system_announcement a ON a.publish_at >= c.enabled_at
  LEFT JOIN app.discord_announcement_delivery d ON d.announcement_id = a.id
  WHERE c.available_at <= statement_timestamp()
    AND a.publish_at <= statement_timestamp()
    AND (a.expires_at IS NULL OR a.expires_at > statement_timestamp())
    AND (d.announcement_id IS NULL OR d.retry_at <= statement_timestamp())
  ORDER BY a.publish_at, a.id LIMIT 1
$$;

CREATE FUNCTION app.claim_discord_announcement() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  notice app.system_announcement;
  token uuid := gen_random_uuid();
BEGIN
  PERFORM FROM app.discord_announcement_channel FOR UPDATE SKIP LOCKED;
  IF NOT FOUND THEN RETURN '{"notice":null}'::jsonb; END IF;
  SELECT * INTO notice FROM app.system_announcement
    WHERE id = app.next_discord_announcement() FOR SHARE SKIP LOCKED;
  IF NOT FOUND THEN RETURN '{"notice":null}'::jsonb; END IF;

  -- Mark the attempt before crossing the network. A crash or lost acknowledgement
  -- requires review, never an automatic replay of a possible public post.
  INSERT INTO app.discord_announcement_delivery AS d(announcement_id, claim, state)
  VALUES (notice.id, token, 'unconfirmed')
  ON CONFLICT (announcement_id) DO UPDATE SET
    claim=token, attempts=d.attempts+1, state='unconfirmed', retry_at=NULL,
    http_status=NULL, updated_at=statement_timestamp()
  WHERE d.retry_at <= statement_timestamp();
  IF NOT FOUND THEN RETURN '{"notice":null}'::jsonb; END IF;
  UPDATE app.discord_announcement_channel SET available_at=statement_timestamp()+interval '30 seconds';
  RETURN jsonb_build_object('notice', jsonb_build_object(
    'claim', token, 'title', notice.title, 'summary', notice.summary,
    'effectiveAt', floor(extract(epoch FROM notice.effective_at)),
    'closesAt', CASE WHEN notice.kind='supply_vote' THEN floor(extract(epoch FROM notice.expires_at)) END
  ));
END $$;

-- A zero status denotes a failed connection. NULL means the outcome is unknown.
CREATE FUNCTION app.finish_discord_announcement(p_claim uuid, p_status integer, p_retry_after integer)
RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  result text;
  retry_delay interval;
BEGIN
  PERFORM FROM app.discord_announcement_channel FOR UPDATE;
  IF p_status = 429 THEN
    retry_delay := make_interval(secs => greatest(60, p_retry_after));
  END IF;
  UPDATE app.discord_announcement_delivery d SET
    http_status=nullif(p_status,0), updated_at=statement_timestamp(),
    state=CASE
      WHEN p_status IS NULL THEN 'unconfirmed'
      WHEN p_status BETWEEN 200 AND 299 THEN 'sent'
      WHEN (p_status IN (0,429) OR p_status BETWEEN 500 AND 599) AND attempts < 6 THEN 'retry'
      ELSE 'failed' END,
    retry_at=CASE WHEN (p_status IN (0,429) OR p_status BETWEEN 500 AND 599) AND attempts < 6
      THEN statement_timestamp() + coalesce(retry_delay, interval '1 minute' * (1 << (attempts-1))) END
  WHERE claim=p_claim AND state='unconfirmed'
  RETURNING state INTO result;
  IF NOT FOUND THEN RETURN 'stale'; END IF;
  IF retry_delay IS NOT NULL THEN
    UPDATE app.discord_announcement_channel
      SET available_at=greatest(available_at,statement_timestamp()+retry_delay);
  END IF;
  RETURN result;
END $$;

CREATE FUNCTION app.enqueue_discord_announcement_wake() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF app.next_discord_announcement() IS NOT NULL THEN
    RETURN app.enqueue_automation_sync_wake(ARRAY['discord_announcements']);
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.next_discord_announcement(), app.claim_discord_announcement(),
  app.finish_discord_announcement(uuid,integer,integer), app.enqueue_discord_announcement_wake()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.claim_discord_announcement(),
  app.finish_discord_announcement(uuid,integer,integer) TO service_role;

DO $scheduler$
BEGIN
  IF to_regprocedure('cron.schedule(text,text,text)') IS NOT NULL THEN
    PERFORM cron.schedule('spellwake-discord-announcements', '* * * * *',
      $cmd$SELECT app.enqueue_discord_announcement_wake();$cmd$);
  END IF;
END $scheduler$;
COMMIT;
