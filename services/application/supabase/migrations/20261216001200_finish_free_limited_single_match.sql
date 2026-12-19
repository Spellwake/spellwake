-- Allow free player-hosted Limited single_match events (Sealed Deck, Booster Draft,
-- Cube Draft, Cube Sealed) to finalize cleanly when their match completes.

CREATE OR REPLACE FUNCTION app.finish_free_player_match(p_match uuid)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  finished uuid;
  result jsonb;
BEGIN
  SELECT e.id INTO finished
  FROM app.match m
  JOIN app.match_result mr ON mr.match_id = m.id
  JOIN app.event e ON e.id = m.event_id
  JOIN app.room r ON r.id = m.room_id AND r.launch_event_id = e.id
  WHERE m.id = p_match AND m.state IN ('completed','no_contest') AND NOT m.competitive
    AND e.state = 'running' AND e.origin = 'player' AND NOT e.is_ranked
    AND e.tournament_structure = 'single_match'
    AND e.card_source IN ('constructed', 'sealed_deck', 'booster_draft', 'cube_draft', 'cube_sealed', 'prerelease_sealed')
    AND e.pack_funding_mode = 'none' AND e.host_funding_hold_id IS NULL
    AND e.entry_product_unit_coins = 0 AND e.prize_fee_per_player_coins = 0
    AND e.host_extra_fee_coins = 0 AND e.system_entry_coins = 0
    AND NOT EXISTS (SELECT FROM app.event_prize_slot WHERE event_id = e.id)
    AND NOT EXISTS (SELECT FROM app.event_supply_reservation WHERE event_ref = e.id)
    AND NOT EXISTS (SELECT FROM app.event_participant WHERE event_id = e.id
                    AND (entry_hold_id IS NOT NULL OR payout_operation_id IS NOT NULL))
    AND NOT EXISTS (SELECT FROM app.ante_commitment WHERE match_id = m.id)
    AND NOT EXISTS (SELECT FROM app.match other WHERE other.event_id = e.id AND other.id <> m.id)
  FOR UPDATE OF e;
  IF NOT FOUND THEN RETURN; END IF;

  result := app.complete_event_payouts(finished, NULL);
  IF result->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION 'Failed to close free single-match event %', finished;
  END IF;
END $function$;
