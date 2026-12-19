-- Accept Limited event decks (Draft / Sealed / Cube) submitted via app.event_participant
-- inside app.accept_match_decks:
--   1. Limited decks created from an event pool have library.source_kind = 'system_pool'
--      and library.format_id pointing to a limited format ('draft', 'sealed', or 'cube').
--   2. Human seats in a Limited event (source_match.event_id IS NOT NULL) are authorized
--      to play the pool-verified deck_revision_id stored on their app.event_participant row.
--   3. Collection-play Limited events whose decks were already pool-verified into
--      app.event_participant bypass the legacy app.limited_match_seat_pool table check.

DO $migration$
DECLARE
  v_def text;
  v_old_fmt text;
  v_new_fmt text;
  v_old_human text;
  v_new_human text;
  v_old_coll text;
  v_new_coll text;
BEGIN
  SELECT pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure)
    INTO v_def;

  -- 1. Allow cross-limited format_id (e.g. deck stored under 'draft' for a 'sealed' or 'cube' event)
  IF strpos(v_def, 'lf.key IN (''draft'', ''sealed'', ''cube'')') = 0 THEN
    v_old_fmt := 'library.format_id <> source_match.format_id';
    v_new_fmt := '(library.format_id <> source_match.format_id AND NOT (source_match.event_id IS NOT NULL AND format_row.key IN (''draft'', ''sealed'', ''cube'') AND EXISTS (SELECT 1 FROM app.format lf WHERE lf.id = library.format_id AND lf.key IN (''draft'', ''sealed'', ''cube''))))';
    IF strpos(v_def, v_old_fmt) = 0 THEN
      RAISE EXCEPTION 'Could not find format_id check in app.accept_match_decks';
    END IF;
    v_def := replace(v_def, v_old_fmt, v_new_fmt);
  END IF;

  -- 2. Allow human seats in Limited events to use their event_participant system_pool deck_revision_id
  IF strpos(v_def, 'ep.deck_revision_id = revision.id') = 0 THEN
    v_old_human := 'OR (seat.controller_kind = ''human'' AND (';
    v_new_human := 'OR (seat.controller_kind = ''human'' AND NOT (source_match.event_id IS NOT NULL AND format_row.key IN (''draft'', ''sealed'', ''cube'') AND seat.sponsor_id IS NULL AND library.source_kind = ''system_pool'' AND EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = source_match.event_id AND ep.account_id = seat.account_id AND ep.deck_revision_id = revision.id)) AND (';
    IF strpos(v_def, v_old_human) = 0 THEN
      RAISE EXCEPTION 'Could not find human seat deck check in app.accept_match_decks';
    END IF;
    v_def := replace(v_def, v_old_human, v_new_human);
  END IF;

  -- 3. Allow collection-play Limited events whose deck_revision_id is already verified on event_participant
  IF strpos(v_def, 'ep.deck_revision_id = (input->>''revisionId'')::uuid') = 0 THEN
    v_old_coll := E'WHERE s.controller_kind = ''human''\n        AND (\n          pool.room_id IS NULL';
    v_new_coll := E'WHERE s.controller_kind = ''human''\n        AND NOT (source_match.event_id IS NOT NULL AND EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = source_match.event_id AND ep.account_id = s.account_id AND ep.deck_revision_id = (input->>''revisionId'')::uuid))\n        AND (\n          pool.room_id IS NULL';
    IF strpos(v_def, v_old_coll) = 0 THEN
      -- Fallback whitespace-agnostic match on pool.room_id IS NULL
      v_old_coll := 'pool.room_id IS NULL';
      v_new_coll := '(pool.room_id IS NULL AND NOT (source_match.event_id IS NOT NULL AND EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = source_match.event_id AND ep.account_id = s.account_id AND ep.deck_revision_id = (input->>''revisionId'')::uuid)))';
      IF strpos(v_def, v_old_coll) = 0 THEN
        RAISE EXCEPTION 'Could not find collection limited pool check in app.accept_match_decks';
      END IF;
      -- Also guard the pool.printing_counts check when event_participant verified it
      v_def := replace(v_def, v_old_coll, v_new_coll);
    ELSE
      v_def := replace(v_def, v_old_coll, v_new_coll);
    END IF;
  END IF;

  EXECUTE v_def;
END $migration$;

CREATE OR REPLACE FUNCTION app.guard_limited_accepted_match()
 RETURNS trigger
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  matched app.match;
  fmt_key text;
  is_open_pilot boolean := false;
  is_scheduled_collection boolean := false;
BEGIN
  SELECT m.* INTO STRICT matched FROM app.match m WHERE m.id = NEW.target_ref::uuid;
  SELECT f.key INTO fmt_key FROM app.format f WHERE f.id = matched.format_id;
  IF fmt_key NOT IN ('draft', 'sealed', 'cube') THEN
    RETURN NEW;
  END IF;

  -- Unified event-backed Limited matches (Sealed Deck, Booster Draft, Cube Draft, Cube Sealed)
  -- verify every seat's submitted deck against the seat's pool-backed event_participant revision.
  IF matched.event_id IS NOT NULL
     AND EXISTS (
       SELECT 1
       FROM app.event ev
       WHERE ev.id = matched.event_id
         AND ev.card_source IN ('sealed_deck', 'booster_draft', 'cube_draft', 'cube_sealed')
     )
     AND NOT EXISTS (
       SELECT 1
       FROM app.match_seat seat
       WHERE seat.match_id = matched.id
         AND NOT EXISTS (
           SELECT 1
           FROM app.event_participant ep
           WHERE ep.event_id = matched.event_id
             AND ep.seat_index = seat.seat_index
             AND ep.deck_revision_id = seat.source_revision_id
             AND (
               (seat.controller_kind = 'human' AND ep.account_id = seat.account_id)
               OR (seat.controller_kind = 'ai' AND ep.controller_kind = 'ai')
             )
         )
     ) THEN
    RETURN NEW;
  END IF;

  is_open_pilot := fmt_key IN ('draft', 'sealed', 'cube')
    AND matched.mode = 'open'
    AND matched.structure = 'bo1'
    AND NOT matched.competitive;

  is_scheduled_collection := matched.mode = 'collection'
    AND matched.structure IN ('bo1', 'bo3')
    AND EXISTS (
      SELECT 1
      FROM app.room r
      JOIN app.event ev ON ev.id = r.scheduled_event_id
      WHERE r.id = matched.room_id
        AND ev.origin = 'system_scheduled'
        AND ev.play_mode = 'collection'
        AND ev.format_id = matched.format_id
        AND (NOT matched.competitive OR ev.is_ranked)
    );

  IF (NOT is_open_pilot AND NOT is_scheduled_collection)
     OR EXISTS (
       SELECT 1
       FROM app.match_seat seat
       WHERE seat.match_id = matched.id
         AND (
           (seat.controller_kind <> 'human' AND (NOT is_scheduled_collection OR matched.competitive))
           OR (seat.controller_kind = 'human' AND NOT EXISTS (
             SELECT 1
             FROM app.room_slot s
             WHERE s.room_id = matched.room_id
               AND s.account_id = seat.account_id
               AND s.retired_at IS NULL
               AND app.limited_match_seat_pool_proof(
                 matched.room_id,
                 s.id,
                 seat.account_id,
                 matched.format_id,
                 matched.accepted_release_id,
                 seat.source_revision_id
               ) IS NOT NULL
           ))
         )
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'match deck lacks a sealed limited seat pool';
  END IF;
  RETURN NEW;
END $function$;

-- Also allow Limited event decks (library.source_kind = 'system_pool' backed by
-- app.event_participant.deck_revision_id) inside app.read_native_human_presentation
-- so /v1/games/{id}/stream resolves cosmetics cleanly for Sealed/Draft/Cube matches.
CREATE OR REPLACE FUNCTION app.read_native_human_presentation(
  p_subject uuid,
  p_session uuid,
  p_game uuid,
  p_context uuid,
  p_free jsonb
)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  access jsonb; matched app.match; seat app.match_seat; revision app.deck_revision;
  library app.deck; owner_id uuid; appearance_owner_id uuid; lifecycle text; selection jsonb; items jsonb := '[]';
  slot_kind text; slot_key text; free_id uuid;
  is_limited_event_deck boolean := false;
  unauthorized constant jsonb := '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
  unavailable constant jsonb := '{"status":"fail","data":{"game":"unavailable"}}'::jsonb;
  no_presentation constant jsonb := '{"status":"fail","data":{"presentation":"unavailable"}}'::jsonb;
BEGIN
  IF p_subject IS NULL OR p_session IS NULL OR p_game IS NULL OR p_context IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_subject, p_session, p_game, p_context) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native presentation identity';
  END IF;
  IF NOT app.valid_appearance_selection(p_free) OR p_free->>'petId' IS NOT NULL OR p_free->'playmatId' IS DISTINCT FROM 'null'::jsonb THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid native free presentation';
  END IF;
  FOREACH slot_kind IN ARRAY ARRAY['back', 'sleeve', 'dice'] LOOP
    slot_key := slot_kind || 'Id';
    free_id := (p_free->>slot_key)::uuid;
    IF p_free->>slot_key IS DISTINCT FROM free_id::text OR NOT EXISTS (
      SELECT 1 FROM app.cosmetic c WHERE c.id = free_id AND c.kind = slot_kind AND c.is_free AND c.state = 'active'
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'native free presentation is not configured';
    END IF;
  END LOOP;
  access := app.read_native_human_access(p_subject, p_session, p_game, p_context);
  IF access = unauthorized OR access = unavailable THEN RETURN access; END IF;
  IF access->>'status' IS DISTINCT FROM 'success' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native presentation access is inconsistent';
  END IF;
  SELECT * INTO matched FROM app.match WHERE id = (access->'data'->'source'->>'matchId')::uuid;
  IF matched.id IS NULL THEN RETURN no_presentation; END IF;

  FOR seat IN SELECT * FROM app.match_seat WHERE match_id = matched.id ORDER BY seat_index LOOP
    SELECT * INTO revision FROM app.deck_revision WHERE id = seat.source_revision_id;
    SELECT * INTO library FROM app.deck WHERE id = revision.deck_id;
    IF seat.deck_accepted_at IS NULL OR revision.id IS NULL OR revision.sealed_at IS NULL OR library.id IS NULL THEN
      RETURN no_presentation;
    END IF;
    is_limited_event_deck := matched.event_id IS NOT NULL
      AND library.source_kind = 'system_pool'
      AND EXISTS (
        SELECT 1
        FROM app.event_participant ep
        WHERE ep.event_id = matched.event_id
          AND ep.seat_index = seat.seat_index
          AND ep.deck_revision_id = revision.id
      );
    IF seat.controller_kind = 'human' THEN
      owner_id := seat.account_id;
      IF owner_id IS NULL OR seat.sponsor_id IS NOT NULL THEN
        RETURN no_presentation;
      END IF;
      IF is_limited_event_deck THEN
        appearance_owner_id := owner_id;
      ELSIF library.source_kind = 'account' THEN
        IF library.account_id IS DISTINCT FROM owner_id THEN
          IF NOT (matched.mode = 'open' AND NOT matched.competitive AND (matched.share_host_decks OR app.has_room_deck_loan(matched.room_id, owner_id, revision.id)) AND library.account_id = matched.host_id) THEN
            RETURN no_presentation;
          END IF;
        END IF;
        appearance_owner_id := library.account_id;
      ELSE
        RETURN no_presentation;
      END IF;
    ELSIF seat.controller_kind = 'ai' THEN
      owner_id := seat.sponsor_id;
      IF owner_id IS NULL OR seat.account_id IS NOT NULL THEN RETURN no_presentation; END IF;
      IF library.source_kind = 'account' THEN
        IF library.account_id IS DISTINCT FROM owner_id
           AND NOT (matched.mode = 'open' AND NOT matched.competitive AND matched.share_host_decks AND library.account_id = matched.host_id) THEN
          RETURN no_presentation;
        END IF;
        appearance_owner_id := library.account_id;
      ELSIF is_limited_event_deck THEN
        appearance_owner_id := owner_id;
      ELSIF library.source_kind = 'system_pool' THEN
        IF library.account_id IS NOT NULL OR library.system_pool_ref IS NULL OR library.source_manifest_ref IS NULL THEN
          RETURN no_presentation;
        END IF;
        appearance_owner_id := owner_id;
      ELSE
        RETURN no_presentation;
      END IF;
    ELSE
      RETURN no_presentation;
    END IF;

    SELECT state INTO lifecycle FROM app.account WHERE id = appearance_owner_id;
    IF lifecycle IS NULL OR lifecycle NOT IN ('active', 'deletion_pending', 'deleted') THEN
      RETURN no_presentation;
    END IF;
    IF seat.controller_kind = 'ai' THEN
      selection := app.resolve_bot_appearance(seat.id, p_free);
    ELSIF lifecycle = 'deleted' THEN
      selection := p_free;
    ELSE
      selection := app.resolve_account_appearance(appearance_owner_id, library.back_id, library.sleeve_id, library.dice_id, library.playmat_id);
      IF app.has_cosmetic(appearance_owner_id, app.deck_pet(library), 'pet') THEN
        selection := selection || jsonb_build_object('petId',app.deck_pet(library));
      END IF;
    END IF;
    items := items || jsonb_build_array(jsonb_build_object('seatId', seat.id, 'appearance', selection));
  END LOOP;

  IF jsonb_array_length(items) NOT BETWEEN 2 AND 6 THEN RETURN no_presentation; END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object(
    'version', 'native-presentation-v1',
    'access', access->'data',
    'presentation', jsonb_build_object('seats', items)
  ));
END $function$;
