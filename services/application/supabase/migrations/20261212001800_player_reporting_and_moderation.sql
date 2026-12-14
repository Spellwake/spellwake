-- Private player reporting, server-authoritative lobby behavioral evidence,
-- scoped temporary restrictions/bans, appeals, and tamper-resistant moderation audit trail.
--
-- Security & Privacy invariants:
-- 1. FORCE ROW LEVEL SECURITY on every new table; narrow grants only.
-- 2. Reporters never leak to reported players; AI bots cannot be reported as human offenders.
-- 3. Message evidence is resolved server-side by ID using original membership/access checks
--    with tightly bounded context (never mirroring full DM inboxes or trusting client text).
-- 4. Moderation audit log is append-only (UPDATE/DELETE blocked by trigger) and never duplicates
--    private message bodies.
-- 5. Scoped restrictions expire automatically via expires_at; lifting one restriction never
--    alters unrelated restrictions; players retain notice, appeal, and account deletion access.
BEGIN;

-- =========================================================================
-- 1. Staff / Moderator Roles
-- =========================================================================
CREATE TABLE IF NOT EXISTS app.moderation_role (
  account_id uuid PRIMARY KEY REFERENCES app.account(id) ON DELETE CASCADE,
  role text NOT NULL CHECK (role IN ('moderator', 'senior_moderator', 'admin')),
  granted_by uuid REFERENCES app.account(id) ON DELETE SET NULL,
  granted_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  revoked_at timestamptz
);
ALTER TABLE app.moderation_role ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.moderation_role FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.moderation_role FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.is_active_moderator(p_account uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT EXISTS (
    SELECT 1
    FROM app.moderation_role mr
    JOIN app.account a ON a.id = mr.account_id
    WHERE mr.account_id = p_account
      AND mr.revoked_at IS NULL
      AND a.state = 'active'
  );
$$;
REVOKE ALL ON FUNCTION app.is_active_moderator(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.is_active_moderator(uuid) TO service_role;

-- =========================================================================
-- 2. Authoritative Lobby Behavioral Activity Log (Phase 9)
-- =========================================================================
CREATE TABLE IF NOT EXISTS app.lobby_activity_event (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  event_id uuid NOT NULL REFERENCES app.event(id) ON DELETE CASCADE,
  match_id uuid REFERENCES app.match(id) ON DELETE SET NULL,
  participant_id uuid,
  seat_index smallint,
  actor_account_id uuid REFERENCES app.account(id) ON DELETE SET NULL,
  action text NOT NULL CHECK (action IN (
    'join',
    'leave',
    'kick',
    'ready',
    'unready',
    'countdown_started',
    'stop_clicked',
    'countdown_interrupted',
    'auto_readiness_reset',
    'deck_change',
    'deck_validation_failed',
    'disconnect',
    'reconnect',
    'deadline_removal',
    'launch_succeeded',
    'server_failure'
  )),
  previous_state jsonb NOT NULL DEFAULT '{}'::jsonb,
  resulting_state jsonb NOT NULL DEFAULT '{}'::jsonb,
  countdown_id uuid,
  cause text NOT NULL DEFAULT 'user_action',
  dedup_key text,
  occurred_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.lobby_activity_event ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.lobby_activity_event FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.lobby_activity_event FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE INDEX IF NOT EXISTS lobby_activity_event_event_time_idx
  ON app.lobby_activity_event (event_id, occurred_at ASC, id ASC);
CREATE INDEX IF NOT EXISTS lobby_activity_event_actor_time_idx
  ON app.lobby_activity_event (actor_account_id, occurred_at DESC)
  WHERE actor_account_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS lobby_activity_event_occurred_idx
  ON app.lobby_activity_event (occurred_at ASC);
CREATE UNIQUE INDEX IF NOT EXISTS lobby_activity_event_dedup_idx
  ON app.lobby_activity_event (event_id, dedup_key)
  WHERE dedup_key IS NOT NULL;

CREATE OR REPLACE FUNCTION app.record_lobby_activity(
  p_event_id uuid,
  p_action text,
  p_actor_account_id uuid DEFAULT NULL,
  p_participant_id uuid DEFAULT NULL,
  p_seat_index smallint DEFAULT NULL,
  p_previous_state jsonb DEFAULT '{}'::jsonb,
  p_resulting_state jsonb DEFAULT '{}'::jsonb,
  p_countdown_id uuid DEFAULT NULL,
  p_cause text DEFAULT 'user_action',
  p_match_id uuid DEFAULT NULL,
  p_dedup_key text DEFAULT NULL
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  IF p_event_id IS NULL THEN
    RETURN;
  END IF;
  INSERT INTO app.lobby_activity_event (
    event_id, match_id, participant_id, seat_index, actor_account_id,
    action, previous_state, resulting_state, countdown_id, cause, dedup_key
  ) VALUES (
    p_event_id, p_match_id, p_participant_id, p_seat_index, p_actor_account_id,
    p_action, COALESCE(p_previous_state, '{}'::jsonb), COALESCE(p_resulting_state, '{}'::jsonb),
    p_countdown_id, COALESCE(NULLIF(btrim(p_cause), ''), 'user_action'), p_dedup_key
  )
  ON CONFLICT (event_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING;
END $$;
REVOKE ALL ON FUNCTION app.record_lobby_activity(uuid,text,uuid,uuid,smallint,jsonb,jsonb,uuid,text,uuid,text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.record_lobby_activity(uuid,text,uuid,uuid,smallint,jsonb,jsonb,uuid,text,uuid,text)
  TO service_role;

-- Trigger on app.event_participant to authoritatively record join, leave/kick,
-- ready/unready, automatic resets, and deck changes without trusting client claims.
CREATE OR REPLACE FUNCTION app.track_lobby_participant_activity()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_cause text := COALESCE(NULLIF(current_setting('app.lobby_activity_cause', true), ''), 'user_action');
  v_countdown_id uuid;
  v_ev_countdown timestamptz;
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.controller_kind = 'human' THEN
      PERFORM app.record_lobby_activity(
        NEW.event_id, 'join', NEW.account_id, NEW.id, NEW.seat_index,
        '{}'::jsonb,
        jsonb_build_object('isReady', NEW.is_ready, 'hasDeck', NEW.deck_revision_id IS NOT NULL),
        NULL, v_cause
      );
    END IF;
    RETURN NEW;
  END IF;

  IF TG_OP = 'DELETE' THEN
    IF OLD.controller_kind = 'human' THEN
      PERFORM app.record_lobby_activity(
        OLD.event_id,
        CASE
          WHEN v_cause = 'host_kick' THEN 'kick'
          WHEN v_cause = 'scheduled_deadline' THEN 'deadline_removal'
          ELSE 'leave'
        END,
        OLD.account_id, OLD.id, OLD.seat_index,
        jsonb_build_object('isReady', OLD.is_ready),
        jsonb_build_object('removed', true),
        NULL, v_cause
      );
    END IF;
    RETURN OLD;
  END IF;

  IF TG_OP = 'UPDATE' AND NEW.controller_kind = 'human' THEN
    SELECT countdown_ends_at INTO v_ev_countdown FROM app.event WHERE id = NEW.event_id;
    IF v_ev_countdown IS NOT NULL THEN
      v_countdown_id := md5(NEW.event_id::text || ':' || extract(epoch FROM v_ev_countdown)::text)::uuid;
    END IF;

    IF OLD.deck_revision_id IS DISTINCT FROM NEW.deck_revision_id THEN
      PERFORM app.record_lobby_activity(
        NEW.event_id, 'deck_change', NEW.account_id, NEW.id, NEW.seat_index,
        jsonb_build_object('hadDeck', OLD.deck_revision_id IS NOT NULL, 'isReady', OLD.is_ready),
        jsonb_build_object('hasDeck', NEW.deck_revision_id IS NOT NULL, 'isReady', NEW.is_ready),
        v_countdown_id, v_cause
      );
    END IF;

    IF OLD.is_ready IS DISTINCT FROM NEW.is_ready THEN
      PERFORM app.record_lobby_activity(
        NEW.event_id,
        CASE
          WHEN NEW.is_ready THEN 'ready'
          WHEN v_cause = 'stop_clicked' THEN 'stop_clicked'
          WHEN v_cause = 'auto_readiness_reset' THEN 'auto_readiness_reset'
          WHEN v_ev_countdown IS NOT NULL THEN 'countdown_interrupted'
          ELSE 'unready'
        END,
        NEW.account_id, NEW.id, NEW.seat_index,
        jsonb_build_object('isReady', OLD.is_ready, 'countdownActive', v_ev_countdown IS NOT NULL),
        jsonb_build_object('isReady', NEW.is_ready),
        v_countdown_id, v_cause
      );
    END IF;

    IF NOT OLD.dropped AND NEW.dropped THEN
      PERFORM app.record_lobby_activity(
        NEW.event_id,
        CASE WHEN v_cause = 'scheduled_deadline' THEN 'deadline_removal' ELSE 'leave' END,
        NEW.account_id, NEW.id, NEW.seat_index,
        jsonb_build_object('dropped', false, 'isReady', OLD.is_ready),
        jsonb_build_object('dropped', true),
        v_countdown_id, v_cause
      );
    END IF;
  END IF;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.track_lobby_participant_activity()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
DROP TRIGGER IF EXISTS lobby_participant_activity_audit ON app.event_participant;
CREATE TRIGGER lobby_participant_activity_audit
  AFTER INSERT OR UPDATE OR DELETE ON app.event_participant
  FOR EACH ROW EXECUTE FUNCTION app.track_lobby_participant_activity();

-- Trigger on app.event to record countdown starts, countdown cancellations, and successful launches.
CREATE OR REPLACE FUNCTION app.track_lobby_event_activity()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_actor uuid := app.current_account_id();
  v_cause text := COALESCE(NULLIF(current_setting('app.lobby_activity_cause', true), ''), 'server_transition');
  v_cid uuid;
BEGIN
  IF OLD.countdown_ends_at IS NULL AND NEW.countdown_ends_at IS NOT NULL THEN
    v_cid := md5(NEW.id::text || ':' || extract(epoch FROM NEW.countdown_ends_at)::text)::uuid;
    PERFORM app.record_lobby_activity(
      NEW.id, 'countdown_started', v_actor, NULL, NULL,
      jsonb_build_object('state', OLD.state, 'countdownEndsAt', NULL),
      jsonb_build_object('state', NEW.state, 'countdownEndsAt', NEW.countdown_ends_at),
      v_cid, v_cause
    );
  ELSIF OLD.countdown_ends_at IS NOT NULL AND NEW.countdown_ends_at IS NULL AND NEW.state = 'lobby' THEN
    v_cid := md5(NEW.id::text || ':' || extract(epoch FROM OLD.countdown_ends_at)::text)::uuid;
    -- Participant trigger records the single 'stop_clicked' player action; the event trigger
    -- records only the countdown interruption so each Stop click increments stopClickCount once.
    PERFORM app.record_lobby_activity(
      NEW.id,
      'countdown_interrupted',
      v_actor, NULL, NULL,
      jsonb_build_object('state', OLD.state, 'countdownEndsAt', OLD.countdown_ends_at),
      jsonb_build_object('state', NEW.state, 'countdownEndsAt', NULL),
      v_cid, v_cause
    );
  END IF;

  IF OLD.state = 'lobby' AND NEW.state IN ('running', 'drafting', 'deckbuilding') THEN
    PERFORM app.record_lobby_activity(
      NEW.id, 'launch_succeeded', v_actor, NULL, NULL,
      jsonb_build_object('state', OLD.state),
      jsonb_build_object('state', NEW.state),
      NULL, v_cause
    );
  END IF;

  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.track_lobby_event_activity()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
DROP TRIGGER IF EXISTS lobby_event_activity_audit ON app.event;
CREATE TRIGGER lobby_event_activity_audit
  AFTER UPDATE OF countdown_ends_at, state ON app.event
  FOR EACH ROW EXECUTE FUNCTION app.track_lobby_event_activity();

-- Tag trigger_event_countdown (Stop) and kick_event_participant with explicit server causes.
DO $tag_causes$
DECLARE
  src text;
BEGIN
  src := replace(pg_get_functiondef('app.trigger_event_countdown(uuid,boolean)'::regprocedure), chr(13), '');
  IF position('app.lobby_activity_cause' IN src) = 0 AND position('IF p_cancel THEN' IN src) > 0 THEN
    src := replace(
      src,
      'IF p_cancel THEN',
      'IF p_cancel THEN' || E'\n    PERFORM set_config(''app.lobby_activity_cause'', ''stop_clicked'', true);'
    );
    EXECUTE src;
  END IF;

  src := replace(pg_get_functiondef('app.kick_event_participant(uuid,uuid)'::regprocedure), chr(13), '');
  IF position('app.lobby_activity_cause' IN src) = 0 AND position('DELETE FROM app.event_participant' IN src) > 0 THEN
    src := replace(
      src,
      'DELETE FROM app.event_participant',
      'PERFORM set_config(''app.lobby_activity_cause'', ''host_kick'', true);' || E'\n  DELETE FROM app.event_participant'
    );
    EXECUTE src;
  END IF;

  src := replace(pg_get_functiondef('app.kick_unready_event_participants(uuid,uuid,uuid)'::regprocedure), chr(13), '');
  IF position('app.lobby_activity_cause' IN src) = 0 AND position('BEGIN' IN src) > 0 THEN
    src := replace(
      src,
      'BEGIN',
      'BEGIN' || E'\n  PERFORM set_config(''app.lobby_activity_cause'', ''scheduled_deadline'', true);'
    );
    EXECUTE src;
  END IF;

  src := replace(pg_get_functiondef('app.set_event_lent_decks(uuid,uuid,uuid[])'::regprocedure), chr(13), '');
  IF position('app.lobby_activity_cause' IN src) = 0 AND position('is_ready = false' IN src) > 0 THEN
    src := replace(
      src,
      'is_ready = false',
      'is_ready = false'
    );
    IF position('UPDATE app.event_participant' IN src) > 0 THEN
      src := replace(
        src,
        'UPDATE app.event_participant',
        'PERFORM set_config(''app.lobby_activity_cause'', ''auto_readiness_reset'', true);' || E'\n    UPDATE app.event_participant'
      );
      EXECUTE src;
    END IF;
  END IF;
END $tag_causes$;

-- =========================================================================
-- 3. Player Reports & Server-Verified Evidence (Phase 8)
-- =========================================================================
CREATE TABLE IF NOT EXISTS app.player_report (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  reference_code text NOT NULL UNIQUE,
  reporter_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  reported_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  source_surface text NOT NULL CHECK (source_surface IN (
    'lobby_seat', 'lobby_chat', 'game_seat', 'table_chat', 'direct_message', 'profile'
  )),
  reason text NOT NULL CHECK (reason IN (
    'harassment',
    'abusive_language',
    'threats',
    'discrimination',
    'spam',
    'inappropriate_messages',
    'preventing_game_start',
    'repeated_countdown_stop',
    'lobby_disruption',
    'other_misconduct'
  )),
  explanation text CHECK (explanation IS NULL OR length(btrim(explanation)) <= 1000),
  event_id uuid REFERENCES app.event(id) ON DELETE SET NULL,
  match_id uuid REFERENCES app.match(id) ON DELETE SET NULL,
  conversation_id uuid REFERENCES app.conversation(id) ON DELETE SET NULL,
  status text NOT NULL DEFAULT 'open' CHECK (status IN (
    'open', 'in_review', 'resolved_action', 'resolved_warning', 'dismissed'
  )),
  assigned_moderator_id uuid REFERENCES app.account(id) ON DELETE SET NULL,
  resolution_note text,
  resolved_at timestamptz,
  evidence_expires_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (reporter_account_id <> reported_account_id)
);
ALTER TABLE app.player_report ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.player_report FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.player_report FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX IF NOT EXISTS player_report_status_created_idx
  ON app.player_report (status, created_at DESC);
CREATE INDEX IF NOT EXISTS player_report_reported_idx
  ON app.player_report (reported_account_id, created_at DESC);
CREATE INDEX IF NOT EXISTS player_report_reporter_dedup_idx
  ON app.player_report (reporter_account_id, reported_account_id, created_at DESC);

CREATE TABLE IF NOT EXISTS app.player_report_evidence (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  report_id uuid NOT NULL REFERENCES app.player_report(id) ON DELETE CASCADE,
  evidence_kind text NOT NULL CHECK (evidence_kind IN (
    'event_chat_message', 'conversation_message', 'lobby_timeline_snapshot'
  )),
  source_record_id uuid,
  sender_account_id uuid REFERENCES app.account(id) ON DELETE SET NULL,
  is_context boolean NOT NULL DEFAULT false,
  excerpt jsonb NOT NULL,
  source_created_at timestamptz,
  captured_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.player_report_evidence ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.player_report_evidence FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.player_report_evidence FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX IF NOT EXISTS player_report_evidence_report_idx
  ON app.player_report_evidence (report_id, source_created_at ASC, id ASC);

-- =========================================================================
-- 4. Scoped Account Restrictions, Appeals, Case Notes & Audit Log (Phase 10)
-- =========================================================================
CREATE TABLE IF NOT EXISTS app.account_restriction (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  report_id uuid REFERENCES app.player_report(id) ON DELETE SET NULL,
  scope text NOT NULL CHECK (scope IN (
    'messaging', 'matchmaking', 'event_participation', 'hosting', 'full_suspension'
  )),
  action_kind text NOT NULL CHECK (action_kind IN ('warning', 'temporary_ban')),
  reason text NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 1000),
  decided_by uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  starts_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  expires_at timestamptz,
  lifted_at timestamptz,
  lifted_by uuid REFERENCES app.account(id) ON DELETE SET NULL,
  lift_reason text,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (
    (action_kind = 'warning' AND expires_at IS NULL)
    OR (action_kind = 'temporary_ban' AND expires_at IS NOT NULL AND expires_at > starts_at)
  )
);
ALTER TABLE app.account_restriction ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.account_restriction FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.account_restriction FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX IF NOT EXISTS account_restriction_active_idx
  ON app.account_restriction (account_id, scope, expires_at)
  WHERE lifted_at IS NULL;

CREATE TABLE IF NOT EXISTS app.restriction_appeal (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  restriction_id uuid NOT NULL REFERENCES app.account_restriction(id) ON DELETE CASCADE,
  account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE CASCADE,
  explanation text NOT NULL CHECK (length(btrim(explanation)) BETWEEN 5 AND 2000),
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'upheld', 'reversed')),
  reviewed_by uuid REFERENCES app.account(id) ON DELETE SET NULL,
  review_note text,
  reviewed_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.restriction_appeal ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.restriction_appeal FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.restriction_appeal FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE UNIQUE INDEX IF NOT EXISTS restriction_appeal_pending_unique_idx
  ON app.restriction_appeal (restriction_id)
  WHERE status = 'pending';

CREATE TABLE IF NOT EXISTS app.moderation_case_note (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  report_id uuid NOT NULL REFERENCES app.player_report(id) ON DELETE CASCADE,
  author_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  body text NOT NULL CHECK (length(btrim(body)) BETWEEN 1 AND 2000),
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.moderation_case_note ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.moderation_case_note FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.moderation_case_note FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Tamper-resistant append-only moderation audit trail (never duplicates message bodies).
CREATE TABLE IF NOT EXISTS app.moderation_audit_log (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  actor_account_id uuid NOT NULL REFERENCES app.account(id) ON DELETE RESTRICT,
  action text NOT NULL CHECK (action IN (
    'evidence_viewed',
    'case_assigned',
    'note_added',
    'report_dismissed',
    'warning_issued',
    'restriction_applied',
    'restriction_lifted',
    'appeal_submitted',
    'appeal_decided'
  )),
  target_account_id uuid REFERENCES app.account(id) ON DELETE SET NULL,
  report_id uuid REFERENCES app.player_report(id) ON DELETE SET NULL,
  restriction_id uuid REFERENCES app.account_restriction(id) ON DELETE SET NULL,
  metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.moderation_audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.moderation_audit_log FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.moderation_audit_log FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
CREATE INDEX IF NOT EXISTS moderation_audit_log_created_idx
  ON app.moderation_audit_log (created_at DESC, id DESC);

CREATE OR REPLACE FUNCTION app.guard_moderation_audit_immutable()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
BEGIN
  RAISE EXCEPTION 'moderation_audit_log is append-only';
END $$;
REVOKE ALL ON FUNCTION app.guard_moderation_audit_immutable()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
DROP TRIGGER IF EXISTS moderation_audit_immutable ON app.moderation_audit_log;
CREATE TRIGGER moderation_audit_immutable
  BEFORE UPDATE OR DELETE ON app.moderation_audit_log
  FOR EACH ROW EXECUTE FUNCTION app.guard_moderation_audit_immutable();

-- =========================================================================
-- 5. Active Restriction Check & Server-Side Enforcement Hooks
-- =========================================================================
CREATE OR REPLACE FUNCTION app.has_active_restriction(p_account uuid, p_scope text)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT EXISTS (
    SELECT 1
    FROM app.account_restriction r
    WHERE r.account_id = p_account
      AND r.action_kind = 'temporary_ban'
      AND r.lifted_at IS NULL
      AND r.starts_at <= clock_timestamp()
      AND r.expires_at > clock_timestamp()
      AND (r.scope = p_scope OR r.scope = 'full_suspension')
  );
$$;
REVOKE ALL ON FUNCTION app.has_active_restriction(uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.has_active_restriction(uuid, text) TO service_role;

-- Enforce active restrictions server-side across messaging, matchmaking, and lobbies.
DO $enforce_restrictions$
DECLARE
  src text;
BEGIN
  -- Event chat messaging
  src := replace(pg_get_functiondef('app.send_event_chat_message(uuid,text)'::regprocedure), chr(13), '');
  IF position('has_active_restriction' IN src) = 0 AND position('IF actor IS NULL THEN' IN src) > 0 THEN
    src := replace(
      src,
      'IF actor IS NULL THEN',
      'IF actor IS NOT NULL AND app.has_active_restriction(actor, ''messaging'') THEN' || E'\n' ||
      '    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''restriction'', ''Messaging is temporarily restricted on this account.''));' || E'\n' ||
      '  END IF;' || E'\n  IF actor IS NULL THEN'
    );
    EXECUTE src;
  END IF;

  -- Join event lobby
  src := replace(pg_get_functiondef('app.join_event_lobby(uuid,text,uuid,smallint,uuid,text)'::regprocedure), chr(13), '');
  IF position('has_active_restriction' IN src) = 0 AND position('IF actor IS NULL THEN' IN src) > 0 THEN
    src := replace(
      src,
      'IF actor IS NULL THEN',
      'IF actor IS NOT NULL AND app.has_active_restriction(actor, ''event_participation'') THEN' || E'\n' ||
      '    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''restriction'', ''Event participation is temporarily restricted on this account.''));' || E'\n' ||
      '  END IF;' || E'\n  IF actor IS NULL THEN'
    );
    EXECUTE src;
  END IF;

  -- Create event lobby (hosting + event participation)
  src := replace(pg_get_functiondef('app.create_event_lobby(jsonb)'::regprocedure), chr(13), '');
  IF position('has_active_restriction' IN src) = 0 AND position('IF actor IS NULL THEN' IN src) > 0 THEN
    src := replace(
      src,
      'IF actor IS NULL THEN',
      'IF actor IS NOT NULL AND (app.has_active_restriction(actor, ''hosting'') OR app.has_active_restriction(actor, ''event_participation'')) THEN' || E'\n' ||
      '    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''restriction'', ''Hosting tables is temporarily restricted on this account.''));' || E'\n' ||
      '  END IF;' || E'\n  IF actor IS NULL THEN'
    );
    EXECUTE src;
  END IF;

  -- Matchmaking enqueue (fail loudly if splice marker drifts)
  src := replace(pg_get_functiondef('app.enqueue_matchmaking_command(uuid,uuid,uuid,text,boolean,jsonb)'::regprocedure), chr(13), '');
  IF position('has_active_restriction' IN src) = 0 THEN
    IF position('IF NOT is_replay AND app.account_has_active_match' IN src) > 0 THEN
      src := replace(
        src,
        'IF NOT is_replay AND app.account_has_active_match',
        'IF NOT is_replay AND app.has_active_restriction(player.id, ''matchmaking'') THEN' || E'\n' ||
        '    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''restriction'', ''Matchmaking is temporarily restricted on this account.''));' || E'\n' ||
        '  END IF;' || E'\n  IF NOT is_replay AND app.account_has_active_match'
      );
      EXECUTE src;
    ELSIF position('IF app.account_has_active_match' IN src) > 0 THEN
      src := replace(
        src,
        'IF app.account_has_active_match',
        'IF app.has_active_restriction(player.id, ''matchmaking'') THEN' || E'\n' ||
        '    RETURN jsonb_build_object(''status'', ''fail'', ''data'', jsonb_build_object(''restriction'', ''Matchmaking is temporarily restricted on this account.''));' || E'\n' ||
        '  END IF;' || E'\n  IF app.account_has_active_match'
      );
      EXECUTE src;
    ELSE
      RAISE EXCEPTION 'Unable to splice restriction enforcement into app.enqueue_matchmaking_command';
    END IF;
  END IF;

  -- In-game table chat messaging
  src := replace(pg_get_functiondef('app.send_game_message_command(uuid,uuid,uuid,uuid,text)'::regprocedure), chr(13), '');
  IF position('has_active_restriction' IN src) = 0 THEN
    IF position('SELECT id INTO actor_id FROM app.account WHERE auth_subject=p_subject;' IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice restriction enforcement into app.send_game_message_command';
    END IF;
    src := replace(
      src,
      'SELECT id INTO actor_id FROM app.account WHERE auth_subject=p_subject;',
      'SELECT id INTO actor_id FROM app.account WHERE auth_subject=p_subject;' || E'\n' ||
      ' IF actor_id IS NOT NULL AND app.has_active_restriction(actor_id, ''messaging'') THEN' || E'\n' ||
      '   RETURN jsonb_build_object(''status'',''fail'',''data'',jsonb_build_object(''restriction'',''Messaging is temporarily restricted on this account.''));' || E'\n' ||
      ' END IF;'
    );
    EXECUTE src;
  END IF;
END $enforce_restrictions$;

-- =========================================================================
-- 6. Player Reporting & Self-Restriction RPCs
-- =========================================================================
CREATE OR REPLACE FUNCTION app.submit_player_report(
  p_actor uuid,
  p_reported_account_id uuid,
  p_source_surface text,
  p_reason text,
  p_explanation text DEFAULT NULL,
  p_event_id uuid DEFAULT NULL,
  p_match_id uuid DEFAULT NULL,
  p_conversation_id uuid DEFAULT NULL,
  p_message_ids uuid[] DEFAULT ARRAY[]::uuid[]
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_reporter app.account;
  v_reported app.account;
  v_recent_count integer;
  v_report_id uuid;
  v_ref_code text;
  v_msg record;
  v_ctx record;
  v_participated boolean := false;
  v_timeline jsonb;
  v_conversation_id uuid := p_conversation_id;
BEGIN
  IF p_actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  END IF;
  SELECT * INTO v_reporter FROM app.account WHERE id = p_actor AND state = 'active';
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_reported_account_id IS NULL OR p_reported_account_id = p_actor THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reportedAccountId', 'invalid'));
  END IF;
  IF p_source_surface NOT IN ('lobby_seat', 'lobby_chat', 'game_seat', 'table_chat', 'direct_message', 'profile') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('sourceSurface', 'invalid'));
  END IF;
  IF p_reason NOT IN (
    'harassment', 'abusive_language', 'hate_speech', 'spam_or_scam',
    'preventing_game_start', 'repeated_countdown_stop', 'lobby_disruption', 'other_misconduct'
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reason', 'invalid'));
  END IF;
  IF length(COALESCE(p_explanation, '')) > 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('explanation', 'too_long'));
  END IF;
  -- Strictly reject reporting non-human / missing accounts (AI bots have no account row).
  SELECT * INTO v_reported FROM app.account WHERE id = p_reported_account_id AND state <> 'deleted';
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reportedAccountId', 'not_found'));
  END IF;

  -- Server-authoritatively resolve DM or table-chat conversation ID when omitted by the client.
  IF v_conversation_id IS NULL AND p_source_surface = 'direct_message' THEN
    SELECT c.id INTO v_conversation_id
    FROM app.conversation c
    WHERE c.kind = 'dm'
      AND c.dm_low_account_id = LEAST(p_actor, p_reported_account_id)
      AND c.dm_high_account_id = GREATEST(p_actor, p_reported_account_id);
  ELSIF v_conversation_id IS NULL AND p_source_surface = 'table_chat' AND p_match_id IS NOT NULL THEN
    SELECT c.id INTO v_conversation_id
    FROM app.conversation c
    WHERE c.kind = 'game'
      AND c.match_id = p_match_id;
  END IF;

  -- Require the matching context ID for non-profile surfaces so participation checks cannot be bypassed.
  IF p_source_surface IN ('lobby_seat', 'lobby_chat') AND p_event_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('eventId', 'required'));
  END IF;
  IF p_source_surface IN ('game_seat', 'table_chat') AND p_match_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('matchId', 'required'));
  END IF;
  IF p_source_surface = 'direct_message' AND v_conversation_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversationId', 'not_participant'));
  END IF;

  -- Rate-limit report spam (max 5 reports per rolling hour per reporter).
  SELECT count(*) INTO v_recent_count
  FROM app.player_report
  WHERE reporter_account_id = p_actor
    AND created_at >= clock_timestamp() - interval '1 hour';
  IF v_recent_count >= 5 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'Too many reports submitted recently. Please wait before submitting another.'));
  END IF;

  -- Deduplicate identical/retry reports within 15 minutes.
  SELECT id, reference_code INTO v_report_id, v_ref_code
  FROM app.player_report
  WHERE reporter_account_id = p_actor
    AND reported_account_id = p_reported_account_id
    AND source_surface = p_source_surface
    AND event_id IS NOT DISTINCT FROM p_event_id
    AND match_id IS NOT DISTINCT FROM p_match_id
    AND conversation_id IS NOT DISTINCT FROM v_conversation_id
    AND created_at >= clock_timestamp() - interval '15 minutes'
  ORDER BY created_at DESC
  LIMIT 1;
  IF FOUND THEN
    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'reportId', v_report_id,
        'referenceCode', v_ref_code,
        'deduplicated', true
      )
    );
  END IF;

  -- Validate participation in the referenced event, match, or conversation.
  IF p_event_id IS NOT NULL THEN
    SELECT (
      EXISTS (SELECT 1 FROM app.event e WHERE e.id = p_event_id AND (e.host_account_id = p_actor
        OR EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.account_id = p_actor)
        OR EXISTS (SELECT 1 FROM app.lobby_activity_event la WHERE la.event_id = p_event_id AND la.actor_account_id = p_actor)))
      AND EXISTS (SELECT 1 FROM app.event e WHERE e.id = p_event_id AND (e.host_account_id = p_reported_account_id
        OR EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = p_event_id AND ep.account_id = p_reported_account_id)
        OR EXISTS (SELECT 1 FROM app.lobby_activity_event la WHERE la.event_id = p_event_id AND la.actor_account_id = p_reported_account_id)))
    ) INTO v_participated;
    IF NOT v_participated THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('eventId', 'not_participant'));
    END IF;
  END IF;

  IF p_match_id IS NOT NULL THEN
    SELECT (
      EXISTS (SELECT 1 FROM app.match_seat ms WHERE ms.match_id = p_match_id AND ms.account_id = p_actor)
      AND EXISTS (SELECT 1 FROM app.match_seat ms WHERE ms.match_id = p_match_id AND ms.account_id = p_reported_account_id)
    ) INTO v_participated;
    IF NOT v_participated THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('matchId', 'not_participant'));
    END IF;
  END IF;

  IF v_conversation_id IS NOT NULL THEN
    SELECT (
      EXISTS (SELECT 1 FROM app.conversation_member cm WHERE cm.conversation_id = v_conversation_id AND cm.account_id = p_actor)
      AND EXISTS (SELECT 1 FROM app.conversation_member cm WHERE cm.conversation_id = v_conversation_id AND cm.account_id = p_reported_account_id)
    ) INTO v_participated;
    IF NOT v_participated THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('conversationId', 'not_participant'));
    END IF;
  END IF;

  v_ref_code := 'SW-RPT-' || upper(substr(replace(gen_random_uuid()::text, '-', ''), 1, 8));

  INSERT INTO app.player_report (
    reference_code, reporter_account_id, reported_account_id, source_surface,
    reason, explanation, event_id, match_id, conversation_id,
    evidence_expires_at
  ) VALUES (
    v_ref_code, p_actor, p_reported_account_id, p_source_surface,
    p_reason, NULLIF(btrim(COALESCE(p_explanation, '')), ''),
    p_event_id, p_match_id, v_conversation_id,
    clock_timestamp() + interval '180 days'
  )
  RETURNING id INTO v_report_id;

  -- Resolve selected event chat messages by ID with strict ownership + two-pass bounded +/- 2 context
  -- so adjacent selected messages are never duplicated as both reported and context.
  IF p_event_id IS NOT NULL AND p_source_surface IN ('lobby_chat', 'lobby_seat') AND cardinality(COALESCE(p_message_ids, ARRAY[]::uuid[])) > 0 THEN
    FOR v_msg IN
      SELECT m.id, m.sender_account_id, m.body, m.created_at
      FROM app.event_chat_message m
      WHERE m.event_id = p_event_id
        AND m.kind = 'message'
        AND m.sender_account_id = p_reported_account_id
        AND m.id = ANY(p_message_ids[1:10])
      ORDER BY m.created_at ASC
    LOOP
      IF NOT EXISTS (
        SELECT 1 FROM app.player_report_evidence e
        WHERE e.report_id = v_report_id AND e.source_record_id = v_msg.id
      ) THEN
        INSERT INTO app.player_report_evidence (
          report_id, evidence_kind, source_record_id, sender_account_id, is_context, excerpt, source_created_at
        ) VALUES (
          v_report_id, 'event_chat_message', v_msg.id, v_msg.sender_account_id, false,
          jsonb_build_object('body', v_msg.body, 'eventId', p_event_id), v_msg.created_at
        );
      END IF;
    END LOOP;
    FOR v_msg IN
      SELECT m.id, m.sender_account_id, m.body, m.created_at
      FROM app.event_chat_message m
      WHERE m.event_id = p_event_id
        AND m.kind = 'message'
        AND m.sender_account_id = p_reported_account_id
        AND m.id = ANY(p_message_ids[1:10])
      ORDER BY m.created_at ASC
    LOOP
      FOR v_ctx IN
        (
          SELECT m2.id, m2.sender_account_id, m2.body, m2.created_at
          FROM app.event_chat_message m2
          WHERE m2.event_id = p_event_id AND m2.kind = 'message' AND m2.created_at < v_msg.created_at
          ORDER BY m2.created_at DESC LIMIT 2
        )
        UNION ALL
        (
          SELECT m2.id, m2.sender_account_id, m2.body, m2.created_at
          FROM app.event_chat_message m2
          WHERE m2.event_id = p_event_id AND m2.kind = 'message' AND m2.created_at > v_msg.created_at
          ORDER BY m2.created_at ASC LIMIT 2
        )
      LOOP
        IF NOT EXISTS (
          SELECT 1 FROM app.player_report_evidence e
          WHERE e.report_id = v_report_id AND e.source_record_id = v_ctx.id
        ) THEN
          INSERT INTO app.player_report_evidence (
            report_id, evidence_kind, source_record_id, sender_account_id, is_context, excerpt, source_created_at
          ) VALUES (
            v_report_id, 'event_chat_message', v_ctx.id, v_ctx.sender_account_id, true,
            jsonb_build_object('body', v_ctx.body, 'eventId', p_event_id), v_ctx.created_at
          );
        END IF;
      END LOOP;
    END LOOP;
  END IF;

  -- Resolve selected DM / Table Chat messages by ID using two-pass verified conversation membership.
  IF v_conversation_id IS NOT NULL AND p_source_surface IN ('table_chat', 'direct_message') AND cardinality(COALESCE(p_message_ids, ARRAY[]::uuid[])) > 0 THEN
    FOR v_msg IN
      SELECT m.id, m.sender_id, m.body, m.sent_at
      FROM app.message m
      WHERE m.conversation_id = v_conversation_id
        AND m.sender_id = p_reported_account_id
        AND m.id = ANY(p_message_ids[1:10])
      ORDER BY m.sent_at ASC
    LOOP
      IF NOT EXISTS (
        SELECT 1 FROM app.player_report_evidence e
        WHERE e.report_id = v_report_id AND e.source_record_id = v_msg.id
      ) THEN
        INSERT INTO app.player_report_evidence (
          report_id, evidence_kind, source_record_id, sender_account_id, is_context, excerpt, source_created_at
        ) VALUES (
          v_report_id, 'conversation_message', v_msg.id, v_msg.sender_id, false,
          jsonb_build_object('body', v_msg.body, 'conversationId', v_conversation_id), v_msg.sent_at
        );
      END IF;
    END LOOP;
    FOR v_msg IN
      SELECT m.id, m.sender_id, m.body, m.sent_at
      FROM app.message m
      WHERE m.conversation_id = v_conversation_id
        AND m.sender_id = p_reported_account_id
        AND m.id = ANY(p_message_ids[1:10])
      ORDER BY m.sent_at ASC
    LOOP
      FOR v_ctx IN
        (
          SELECT m2.id, m2.sender_id, m2.body, m2.sent_at
          FROM app.message m2
          WHERE m2.conversation_id = v_conversation_id AND m2.sent_at < v_msg.sent_at
          ORDER BY m2.sent_at DESC LIMIT 2
        )
        UNION ALL
        (
          SELECT m2.id, m2.sender_id, m2.body, m2.sent_at
          FROM app.message m2
          WHERE m2.conversation_id = v_conversation_id AND m2.sent_at > v_msg.sent_at
          ORDER BY m2.sent_at ASC LIMIT 2
        )
      LOOP
        IF NOT EXISTS (
          SELECT 1 FROM app.player_report_evidence e
          WHERE e.report_id = v_report_id AND e.source_record_id = v_ctx.id
        ) THEN
          INSERT INTO app.player_report_evidence (
            report_id, evidence_kind, source_record_id, sender_account_id, is_context, excerpt, source_created_at
          ) VALUES (
            v_report_id, 'conversation_message', v_ctx.id, v_ctx.sender_id, true,
            jsonb_build_object('body', v_ctx.body, 'conversationId', v_conversation_id), v_ctx.sent_at
          );
        END IF;
      END LOOP;
    END LOOP;
  END IF;

  -- Capture bounded lobby behavioral timeline snapshot for lobby-related reports.
  IF p_event_id IS NOT NULL THEN
    v_timeline := app.compute_lobby_disruption_summary(p_event_id, p_reported_account_id);
    INSERT INTO app.player_report_evidence (
      report_id, evidence_kind, source_record_id, sender_account_id, is_context, excerpt, source_created_at
    ) VALUES (
      v_report_id, 'lobby_timeline_snapshot', p_event_id, p_reported_account_id, false,
      v_timeline, clock_timestamp()
    );
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'reportId', v_report_id,
      'referenceCode', v_ref_code,
      'deduplicated', false
    )
  );
END $$;
REVOKE ALL ON FUNCTION app.submit_player_report(uuid,uuid,text,text,text,uuid,uuid,uuid,uuid[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.submit_player_report(uuid,uuid,text,text,text,uuid,uuid,uuid,uuid[]) TO service_role;

-- Compute structured lobby behavioral timeline and wait intervals without auto-inferring intent.
CREATE OR REPLACE FUNCTION app.compute_lobby_disruption_summary(
  p_event_id uuid,
  p_target_account_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_actions jsonb;
  v_stop_count integer := 0;
  v_interrupt_count integer := 0;
  v_ready_toggles integer := 0;
  v_deck_changes integer := 0;
  v_auto_resets integer := 0;
  v_server_failures integer := 0;
  v_unready_seconds numeric := 0;
  v_others_waiting_seconds numeric := 0;
  rec record;
  v_unready_since timestamptz := NULL;
  v_window_end timestamptz;
BEGIN
  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', la.id,
    'occurredAt', la.occurred_at,
    'actorAccountId', la.actor_account_id,
    'seatIndex', la.seat_index,
    'action', la.action,
    'cause', la.cause,
    'countdownId', la.countdown_id,
    'previousState', la.previous_state,
    'resultingState', la.resulting_state
  ) ORDER BY la.occurred_at ASC, la.id ASC), '[]'::jsonb)
  INTO v_actions
  FROM app.lobby_activity_event la
  WHERE la.event_id = p_event_id;

  SELECT
    count(*) FILTER (WHERE actor_account_id = p_target_account_id AND action = 'stop_clicked'),
    count(*) FILTER (WHERE actor_account_id = p_target_account_id AND action = 'countdown_interrupted'),
    count(*) FILTER (WHERE actor_account_id = p_target_account_id AND action IN ('ready', 'unready', 'stop_clicked')),
    count(*) FILTER (WHERE actor_account_id = p_target_account_id AND action = 'deck_change'),
    count(*) FILTER (WHERE actor_account_id = p_target_account_id AND action = 'auto_readiness_reset'),
    count(*) FILTER (WHERE action = 'server_failure')
  INTO v_stop_count, v_interrupt_count, v_ready_toggles, v_deck_changes, v_auto_resets, v_server_failures
  FROM app.lobby_activity_event
  WHERE event_id = p_event_id;

  -- Compute unready elapsed intervals for the target account.
  FOR rec IN
    SELECT action, resulting_state, occurred_at
    FROM app.lobby_activity_event
    WHERE event_id = p_event_id
      AND (actor_account_id = p_target_account_id OR action = 'launch_succeeded')
    ORDER BY occurred_at ASC, id ASC
  LOOP
    IF rec.action = 'join' AND COALESCE((rec.resulting_state->>'isReady')::boolean, false) = false THEN
      v_unready_since := rec.occurred_at;
    ELSIF rec.action IN ('unready', 'stop_clicked', 'countdown_interrupted', 'auto_readiness_reset') THEN
      IF v_unready_since IS NULL THEN
        v_unready_since := rec.occurred_at;
      END IF;
    ELSIF rec.action IN ('ready', 'leave', 'kick', 'deadline_removal', 'launch_succeeded') THEN
      IF v_unready_since IS NOT NULL THEN
        v_unready_seconds := v_unready_seconds + GREATEST(0, EXTRACT(EPOCH FROM (rec.occurred_at - v_unready_since)));
        -- Estimate overlap where at least one other human was already ready.
        IF EXISTS (
          SELECT 1 FROM app.lobby_activity_event other_r
          WHERE other_r.event_id = p_event_id
            AND other_r.actor_account_id IS DISTINCT FROM p_target_account_id
            AND other_r.action = 'ready'
            AND other_r.occurred_at <= rec.occurred_at
        ) THEN
          v_others_waiting_seconds := v_others_waiting_seconds + GREATEST(0, EXTRACT(EPOCH FROM (rec.occurred_at - v_unready_since)));
        END IF;
        v_unready_since := NULL;
      END IF;
    END IF;
  END LOOP;

  IF v_unready_since IS NOT NULL THEN
    -- Cap open windows at lobby_expires_at (or now) so abandoned/expired lobbies never accrue unbounded time.
    SELECT LEAST(clock_timestamp(), COALESCE(e.lobby_expires_at, clock_timestamp()))
    INTO v_window_end
    FROM app.event e
    WHERE e.id = p_event_id;
    v_window_end := COALESCE(v_window_end, clock_timestamp());
    v_unready_seconds := v_unready_seconds + GREATEST(0, EXTRACT(EPOCH FROM (v_window_end - v_unready_since)));
  END IF;

  RETURN jsonb_build_object(
    'eventId', p_event_id,
    'targetAccountId', p_target_account_id,
    'stopClickCount', v_stop_count,
    'countdownInterruptCount', v_interrupt_count,
    'readinessToggleCount', v_ready_toggles,
    'deckChangeCount', v_deck_changes,
    'autoReadinessResetCount', v_auto_resets,
    'serverFailureCount', v_server_failures,
    'unreadySeconds', round(v_unready_seconds, 1),
    'othersWaitingSeconds', round(v_others_waiting_seconds, 1),
    'timeline', v_actions
  );
END $$;
REVOKE ALL ON FUNCTION app.compute_lobby_disruption_summary(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.compute_lobby_disruption_summary(uuid, uuid) TO service_role;

-- Retention cleanup job: purges unreported lobby activity (>14 days) and expired report evidence.
CREATE OR REPLACE FUNCTION app.purge_expired_moderation_records(
  p_unreported_activity_days integer DEFAULT 14
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_days integer := GREATEST(1, LEAST(COALESCE(p_unreported_activity_days, 14), 90));
  v_activity_deleted integer := 0;
  v_evidence_deleted integer := 0;
BEGIN
  DELETE FROM app.lobby_activity_event la
  WHERE la.occurred_at < clock_timestamp() - make_interval(days => v_days)
    AND NOT EXISTS (
      SELECT 1 FROM app.player_report pr
      WHERE pr.event_id = la.event_id
        AND (pr.evidence_expires_at IS NULL OR pr.evidence_expires_at > clock_timestamp())
    );
  GET DIAGNOSTICS v_activity_deleted = ROW_COUNT;

  DELETE FROM app.player_report_evidence e
  USING app.player_report pr
  WHERE e.report_id = pr.id
    AND pr.status IN ('resolved_action', 'resolved_warning', 'dismissed')
    AND pr.evidence_expires_at IS NOT NULL
    AND pr.evidence_expires_at <= clock_timestamp();
  GET DIAGNOSTICS v_evidence_deleted = ROW_COUNT;

  RETURN jsonb_build_object(
    'unreportedActivityPurged', v_activity_deleted,
    'expiredEvidencePurged', v_evidence_deleted
  );
END $$;
REVOKE ALL ON FUNCTION app.purge_expired_moderation_records(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.purge_expired_moderation_records(integer) TO service_role;

-- =========================================================================
-- 7. Moderator Review, Sanction, Appeal & Audit RPCs (Service-Role Boundary)
-- =========================================================================
CREATE OR REPLACE FUNCTION app.read_account_restrictions_for_player(p_actor uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'restrictions', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
          'id', r.id,
          'scope', r.scope,
          'actionKind', r.action_kind,
          'reason', r.reason,
          'startsAt', r.starts_at,
          'expiresAt', r.expires_at,
          'liftedAt', r.lifted_at,
          'isActive', (
            r.action_kind = 'temporary_ban'
            AND r.lifted_at IS NULL
            AND r.starts_at <= clock_timestamp()
            AND r.expires_at > clock_timestamp()
          ),
          'appeal', (
            SELECT jsonb_build_object(
              'id', ap.id,
              'status', ap.status,
              'createdAt', ap.created_at,
              'reviewedAt', ap.reviewed_at,
              'reviewNote', ap.review_note
            )
            FROM app.restriction_appeal ap
            WHERE ap.restriction_id = r.id
            ORDER BY ap.created_at DESC
            LIMIT 1
          )
        ) ORDER BY r.created_at DESC)
        FROM app.account_restriction r
        WHERE r.account_id = p_actor
      ), '[]'::jsonb)
    )
  );
$$;
REVOKE ALL ON FUNCTION app.read_account_restrictions_for_player(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_account_restrictions_for_player(uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.submit_restriction_appeal(
  p_actor uuid,
  p_restriction_id uuid,
  p_explanation text
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_res app.account_restriction;
  v_appeal_id uuid;
BEGIN
  SELECT * INTO v_res
  FROM app.account_restriction
  WHERE id = p_restriction_id AND account_id = p_actor;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'not_found'));
  END IF;
  IF length(btrim(COALESCE(p_explanation, ''))) < 5 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('explanation', 'Please provide a brief explanation for your appeal.'));
  END IF;
  IF length(btrim(COALESCE(p_explanation, ''))) > 2000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('explanation', 'Appeal explanation must be 2000 characters or fewer.'));
  END IF;
  IF v_res.lifted_at IS NOT NULL OR (v_res.expires_at IS NOT NULL AND v_res.expires_at <= clock_timestamp()) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'This restriction is no longer active.'));
  END IF;
  IF EXISTS (
    SELECT 1 FROM app.restriction_appeal
    WHERE restriction_id = p_restriction_id AND status IN ('pending', 'upheld')
  ) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('appeal', 'An appeal for this restriction has already been submitted or reviewed.'));
  END IF;

  INSERT INTO app.restriction_appeal (restriction_id, account_id, explanation)
  VALUES (p_restriction_id, p_actor, btrim(p_explanation))
  RETURNING id INTO v_appeal_id;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, restriction_id, metadata
  ) VALUES (
    p_actor, 'appeal_submitted', p_actor, v_res.report_id, p_restriction_id,
    jsonb_build_object('appealId', v_appeal_id, 'scope', v_res.scope)
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('appealId', v_appeal_id, 'status', 'pending')
  );
END $$;
REVOKE ALL ON FUNCTION app.submit_restriction_appeal(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.submit_restriction_appeal(uuid, uuid, text) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_apply_decision(
  p_moderator uuid,
  p_report_id uuid,
  p_outcome text,
  p_scope text DEFAULT NULL,
  p_duration_minutes integer DEFAULT NULL,
  p_reason text DEFAULT NULL,
  p_resolution_note text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_report app.player_report;
  v_restriction_id uuid := NULL;
  v_expires_at timestamptz := NULL;
  v_new_status text;
  v_audit_action text;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;
  SELECT * INTO v_report FROM app.player_report WHERE id = p_report_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'not_found'));
  END IF;
  IF v_report.status IN ('resolved_action', 'resolved_warning', 'dismissed') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'already_resolved'));
  END IF;
  IF length(COALESCE(p_reason, '')) > 1000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reason', 'too_long'));
  END IF;
  IF length(COALESCE(p_resolution_note, '')) > 2000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('resolutionNote', 'too_long'));
  END IF;

  IF p_outcome = 'dismiss' THEN
    v_new_status := 'dismissed';
    v_audit_action := 'report_dismissed';
  ELSIF p_outcome = 'warning' THEN
    IF length(btrim(COALESCE(p_reason, ''))) < 3 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reason', 'A reason is required.'));
    END IF;
    v_new_status := 'resolved_warning';
    v_audit_action := 'warning_issued';
    INSERT INTO app.account_restriction (
      account_id, report_id, scope, action_kind, reason, decided_by
    ) VALUES (
      v_report.reported_account_id, v_report.id,
      COALESCE(p_scope, 'messaging'), 'warning', btrim(p_reason), p_moderator
    ) RETURNING id INTO v_restriction_id;
  ELSIF p_outcome = 'temporary_ban' THEN
    IF p_scope NOT IN ('messaging', 'matchmaking', 'event_participation', 'hosting', 'full_suspension') THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('scope', 'invalid'));
    END IF;
    IF p_duration_minutes IS NULL OR p_duration_minutes < 1 OR p_duration_minutes > 525600 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('durationMinutes', 'invalid'));
    END IF;
    IF length(btrim(COALESCE(p_reason, ''))) < 3 THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('reason', 'A reason is required.'));
    END IF;
    -- Prevent duplicate active restriction for the same report and scope.
    IF EXISTS (
      SELECT 1 FROM app.account_restriction
      WHERE report_id = v_report.id AND scope = p_scope AND action_kind = 'temporary_ban' AND lifted_at IS NULL
    ) THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'duplicate'));
    END IF;
    v_expires_at := clock_timestamp() + make_interval(mins => p_duration_minutes);
    v_new_status := 'resolved_action';
    v_audit_action := 'restriction_applied';
    INSERT INTO app.account_restriction (
      account_id, report_id, scope, action_kind, reason, decided_by, expires_at
    ) VALUES (
      v_report.reported_account_id, v_report.id, p_scope, 'temporary_ban',
      btrim(p_reason), p_moderator, v_expires_at
    ) RETURNING id INTO v_restriction_id;
  ELSE
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('outcome', 'invalid'));
  END IF;

  UPDATE app.player_report
  SET status = v_new_status,
      assigned_moderator_id = COALESCE(assigned_moderator_id, p_moderator),
      resolution_note = NULLIF(btrim(COALESCE(p_resolution_note, '')), ''),
      resolved_at = clock_timestamp(),
      updated_at = clock_timestamp()
  WHERE id = v_report.id;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, restriction_id, metadata
  ) VALUES (
    p_moderator, v_audit_action, v_report.reported_account_id, v_report.id, v_restriction_id,
    jsonb_build_object(
      'outcome', p_outcome,
      'scope', p_scope,
      'expiresAt', v_expires_at
    )
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'reportId', v_report.id,
      'status', v_new_status,
      'restrictionId', v_restriction_id,
      'expiresAt', v_expires_at
    )
  );
END $$;
REVOKE ALL ON FUNCTION app.moderation_apply_decision(uuid,uuid,text,text,integer,text,text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_apply_decision(uuid,uuid,text,text,integer,text,text) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_lift_restriction(
  p_moderator uuid,
  p_restriction_id uuid,
  p_reason text
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_res app.account_restriction;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;
  SELECT * INTO v_res FROM app.account_restriction WHERE id = p_restriction_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('restriction', 'not_found'));
  END IF;
  IF v_res.lifted_at IS NOT NULL THEN
    RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('restrictionId', v_res.id, 'alreadyLifted', true));
  END IF;

  -- Only lift this exact restriction row, preserving any unrelated restrictions.
  UPDATE app.account_restriction
  SET lifted_at = clock_timestamp(),
      lifted_by = p_moderator,
      lift_reason = NULLIF(btrim(COALESCE(p_reason, '')), '')
  WHERE id = v_res.id;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, restriction_id, metadata
  ) VALUES (
    p_moderator, 'restriction_lifted', v_res.account_id, v_res.report_id, v_res.id,
    jsonb_build_object('scope', v_res.scope)
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object('restrictionId', v_res.id, 'lifted', true)
  );
END $$;
REVOKE ALL ON FUNCTION app.moderation_lift_restriction(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_lift_restriction(uuid, uuid, text) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_decide_appeal(
  p_moderator uuid,
  p_appeal_id uuid,
  p_decision text,
  p_review_note text DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_appeal app.restriction_appeal;
  v_res app.account_restriction;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;
  IF p_decision NOT IN ('upheld', 'reversed') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('decision', 'invalid'));
  END IF;
  SELECT * INTO v_appeal FROM app.restriction_appeal WHERE id = p_appeal_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('appeal', 'not_found'));
  END IF;
  IF v_appeal.status <> 'pending' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('appeal', 'already_decided'));
  END IF;
  SELECT * INTO v_res FROM app.account_restriction WHERE id = v_appeal.restriction_id FOR UPDATE;

  UPDATE app.restriction_appeal
  SET status = p_decision,
      reviewed_by = p_moderator,
      review_note = NULLIF(btrim(COALESCE(p_review_note, '')), ''),
      reviewed_at = clock_timestamp()
  WHERE id = v_appeal.id;

  IF p_decision = 'reversed' AND v_res.lifted_at IS NULL THEN
    UPDATE app.account_restriction
    SET lifted_at = clock_timestamp(),
        lifted_by = p_moderator,
        lift_reason = COALESCE(NULLIF(btrim(COALESCE(p_review_note, '')), ''), 'Reversed on appeal')
    WHERE id = v_res.id;
  END IF;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, restriction_id, metadata
  ) VALUES (
    p_moderator, 'appeal_decided', v_appeal.account_id, v_res.report_id, v_res.id,
    jsonb_build_object(
      'appealId', v_appeal.id,
      'decision', p_decision,
      'independentReviewer', (v_res.decided_by <> p_moderator)
    )
  );

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'appealId', v_appeal.id,
      'status', p_decision,
      'restrictionLifted', (p_decision = 'reversed')
    )
  );
END $$;
REVOKE ALL ON FUNCTION app.moderation_decide_appeal(uuid, uuid, text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_decide_appeal(uuid, uuid, text, text) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_read_case_detail(
  p_moderator uuid,
  p_report_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_report record;
  v_evidence jsonb;
  v_notes jsonb;
  v_prior jsonb;
  v_live_timeline jsonb := NULL;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;

  SELECT
    r.*,
    rep.username AS reporter_username,
    tgt.username AS reported_username,
    asg.username AS assigned_username
  INTO v_report
  FROM app.player_report r
  JOIN app.account rep ON rep.id = r.reporter_account_id
  JOIN app.account tgt ON tgt.id = r.reported_account_id
  LEFT JOIN app.account asg ON asg.id = r.assigned_moderator_id
  WHERE r.id = p_report_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'not_found'));
  END IF;

  -- Record evidence access in the append-only audit log (no message bodies).
  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, metadata
  ) VALUES (
    p_moderator, 'evidence_viewed', v_report.reported_account_id, v_report.id,
    jsonb_build_object('sourceSurface', v_report.source_surface)
  );

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', e.id,
    'kind', e.evidence_kind,
    'senderAccountId', e.sender_account_id,
    'senderUsername', a.username,
    'isContext', e.is_context,
    'excerpt', e.excerpt,
    'sourceCreatedAt', e.source_created_at
  ) ORDER BY e.source_created_at ASC NULLS LAST, e.id ASC), '[]'::jsonb)
  INTO v_evidence
  FROM app.player_report_evidence e
  LEFT JOIN app.account a ON a.id = e.sender_account_id
  WHERE e.report_id = v_report.id;

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', n.id,
    'authorAccountId', n.author_account_id,
    'authorUsername', a.username,
    'body', n.body,
    'createdAt', n.created_at
  ) ORDER BY n.created_at ASC), '[]'::jsonb)
  INTO v_notes
  FROM app.moderation_case_note n
  JOIN app.account a ON a.id = n.author_account_id
  WHERE n.report_id = v_report.id;

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'id', res.id,
    'scope', res.scope,
    'actionKind', res.action_kind,
    'reason', res.reason,
    'startsAt', res.starts_at,
    'expiresAt', res.expires_at,
    'liftedAt', res.lifted_at,
    'liftReason', res.lift_reason,
    'decidedByUsername', d.username
  ) ORDER BY res.created_at DESC), '[]'::jsonb)
  INTO v_prior
  FROM app.account_restriction res
  JOIN app.account d ON d.id = res.decided_by
  WHERE res.account_id = v_report.reported_account_id;

  IF v_report.event_id IS NOT NULL THEN
    v_live_timeline := app.compute_lobby_disruption_summary(v_report.event_id, v_report.reported_account_id);
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'report', jsonb_build_object(
        'id', v_report.id,
        'referenceCode', v_report.reference_code,
        'status', v_report.status,
        'sourceSurface', v_report.source_surface,
        'reason', v_report.reason,
        'explanation', v_report.explanation,
        'reporterAccountId', v_report.reporter_account_id,
        'reporterUsername', v_report.reporter_username,
        'reportedAccountId', v_report.reported_account_id,
        'reportedUsername', v_report.reported_username,
        'assignedModeratorId', v_report.assigned_moderator_id,
        'assignedUsername', v_report.assigned_username,
        'eventId', v_report.event_id,
        'matchId', v_report.match_id,
        'conversationId', v_report.conversation_id,
        'resolutionNote', v_report.resolution_note,
        'resolvedAt', v_report.resolved_at,
        'createdAt', v_report.created_at
      ),
      'evidence', v_evidence,
      'notes', v_notes,
      'priorRestrictions', v_prior,
      'lobbyTimeline', v_live_timeline
    )
  );
END $$;
REVOKE ALL ON FUNCTION app.moderation_read_case_detail(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_read_case_detail(uuid, uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_list_reports(
  p_moderator uuid,
  p_status text DEFAULT NULL,
  p_search text DEFAULT NULL,
  p_limit integer DEFAULT 50
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_lim integer := GREATEST(1, LEAST(COALESCE(p_limit, 50), 100));
  v_q text := NULLIF(
    replace(replace(replace(lower(btrim(COALESCE(p_search, ''))), '\', '\\'), '%', '\%'), '_', '\_'),
    ''
  );
  v_items jsonb;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;

  SELECT COALESCE(jsonb_agg(row_json), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'id', r.id,
      'referenceCode', r.reference_code,
      'status', r.status,
      'sourceSurface', r.source_surface,
      'reason', r.reason,
      'reportedAccountId', r.reported_account_id,
      'reportedUsername', tgt.username,
      'reporterUsername', rep.username,
      'assignedModeratorId', r.assigned_moderator_id,
      'assignedUsername', asg.username,
      'eventId', r.event_id,
      'matchId', r.match_id,
      'createdAt', r.created_at,
      'updatedAt', r.updated_at
    ) AS row_json
    FROM app.player_report r
    JOIN app.account rep ON rep.id = r.reporter_account_id
    JOIN app.account tgt ON tgt.id = r.reported_account_id
    LEFT JOIN app.account asg ON asg.id = r.assigned_moderator_id
    WHERE (p_status IS NULL OR p_status = 'all' OR r.status = p_status)
      AND (
        v_q IS NULL
        OR lower(r.reference_code) LIKE '%' || v_q || '%' ESCAPE '\'
        OR lower(tgt.username) LIKE '%' || v_q || '%' ESCAPE '\'
        OR lower(r.reason) LIKE '%' || v_q || '%' ESCAPE '\'
      )
    ORDER BY
      CASE r.status WHEN 'open' THEN 0 WHEN 'in_review' THEN 1 ELSE 2 END,
      r.created_at DESC
    LIMIT v_lim
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;
REVOKE ALL ON FUNCTION app.moderation_list_reports(uuid, text, text, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_list_reports(uuid, text, text, integer) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_assign_case(
  p_moderator uuid,
  p_report_id uuid
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_report app.player_report;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;
  SELECT * INTO v_report FROM app.player_report WHERE id = p_report_id FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'not_found'));
  END IF;

  UPDATE app.player_report
  SET assigned_moderator_id = p_moderator,
      status = CASE WHEN status = 'open' THEN 'in_review' ELSE status END,
      updated_at = clock_timestamp()
  WHERE id = v_report.id;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id
  ) VALUES (
    p_moderator, 'case_assigned', v_report.reported_account_id, v_report.id
  );

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('reportId', v_report.id, 'assignedModeratorId', p_moderator));
END $$;
REVOKE ALL ON FUNCTION app.moderation_assign_case(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_assign_case(uuid, uuid) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_add_case_note(
  p_moderator uuid,
  p_report_id uuid,
  p_body text
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_report app.player_report;
  v_note_id uuid;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;
  IF length(btrim(COALESCE(p_body, ''))) < 1 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('body', 'required'));
  END IF;
  IF length(btrim(COALESCE(p_body, ''))) > 2000 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('body', 'too_long'));
  END IF;
  SELECT * INTO v_report FROM app.player_report WHERE id = p_report_id;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('report', 'not_found'));
  END IF;

  INSERT INTO app.moderation_case_note (report_id, author_account_id, body)
  VALUES (v_report.id, p_moderator, btrim(p_body))
  RETURNING id INTO v_note_id;

  INSERT INTO app.moderation_audit_log (
    actor_account_id, action, target_account_id, report_id, metadata
  ) VALUES (
    p_moderator, 'note_added', v_report.reported_account_id, v_report.id,
    jsonb_build_object('noteId', v_note_id)
  );

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('noteId', v_note_id));
END $$;
REVOKE ALL ON FUNCTION app.moderation_add_case_note(uuid, uuid, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_add_case_note(uuid, uuid, text) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_list_appeals(
  p_moderator uuid,
  p_status text DEFAULT 'pending',
  p_limit integer DEFAULT 50
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_lim integer := GREATEST(1, LEAST(COALESCE(p_limit, 50), 100));
  v_items jsonb;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;

  SELECT COALESCE(jsonb_agg(row_json), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'id', ap.id,
      'restrictionId', ap.restriction_id,
      'accountId', ap.account_id,
      'username', a.username,
      'scope', res.scope,
      'restrictionReason', res.reason,
      'expiresAt', res.expires_at,
      'liftedAt', res.lifted_at,
      'explanation', ap.explanation,
      'status', ap.status,
      'reviewNote', ap.review_note,
      'createdAt', ap.created_at,
      'reviewedAt', ap.reviewed_at
    ) AS row_json
    FROM app.restriction_appeal ap
    JOIN app.account a ON a.id = ap.account_id
    JOIN app.account_restriction res ON res.id = ap.restriction_id
    WHERE (p_status IS NULL OR p_status = 'all' OR ap.status = p_status)
    ORDER BY ap.created_at DESC
    LIMIT v_lim
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;
REVOKE ALL ON FUNCTION app.moderation_list_appeals(uuid, text, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_list_appeals(uuid, text, integer) TO service_role;

CREATE OR REPLACE FUNCTION app.moderation_read_audit(
  p_moderator uuid,
  p_limit integer DEFAULT 100
)
RETURNS jsonb
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_lim integer := GREATEST(1, LEAST(COALESCE(p_limit, 100), 200));
  v_items jsonb;
BEGIN
  IF NOT app.is_active_moderator(p_moderator) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('moderation', 'forbidden'));
  END IF;

  SELECT COALESCE(jsonb_agg(row_json), '[]'::jsonb)
  INTO v_items
  FROM (
    SELECT jsonb_build_object(
      'id', l.id,
      'action', l.action,
      'actorAccountId', l.actor_account_id,
      'actorUsername', act.username,
      'targetAccountId', l.target_account_id,
      'targetUsername', tgt.username,
      'reportId', l.report_id,
      'restrictionId', l.restriction_id,
      'metadata', l.metadata,
      'createdAt', l.created_at
    ) AS row_json
    FROM app.moderation_audit_log l
    JOIN app.account act ON act.id = l.actor_account_id
    LEFT JOIN app.account tgt ON tgt.id = l.target_account_id
    ORDER BY l.created_at DESC, l.id DESC
    LIMIT v_lim
  ) sub;

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('items', v_items));
END $$;
REVOKE ALL ON FUNCTION app.moderation_read_audit(uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.moderation_read_audit(uuid, integer) TO service_role;

CREATE OR REPLACE FUNCTION app.read_my_player_reports(p_actor uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
          'id', r.id,
          'referenceCode', r.reference_code,
          'sourceSurface', r.source_surface,
          'reason', r.reason,
          'status', CASE WHEN r.status IN ('resolved_action', 'resolved_warning', 'dismissed') THEN 'reviewed' ELSE 'received' END,
          'createdAt', r.created_at
        ) ORDER BY r.created_at DESC)
        FROM app.player_report r
        WHERE r.reporter_account_id = p_actor
      ), '[]'::jsonb)
    )
  );
$$;
REVOKE ALL ON FUNCTION app.read_my_player_reports(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_player_reports(uuid) TO service_role;

-- Enforce active messaging restrictions on direct message sends while preserving history reads.
CREATE OR REPLACE FUNCTION app.execute_social_command(p_subject uuid, p_session uuid, p_input jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE parsed jsonb; actor_id uuid; peer_id uuid; target uuid; request_id uuid; player app.account; command jsonb; kind text;
BEGIN
 IF current_setting('transaction_isolation')<>'read committed' THEN
  RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='social session command requires read committed'; END IF;
 parsed:=app.social_command_terms(p_input);
 IF parsed IS NULL THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','invalid')); END IF;
 target:=(parsed->>'targetId')::uuid; request_id:=(parsed->>'requestId')::uuid;
 kind:=p_input->>'kind'; command:=p_input->'command';
 PERFORM id FROM auth.users WHERE id=p_subject FOR KEY SHARE;
 SELECT id INTO actor_id FROM app.account WHERE auth_subject=p_subject;
 IF actor_id IS NULL THEN RAISE EXCEPTION USING ERRCODE='28000',MESSAGE='verified social account required'; END IF;
 IF kind='send_dm' THEN
  SELECT CASE WHEN c.dm_low_account_id=actor_id THEN c.dm_high_account_id
   WHEN c.dm_high_account_id=actor_id THEN c.dm_low_account_id END INTO peer_id
   FROM app.conversation c WHERE c.id=target AND c.kind='dm';
 ELSE peer_id:=target;
 END IF;
 PERFORM id FROM app.account WHERE id IN (actor_id,peer_id) ORDER BY id FOR NO KEY UPDATE;
 player:=app.lock_session_account(p_subject,p_session);
 IF player.id IS DISTINCT FROM actor_id THEN
  RAISE EXCEPTION USING ERRCODE='28000',MESSAGE='verified social account changed'; END IF;
 CASE kind
 WHEN 'friendship' THEN RETURN app.change_friendship(player.id,target,command->>'action',request_id);
 WHEN 'block' THEN RETURN app.change_block(player.id,target,(command->>'blocked')::boolean,request_id);
 WHEN 'open_dm' THEN RETURN app.open_direct_conversation(player.id,target,request_id);
 WHEN 'send_dm' THEN
  IF app.has_active_restriction(player.id, 'messaging') THEN
   RETURN jsonb_build_object('status','fail','data',jsonb_build_object('restriction','messaging_restricted'));
  END IF;
  RETURN app.send_direct_message(player.id,target,command->>'body',request_id);
 END CASE;
 RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='validated social operation missing';
EXCEPTION WHEN invalid_authorization_specification THEN
 RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
WHEN check_violation THEN
 IF SQLERRM='request identity was used for different command terms' THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','conflict')); END IF;
 RAISE;
END $function$;

NOTIFY pgrst, 'reload schema';
COMMIT;
