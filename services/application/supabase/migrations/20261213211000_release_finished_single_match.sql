BEGIN;

-- Tournament settlement deliberately skips single matches. Release the lobby
-- only on the final match result, never after a game inside a series.
CREATE FUNCTION app.finish_free_player_match(p_match uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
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
    AND e.tournament_structure = 'single_match' AND e.card_source = 'constructed'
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
END $$;

CREATE FUNCTION app.release_finished_single_match()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  PERFORM app.finish_free_player_match(NEW.id);
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.finish_free_player_match(uuid), app.release_finished_single_match()
  FROM PUBLIC, anon, authenticated, service_role;

CREATE TRIGGER release_finished_single_match AFTER UPDATE OF state ON app.match
  FOR EACH ROW WHEN (NEW.event_id IS NOT NULL AND NEW.state IN ('completed','no_contest')
                     AND NEW.state IS DISTINCT FROM OLD.state)
  EXECUTE FUNCTION app.release_finished_single_match();

-- Repair the same orphaned commitments for matches settled before this trigger.
SELECT app.finish_free_player_match(m.id)
FROM app.match m JOIN app.event e ON e.id = m.event_id
WHERE m.state IN ('completed','no_contest') AND e.state = 'running'
  AND e.tournament_structure = 'single_match' AND e.origin = 'player'
ORDER BY e.id;

COMMIT;
