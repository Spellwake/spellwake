-- Viewers have no native player stream. Return only the same public, resolved
-- cosmetic IDs for the accepted seats they can already read. No deck identifiers,
-- revisions, private inventory, clocks, actions or live game state are returned.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_match_appearances(p_match uuid)
RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  seats jsonb;
BEGIN
  IF p_match IS NULL OR app.can_read_match(p_match) IS NOT TRUE THEN
    RETURN NULL;
  END IF;
  SELECT jsonb_agg(jsonb_build_object('seatId', s.id, 'appearance',
    CASE WHEN s.controller_kind = 'ai' THEN app.resolve_bot_appearance(s.id, NULL)
    ELSE app.resolve_account_appearance(a.id, d.back_id, d.sleeve_id, d.dice_id, d.playmat_id)
      || CASE WHEN app.has_cosmetic(a.id, app.deck_pet(d), 'pet')
        THEN jsonb_build_object('petId', app.deck_pet(d)) ELSE '{}'::jsonb END
    END) ORDER BY s.seat_index)
  INTO seats
  FROM app.match_seat s
  JOIN app.match m ON m.id = s.match_id
  JOIN app.deck_revision r ON r.id = s.source_revision_id AND r.sealed_at IS NOT NULL
  JOIN app.deck d ON d.id = r.deck_id
  LEFT JOIN app.account a ON a.id = d.account_id
  WHERE s.match_id = p_match AND s.deck_accepted_at IS NOT NULL
    AND (s.controller_kind = 'ai' OR (
      s.controller_kind = 'human' AND a.state IN ('active', 'deletion_pending')
      AND (d.account_id = s.account_id OR
        (m.mode = 'open' AND NOT m.competitive AND m.share_host_decks AND d.account_id = m.host_id))
    ));
  RETURN jsonb_build_object('seats', coalesce(seats, '[]'::jsonb));
END $$;

REVOKE ALL ON FUNCTION app.read_match_appearances(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_match_appearances(uuid) TO authenticated;

COMMIT;
