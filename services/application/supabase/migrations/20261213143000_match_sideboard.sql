BEGIN;

-- The native game reader and qualification receipts require a sealed revision.
-- These snapshots belong to one seat's series. Never publish them to the library.
ALTER TABLE app.deck_revision
  ADD COLUMN sideboard_decision_id uuid REFERENCES app.between_game_decision(id),
  ADD COLUMN sideboard_fingerprint text,
  ADD CONSTRAINT sideboard_origin CHECK (
    (sideboard_decision_id IS NULL) = (sideboard_fingerprint IS NULL)
  );
CREATE UNIQUE INDEX match_sideboard_retry ON app.deck_revision(sideboard_decision_id,sideboard_fingerprint)
  WHERE sideboard_decision_id IS NOT NULL;
CREATE POLICY hide_match_sideboards ON app.deck_revision AS RESTRICTIVE
  FOR SELECT TO authenticated USING (sideboard_decision_id IS NULL);

-- A returned snapshot id must never become a lobby deck, a library head or
-- another seat's selection. The same seat can keep it after the next game.
CREATE FUNCTION app.guard_sideboard_use() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE selected uuid; origin app.between_game_decision;
BEGIN
  selected := (to_jsonb(NEW)->>TG_ARGV[0])::uuid;
  IF selected IS NULL THEN RETURN NEW; END IF;
  SELECT d.* INTO origin FROM app.deck_revision r
    JOIN app.between_game_decision d ON d.id=r.sideboard_decision_id
    WHERE r.id=selected;
  IF NOT FOUND THEN RETURN NEW; END IF;
  IF TG_TABLE_NAME='between_game_decision' THEN
    IF NEW.match_id=origin.match_id AND NEW.seat_id=origin.seat_id AND
       (NEW.id=origin.id OR origin.selected_deck_revision_id=selected) THEN RETURN NEW; END IF;
  END IF;
  RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='sideboard selection belongs to a different decision';
END $$;
REVOKE ALL ON FUNCTION app.guard_sideboard_use() FROM PUBLIC,anon,authenticated,service_role;
DO $$
DECLARE target text; field text;
BEGIN
  FOR target,field IN VALUES
    ('deck','current_revision_id'),('room_slot','deck_revision_id'),('queue_entry','deck_revision_id'),
    ('event_participant','deck_revision_id'),('event_lent_deck','deck_revision_id'),
    ('swiss_registration','deck_revision_id'),('ai_runner_binding','ready_deck_revision_id'),
    ('match_seat','source_revision_id'),('between_game_decision','selected_deck_revision_id')
  LOOP
    EXECUTE format('CREATE TRIGGER match_sideboard_scope BEFORE INSERT OR UPDATE OF %I ON app.%I
      FOR EACH ROW EXECUTE FUNCTION app.guard_sideboard_use(%L)',field,target,field);
  END LOOP;
END $$;

-- A specific loan never grants access to other revisions of the host's deck.
-- Source preparation and final qualification must agree on this exception.
CREATE FUNCTION app.has_sideboard_loan(p_match app.match,p_seat app.match_seat,p_revision uuid)
RETURNS boolean LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
  SELECT p_match.mode='open' AND NOT p_match.competitive AND p_seat.match_id=p_match.id
    AND p_seat.controller_kind='human'
    AND app.has_room_deck_loan(p_match.room_id,p_seat.account_id,p_seat.source_revision_id)
    AND EXISTS (
      SELECT FROM app.deck_revision original
      JOIN app.deck l ON l.id=original.deck_id AND l.account_id=p_match.host_id
      JOIN app.deck_revision r ON r.deck_id=l.id AND r.id=p_revision
      LEFT JOIN app.between_game_decision origin ON origin.id=r.sideboard_decision_id
      WHERE original.id=p_seat.source_revision_id
        AND (r.id=original.id OR (origin.match_id=p_match.id AND origin.seat_id=p_seat.id))
    )
$$;
REVOKE ALL ON FUNCTION app.has_sideboard_loan(app.match,app.match_seat,uuid)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
DO $loan$
DECLARE fn regprocedure; marker text; selection text; src text;
BEGIN
  FOR fn,marker,selection IN VALUES
    ('app.read_native_between_source(uuid,numeric,uuid)'::regprocedure,'library.account_id = seat.account_id','selected.id'),
    ('app.apply_between_game_reply(uuid,uuid,numeric,uuid,text,text,uuid)'::regprocedure,'deck.account_id = seat.account_id','chosen.id')
  LOOP
    src:=pg_get_functiondef(fn);
    IF position(marker IN src)=0 THEN RAISE EXCEPTION 'Unknown between-game owner guard on %',fn; END IF;
    EXECUTE replace(src,marker,marker||' OR app.has_sideboard_loan(m,seat,'||selection||')');
  END LOOP;
END $loan$;

-- Resolve only a pending human seat. Use its actual last selection, including
-- after a refresh or an independent edit to the original deck in the library.
CREATE FUNCTION app.read_match_sideboard(p_decision uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
  SELECT jsonb_build_object(
    'revisionId',r.id,
    'fixedSize',f.key='tlr',
    'minimumMain',(SELECT coalesce(sum(quantity),0)::int FROM (
        SELECT quantity FROM app.deck_entry WHERE revision_id=s.source_revision_id AND section='main'
        UNION ALL SELECT quantity FROM app.deck_custom_entry WHERE revision_id=s.source_revision_id AND section='main'
    ) amounts),
    'customNames',(SELECT coalesce(jsonb_object_agg(c.id,c.name),'{}'::jsonb)
      FROM app.deck_custom_entry ce JOIN app.custom_card_revision c ON c.id=ce.custom_card_revision_id
      WHERE ce.revision_id=r.id AND ce.section IN ('main','sideboard')),
    'entries',(SELECT coalesce(jsonb_agg(jsonb_build_object(
      'definitionId',e.definition_id,'printingId',e.printing_id,'section',e.section,'quantity',e.quantity::text)
      ORDER BY e.definition_id,e.printing_id,e.section),'[]'::jsonb)
      FROM app.deck_entry e WHERE e.revision_id=r.id AND e.section IN ('main','sideboard')) ||
      (SELECT coalesce(jsonb_agg(jsonb_build_object(
        'customCardRevisionId',e.custom_card_revision_id,'section',e.section,'quantity',e.quantity::text)
        ORDER BY e.custom_card_revision_id,e.section),'[]'::jsonb)
        FROM app.deck_custom_entry e WHERE e.revision_id=r.id AND e.section IN ('main','sideboard'))
  )
  FROM app.between_game_decision d
  JOIN app.match m ON m.id=d.match_id
  JOIN app.match_seat s ON s.id=d.seat_id AND s.match_id=m.id
  JOIN app.format f ON f.id=m.format_id
  JOIN app.game g ON g.id=d.after_game_id AND g.match_id=m.id
  LEFT JOIN app.game prior ON prior.match_id=m.id AND prior.game_index=g.game_index-1
  LEFT JOIN app.between_game_decision prev ON prev.after_game_id=prior.id AND prev.seat_id=s.id AND prev.state='answered'
  JOIN app.deck_revision r ON r.id=coalesce(prev.selected_deck_revision_id,s.source_revision_id) AND r.sealed_at IS NOT NULL
  JOIN app.deck l ON l.id=r.deck_id AND l.source_kind='account'
  WHERE d.id=p_decision AND s.controller_kind='human' AND s.account_id=app.current_account_id()
    AND (l.account_id=s.account_id OR app.has_sideboard_loan(m,s,r.id) OR (m.mode='open' AND NOT m.competitive AND m.share_host_decks AND l.account_id=m.host_id))
    AND d.state='pending' AND d.decision_kind='sideboard' AND m.state='between_games'
    AND m.current_game_id IS NULL AND m.availability='available'
    AND (d.deadline_at IS NULL OR d.deadline_at>statement_timestamp())
$$;

-- Only the main/side split is supplied. Preserve every other section and
-- custom card identity server-side. The existing qualified reply remains the only
-- authority that can accept the list and advance the match.
CREATE FUNCTION app.prepare_match_sideboard(p_decision uuid,p_expected uuid,p_entries jsonb)
RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  base jsonb; canonical jsonb; fingerprint text; result uuid; library uuid; next_number numeric; main_size int;
BEGIN
  IF p_expected IS NULL OR jsonb_typeof(p_entries) IS DISTINCT FROM 'array'
     OR jsonb_array_length(p_entries) NOT BETWEEN 1 AND 1000 THEN RETURN NULL; END IF;
  PERFORM 1 FROM app.match m
    JOIN app.between_game_decision d ON d.match_id=m.id
    JOIN app.match_seat s ON s.id=d.seat_id AND s.match_id=m.id
    WHERE d.id=p_decision AND s.account_id=app.current_account_id() AND d.state='pending'
    FOR NO KEY UPDATE OF m;
  IF NOT FOUND THEN RETURN NULL; END IF;
  PERFORM 1 FROM app.between_game_decision WHERE id=p_decision FOR NO KEY UPDATE;
  base:=app.read_match_sideboard(p_decision);
  IF base IS NULL OR (base->>'revisionId')::uuid IS DISTINCT FROM p_expected THEN RETURN NULL; END IF;

  IF EXISTS (SELECT FROM jsonb_array_elements(p_entries) e WHERE
    jsonb_typeof(e)<>'object' OR coalesce(e->>'section','') NOT IN ('main','sideboard')
    OR coalesce(e->>'quantity','') !~ '^([1-9][0-9]{0,2}|1000)$'
    OR jsonb_typeof(e->'quantity') IS DISTINCT FROM 'string'
    OR NOT ((e ? 'definitionId' AND e ? 'printingId' AND NOT (e ? 'customCardRevisionId') AND e->>'definitionId' IS NOT NULL)
      OR (e->>'customCardRevisionId' IS NOT NULL AND NOT (e ?| ARRAY['definitionId','printingId'])))
    OR e - ARRAY['definitionId','printingId','customCardRevisionId','section','quantity'] <> '{}'::jsonb)
    THEN RETURN NULL; END IF;
  SELECT jsonb_agg(e ORDER BY e->>'definitionId',e->>'printingId',e->>'customCardRevisionId',e->>'section') INTO canonical
    FROM jsonb_array_elements(p_entries) e;
  SELECT coalesce(sum((e->>'quantity')::int),0) INTO main_size
    FROM jsonb_array_elements(canonical) e WHERE e->>'section'='main';
  IF EXISTS (SELECT FROM jsonb_array_elements(canonical) e
      GROUP BY e->>'definitionId',e->>'printingId',e->>'customCardRevisionId',e->>'section' HAVING count(*)>1)
    OR main_size < (base->>'minimumMain')::int
    OR ((base->>'fixedSize')::boolean AND main_size <> (base->>'minimumMain')::int)
    OR EXISTS (
      SELECT FROM (
        SELECT e->>'definitionId' def,e->>'printingId' printing,e->>'customCardRevisionId' custom,(e->>'quantity')::int qty
        FROM jsonb_array_elements(canonical) e
        UNION ALL
        SELECT e->>'definitionId',e->>'printingId',e->>'customCardRevisionId',-(e->>'quantity')::int
        FROM jsonb_array_elements(base->'entries') e
      ) pool GROUP BY def,printing,custom HAVING sum(qty)<>0
    ) THEN RETURN NULL;
  END IF;
  IF canonical=base->'entries' THEN RETURN p_expected; END IF;
  fingerprint:=app.auth_json_hash(canonical);
  SELECT id INTO result FROM app.deck_revision
    WHERE sideboard_decision_id=p_decision AND sideboard_fingerprint=fingerprint;
  IF FOUND THEN RETURN result; END IF;
  SELECT l.id INTO STRICT library FROM app.deck l JOIN app.deck_revision r ON r.deck_id=l.id
    WHERE r.id=p_expected FOR NO KEY UPDATE OF l;
  SELECT max(revision_number)+1 INTO next_number FROM app.deck_revision WHERE deck_id=library;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at,sideboard_decision_id,sideboard_fingerprint)
    VALUES(library,next_number,clock_timestamp(),p_decision,fingerprint) RETURNING id INTO result;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT result,(e->>'definitionId')::uuid,(e->>'printingId')::uuid,e->>'section',(e->>'quantity')::int
      FROM jsonb_array_elements(canonical) e WHERE e ? 'definitionId'
    UNION ALL
    SELECT result,definition_id,printing_id,section,quantity FROM app.deck_entry
      WHERE revision_id=p_expected AND section NOT IN ('main','sideboard');
  INSERT INTO app.deck_custom_entry(revision_id,custom_card_revision_id,section,quantity)
    SELECT result,(e->>'customCardRevisionId')::uuid,e->>'section',(e->>'quantity')::int
      FROM jsonb_array_elements(canonical) e WHERE e ? 'customCardRevisionId'
    UNION ALL
    SELECT result,custom_card_revision_id,section,quantity FROM app.deck_custom_entry
      WHERE revision_id=p_expected AND section NOT IN ('main','sideboard');
  UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=result;
  RETURN result;
END $$;
REVOKE ALL ON FUNCTION app.read_match_sideboard(uuid),app.prepare_match_sideboard(uuid,uuid,jsonb)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_match_sideboard(uuid),app.prepare_match_sideboard(uuid,uuid,jsonb) TO authenticated;
COMMIT;
