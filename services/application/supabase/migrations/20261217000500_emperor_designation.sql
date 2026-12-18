-- An explicit leader replaces the default middle seat. The event lock also
-- serializes seat changes and freezes the two choices when launching the room.
CREATE OR REPLACE FUNCTION app.designate_event_emperor(
  p_event_id uuid,
  p_participant_id uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = ''
AS $$
DECLARE
  actor uuid := app.current_account_id();
  ev app.event;
  chosen app.event_participant;
BEGIN
  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR UPDATE;
  IF NOT FOUND OR actor IS NULL OR ev.host_account_id IS DISTINCT FROM actor
    OR ev.state <> 'lobby' OR ev.origin <> 'player'
    OR NOT EXISTS (SELECT FROM app.table_profile_revision
                   WHERE id = ev.table_profile_revision_id AND key = 'emperor') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Emperor lobby unavailable'));
  END IF;
  SELECT * INTO chosen FROM app.event_participant
    WHERE event_id = ev.id AND id = p_participant_id
      AND NOT dropped AND team_ref IN ('team_a', 'team_b') FOR UPDATE;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','Choose a seated player'));
  END IF;
  UPDATE app.event_participant SET is_emperor = (id = chosen.id)
    WHERE event_id = ev.id AND team_ref = chosen.team_ref;
  UPDATE app.event SET countdown_ends_at = NULL WHERE id = ev.id AND countdown_ends_at IS NOT NULL;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object(
    'eventId',ev.id,'participantId',chosen.id));
END
$$;
REVOKE ALL ON FUNCTION app.designate_event_emperor(uuid,uuid) FROM PUBLIC, anon;
GRANT EXECUTE ON FUNCTION app.designate_event_emperor(uuid,uuid) TO authenticated;

-- The six public dice select the starting side. Keep the verifiable roll winner
-- as chooser, and record that side's emperor as the first player immediately.
CREATE OR REPLACE FUNCTION app.emperor_first_player() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
DECLARE
  leaders integer[];
  team text;
  match_key uuid;
BEGIN
  SELECT r.emperor_seats, s.team_ref, s.match_id INTO leaders, team, match_key
    FROM app.match_seat s
    JOIN app.match m ON m.id = s.match_id
    JOIN app.room r ON r.id = m.room_id
    WHERE s.id = NEW.chooser_id AND r.event_variant = 'emperor';
  IF FOUND THEN
    SELECT id INTO STRICT NEW.first_id FROM (
      SELECT id, seat_index, row_number() OVER (ORDER BY seat_index) AS position
      FROM app.match_seat WHERE match_id = match_key AND team_ref = team
    ) members
    ORDER BY (seat_index = ANY(leaders)) DESC, (position = 2) DESC, seat_index
    LIMIT 1;
    NEW.choice_expires_at := NULL;
  END IF;
  RETURN NEW;
END
$$;
REVOKE ALL ON FUNCTION app.emperor_first_player() FROM PUBLIC, anon, authenticated;
DROP TRIGGER IF EXISTS emperor_first_player ON app.native_opening_selection;
CREATE TRIGGER emperor_first_player BEFORE INSERT ON app.native_opening_selection
FOR EACH ROW WHEN (NEW.first_id IS NULL)
EXECUTE FUNCTION app.emperor_first_player();
NOTIFY pgrst, 'reload schema';
