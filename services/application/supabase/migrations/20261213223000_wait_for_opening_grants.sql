BEGIN;

-- A bot that wins the roll may decide before its room grant has been
-- adopted and delivered to the match. Use the same readiness predicate as
-- accept_reserved_game. Its locked check remains authoritative at commit.
CREATE OR REPLACE FUNCTION app.read_native_opening_material(p_game uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE choice app.native_opening_selection;
BEGIN
  choice := app.ensure_native_opening_selection(p_game);
  IF choice.first_id IS NULL OR EXISTS (
    SELECT FROM app.game g JOIN app.match_seat seat ON seat.match_id = g.match_id
    WHERE g.id = p_game AND seat.controller_kind = 'ai'
      AND NOT EXISTS (
        SELECT FROM app.ai_runner_binding b
        JOIN app.controller_grant grant_row ON grant_row.binding_id = b.id
          AND grant_row.binding_epoch = b.binding_epoch AND grant_row.match_seat_id = seat.id
        WHERE b.match_seat_id = seat.id AND b.bootstrap_receipt_id IS NOT NULL
          AND b.desired_state = 'running' AND app.ai_slot_ready(b.room_slot_id)
          AND grant_row.state = 'active' AND grant_row.delivery_state = 'delivered'
          AND b.ready_deck_revision_id = seat.source_revision_id
      )
  ) THEN
    RETURN '{"ready":false}';
  END IF;
  RETURN jsonb_build_object('ready',true,'contextId',choice.context_id,
    'firstSeatId',choice.first_id,'seedA',choice.seed_a,'seedB',choice.seed_b);
END $$;

COMMIT;
