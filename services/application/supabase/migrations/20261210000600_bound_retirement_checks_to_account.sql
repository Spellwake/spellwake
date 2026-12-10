BEGIN;

-- Terminal proof verification loads retained game history. Collect this account's
-- matches and rooms first so unrelated accounts never incur that work.
CREATE OR REPLACE FUNCTION app.account_game_retirement_blocked(p_account uuid) RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
 WITH account_matches AS MATERIALIZED (
   SELECT DISTINCT seat.match_id AS id FROM app.match_seat seat
   WHERE p_account IN (seat.account_id, seat.sponsor_id)
 ), account_rooms AS MATERIALIZED (
   SELECT r.id, r.host_id, r.state FROM app.room r
   WHERE r.host_id = p_account OR EXISTS (
     SELECT 1 FROM app.room_slot s WHERE s.room_id = r.id AND s.retired_at IS NULL
     AND p_account IN (s.account_id, s.sponsor_id)
   )
 )
 SELECT EXISTS(SELECT 1 FROM account_matches m WHERE NOT app.retirement_match_ready(m.id))
 OR EXISTS(SELECT 1 FROM app.queue_entry WHERE account_id=p_account AND state IN('queued','claimed'))
 OR EXISTS(SELECT 1 FROM app.invitation WHERE issuer_id=p_account AND state='active')
 OR EXISTS(SELECT 1 FROM account_rooms r WHERE (
 r.state IN('lobby','countdown') OR (r.state='started' AND NOT EXISTS(SELECT 1 FROM app.match m WHERE m.room_id=r.id AND app.retirement_match_ready(m.id)))
 OR (r.state='closed' AND NOT EXISTS(SELECT 1 FROM app.command_receipt source WHERE source.state='accepted' AND ((source.scope='room_leave' AND source.account_id=r.host_id AND source.response_payload->'data'->>'resourceId'=r.id::text) OR (source.scope='queue_cancel' AND EXISTS(SELECT 1 FROM app.queue_entry q WHERE q.claimed_room_id=r.id AND q.id::text=source.target_ref AND q.account_id=source.account_id)))))))
 OR EXISTS(SELECT 1 FROM app.ai_runner_binding b JOIN app.room_slot slot ON slot.id=b.room_slot_id JOIN app.room room ON room.id=slot.room_id WHERE (slot.sponsor_id=p_account OR room.host_id=p_account) AND (b.bootstrap_receipt_id IS NULL OR b.desired_state<>'stopped' OR b.stop_receipt_id IS NULL OR NOT app.ai_stop_confirmed(b.id,b.stop_receipt_id) OR EXISTS(SELECT 1 FROM app.read_ai_stop_work(b.id)) OR EXISTS(SELECT 1 FROM app.controller_grant WHERE binding_id=b.id AND state='active')))
 OR EXISTS(SELECT 1 FROM app.ai_loss_exposure e JOIN app.ai_loss_bucket b ON b.id=e.bucket_id WHERE b.sponsor_id=p_account AND e.state='reserved')
 OR EXISTS(SELECT 1 FROM app.ante_commitment c WHERE EXISTS(SELECT 1 FROM app.match_seat seat WHERE seat.match_id=c.match_id AND p_account IN(seat.account_id,seat.sponsor_id)) AND c.state NOT IN('canceled','settled','refunded'))
 OR EXISTS(SELECT 1 FROM app.rank rank WHERE rank.account_id=p_account AND NOT EXISTS(SELECT 1 FROM app.competitive_result c JOIN app.command_receipt source ON source.scope='ranked_match_v1' AND source.principal_key='ranked-format:'||rank.format_id::text AND source.request_ref=c.match_result_id::text AND source.target_ref=c.match_result_id::text AND source.state='accepted' WHERE c.account_id=rank.account_id AND c.format_id=rank.format_id AND c.season_id=rank.season_id AND c.rating_before IS NOT NULL))
 OR EXISTS(SELECT 1 FROM app.competitive_result c WHERE c.account_id=p_account AND NOT EXISTS(SELECT 1 FROM app.command_receipt source WHERE source.scope='competitive_win_v1' AND source.principal_key='rewards:'||p_account::text AND source.target_ref=c.id::text AND source.request_ref=c.id::text AND source.state='accepted' AND (NOT c.win OR EXISTS(SELECT 1 FROM app.ledger_operation operation WHERE operation.id=source.operation_id AND operation.source_scope='competitive_win_v1' AND operation.source_ref=c.id::text AND operation.state='committed'))))
 OR EXISTS(SELECT 1 FROM app.command_receipt source WHERE source.state='pending' AND (
 (source.scope IN('host_candidate_v1','game_opening_v1','game_replay_v1') AND EXISTS(SELECT 1 FROM app.game g JOIN app.match_seat seat ON seat.match_id=g.match_id WHERE g.id::text=source.target_ref AND p_account IN(seat.account_id,seat.sponsor_id)))
 OR (source.scope='game_outcome_v1' AND EXISTS(SELECT 1 FROM app.game_result r JOIN app.game g ON g.id=r.game_id JOIN app.match_seat seat ON seat.match_id=g.match_id WHERE r.id::text=source.target_ref AND p_account IN(seat.account_id,seat.sponsor_id)))
 OR (source.scope='ranked_match_v1' AND EXISTS(SELECT 1 FROM app.match_result r JOIN app.match_seat seat ON seat.match_id=r.match_id WHERE r.id::text=source.target_ref AND p_account IN(seat.account_id,seat.sponsor_id)))
 OR (source.scope IN('ante_settlement_v1','ante_cancel_v1','ante_accept_v1') AND EXISTS(SELECT 1 FROM app.ante_commitment c JOIN app.match_seat seat ON seat.match_id=c.match_id WHERE (c.id::text=source.target_ref OR c.settlement_result_id::text=source.target_ref) AND p_account IN(seat.account_id,seat.sponsor_id)))
 OR (source.scope LIKE 'ai_%' AND EXISTS(SELECT 1 FROM app.ai_runner_binding b JOIN app.room_slot slot ON slot.id=b.room_slot_id WHERE (b.id::text=source.target_ref OR slot.id::text=source.target_ref OR b.match_seat_id::text=source.target_ref OR EXISTS(SELECT 1 FROM app.controller_grant grant_row WHERE grant_row.binding_id=b.id AND grant_row.id::text=source.target_ref)) AND slot.sponsor_id=p_account))
 ))
$$;

COMMIT;
