BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

CREATE OR REPLACE FUNCTION app.read_my_social_people(p_kind text, p_query text, p_after uuid, p_limit integer)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path = ''
AS $$
DECLARE actor uuid:=app.current_account_id(); authority jsonb; evaluated timestamptz:=statement_timestamp(); items jsonb;
BEGIN
 IF p_kind IS NULL OR p_kind NOT IN ('directory','threads') OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100
 OR p_after='00000000-0000-0000-0000-000000000000'::uuid
 OR (p_kind='directory' AND (p_query IS NULL OR length(btrim(p_query)) NOT BETWEEN 1 AND 64))
 OR (p_kind='threads' AND p_query IS NOT NULL) THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('page','invalid')); END IF;
 IF actor IS NULL THEN
  authority:=app.read_current_session(); IF authority->>'status'='fail' THEN RETURN authority; END IF;
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('account','unavailable')); END IF;
 -- Compute the actor's recent opponents once. The later of the two
 -- completion timestamps controls the contact window.
 WITH recent AS MATERIALIZED (
   SELECT DISTINCT peer.account_id AS id
   FROM app.game_participation mine JOIN app.game_participation peer
     ON peer.game_id = mine.game_id AND peer.account_id <> actor
   WHERE mine.account_id = actor AND mine.real_game AND peer.real_game
     AND greatest(mine.completed_at,peer.completed_at) BETWEEN evaluated - interval '336 hours' AND evaluated
 ), candidates AS (
   SELECT a.id FROM app.account a
   WHERE p_kind = 'directory' AND a.state = 'active' AND a.id <> actor
     AND strpos(translate(a.username,'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz'),
                translate(btrim(p_query),'ABCDEFGHIJKLMNOPQRSTUVWXYZ','abcdefghijklmnopqrstuvwxyz')) > 0
   UNION ALL
   SELECT id FROM app.social_thread_candidates(actor,evaluated,NULL) WHERE p_kind = 'threads'
 ), selected AS MATERIALIZED (
   SELECT id FROM candidates WHERE p_after IS NULL OR id > p_after ORDER BY id LIMIT p_limit
 ), unread AS (
   SELECT m.conversation_id, count(*)::text AS tally
   FROM app.notification n JOIN app.message m
     ON m.id = CASE WHEN n.source_ref ~ '^[0-9a-fA-F-]{36}$' THEN n.source_ref::uuid END
   WHERE n.recipient_id = actor AND n.source_kind = 'dm_message'
     AND n.read_at IS NULL AND m.sender_id <> actor
   GROUP BY m.conversation_id
 )
 SELECT coalesce(jsonb_agg(app.account_identity_json(a) || jsonb_build_object(
   'relationship', CASE
     WHEN a.state = 'deleted' THEN 'none'
     WHEN f.state = 'accepted' THEN 'friend'
     WHEN f.state = 'pending' AND f.requested_by_id = actor THEN 'outgoing_request'
     WHEN f.state = 'pending' THEN 'incoming_request'
     ELSE 'none' END,
   'friendshipId', CASE WHEN a.state <> 'deleted' AND f.state IN ('pending','accepted') THEN f.id END,
   'isBlocked', outgoing.id IS NOT NULL,
   'canContact', me.state = 'active' AND a.state = 'active'
     AND outgoing.id IS NULL AND incoming.id IS NULL
     AND (coalesce(f.state = 'accepted', false) OR recent.id IS NOT NULL),
   'conversationId', c.id,
   'unreadMessages', coalesce(unread.tally,'0'),
   'supporter', a.state = 'active' AND supporter.active_tier_id IS NOT NULL,
   'presence', CASE WHEN a.state <> 'deleted' AND f.state = 'accepted'
                          AND outgoing.id IS NULL AND incoming.id IS NULL
     THEN CASE WHEN ap.updated_at >= evaluated - interval '90 seconds' THEN ap.status ELSE 'offline' END
   END
 ) ORDER BY a.id),'[]') INTO items
 FROM selected s JOIN app.account a ON a.id = s.id AND a.id <> actor
 JOIN app.account me ON me.id = actor
 LEFT JOIN app.friendship f ON f.account_low_id = least(actor,a.id) AND f.account_high_id = greatest(actor,a.id)
 LEFT JOIN app.block outgoing ON outgoing.blocker_id = actor AND outgoing.blocked_id = a.id
 LEFT JOIN app.block incoming ON incoming.blocker_id = a.id AND incoming.blocked_id = actor
 LEFT JOIN recent ON recent.id = a.id
 LEFT JOIN app.patreon_membership supporter ON supporter.account_id = a.id AND supporter.active
 LEFT JOIN app.account_presence ap ON ap.account_id = a.id
 LEFT JOIN app.conversation c ON c.kind = 'dm'
   AND c.dm_low_account_id = least(actor,a.id) AND c.dm_high_account_id = greatest(actor,a.id)
   AND EXISTS (SELECT FROM app.conversation_member cm WHERE cm.conversation_id = c.id AND cm.account_id = actor)
 LEFT JOIN unread ON unread.conversation_id = c.id;
 RETURN jsonb_build_object('status','success','data',jsonb_build_object('accountId',actor,'items',items,
  'nextCursor',CASE WHEN jsonb_array_length(items)=p_limit THEN items->-1->>'id' END));
END $$;

COMMIT;
