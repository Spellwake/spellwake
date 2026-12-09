-- Fix is_limited_event in app.consume_milestone_game_activity so Constructed
-- events (Weekly Swiss / Commander Pods) do not mirror facts into native:limited:*.

BEGIN;

CREATE OR REPLACE FUNCTION app.consume_milestone_game_activity(
  p_game_id uuid
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = app, public
AS $$
DECLARE
  source_game app.game%ROWTYPE;
  source_match app.match%ROWTYPE;
  has_ai boolean;
  is_limited_event boolean;
  fact record;
  resolved_account_id uuid;
  resolved_kind text;
  resolved_subject text;
BEGIN
  SELECT * INTO source_game
  FROM app.game
  WHERE id = p_game_id;

  IF NOT FOUND OR source_game.concluded_at IS NULL THEN
    RETURN;
  END IF;

  SELECT * INTO source_match
  FROM app.match
  WHERE id = source_game.match_id;

  IF NOT FOUND OR source_match.mode <> 'collection' THEN
    RETURN;
  END IF;

  SELECT EXISTS (
    SELECT 1
    FROM app.match_seat ms
    WHERE ms.match_id = source_match.id
      AND ms.controller_kind = 'ai'
  ) INTO has_ai;

  IF has_ai THEN
    RETURN;
  END IF;

  SELECT EXISTS (
    SELECT 1
    FROM app.event ev
    WHERE ev.id = source_match.event_id
      AND ev.card_source IN (
        'booster_draft',
        'sealed_deck',
        'prerelease_sealed',
        'cube_draft',
        'cube_sealed'
      )
  ) INTO is_limited_event;

  FOR fact IN
    SELECT *
    FROM app.game_activity_fact
    WHERE game_id = p_game_id
    ORDER BY created_at, id
  LOOP
    resolved_account_id := fact.account_id;
    IF resolved_account_id IS NULL AND fact.seat_index IS NOT NULL THEN
      SELECT ms.account_id INTO resolved_account_id
      FROM app.match_seat ms
      WHERE ms.match_id = source_match.id
        AND ms.seat_index = fact.seat_index;
    END IF;

    IF resolved_account_id IS NULL THEN
      CONTINUE;
    END IF;

    resolved_kind := fact.fact_kind;
    resolved_subject := fact.fact_subject;

    IF resolved_kind = 'cast_spell' AND resolved_subject IS NULL THEN
      resolved_subject := NULL;
    END IF;

    PERFORM app.apply_milestone_fact(
      resolved_account_id,
      fact.id,
      resolved_kind,
      resolved_subject,
      fact.fact_value
    );

    -- Mirror native:* facts into native:limited:* ONLY for real Limited events.
    IF is_limited_event AND resolved_kind LIKE 'native:%' THEN
      PERFORM app.apply_milestone_fact(
        resolved_account_id,
        fact.id,
        'native:limited:' || substr(resolved_kind, 8),
        resolved_subject,
        fact.fact_value
      );
    END IF;
  END LOOP;
END;
$$;

COMMIT;
