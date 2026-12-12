-- A Commander release can remain pinned while the daily catalogue advances.
-- Pool membership is not proof of legality for a different revision. Qualify
-- each candidate against the requested rules in the one shared selector.
BEGIN;

DO $selector$
DECLARE
  src text := replace(pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure), chr(13), '');
  marker text := 'AND pool.legality_revision_id = resolved_legality';
BEGIN
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown AI pool selector'; END IF;
  EXECUTE replace(src, marker, $rules$
    AND CASE WHEN fmt_key = 'commander' AND req_legality IS NOT NULL THEN
      EXISTS (SELECT FROM app.deck_entry de WHERE de.revision_id = r.id AND de.section = 'commander')
      AND NOT EXISTS (
        SELECT 1
        FROM app.deck_entry de
        LEFT JOIN app.card_legality cl
          ON cl.definition_id = de.definition_id
          AND cl.format_id = fmt_id AND cl.legality_revision_id = resolved_legality
        WHERE de.revision_id = r.id
        GROUP BY de.definition_id, cl.status
        HAVING bool_or(de.printing_id IS NULL)
          OR coalesce(cl.status, 'not_legal') NOT IN ('legal','restricted')
          OR (cl.status = 'restricted' AND
              (sum(de.quantity) > 1 OR bool_or(de.section <> 'commander')))
      )
    ELSE pool.legality_revision_id = resolved_legality END
  $rules$);
END $selector$;

-- Validate under the existing event lock, before charging the host or
-- creating a seat. A loan is always optional. Never borrow a private deck.
DO $seat$
DECLARE
  src text := pg_get_functiondef('app.add_event_ai_bot_seat(uuid,text,text,uuid,integer)'::regprocedure);
  marker text := '-- Host covers bot';
BEGIN
  IF position(marker IN src) = 0 THEN RAISE EXCEPTION 'Unknown bot seat writer'; END IF;
  EXECUTE replace(src, marker, $check$
  IF app.lobby_deck_checks_apply(ev) AND NOT app.lobby_bot_ready(ev, NULL) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object(
      'botDeck','No eligible bot deck is available for this table.'));
  END IF;
  $check$ || marker);
END $seat$;

-- Choose independently from the participant's authorized loans. A deck in
-- another seat or a shared commander must not change the odds. Leave existing
-- bindings and selected revisions intact on a resumed launch.
DO $loans$
DECLARE
  src text := replace(pg_get_functiondef('app.provision_event_backing_room(uuid,uuid,uuid,uuid)'::regprocedure), chr(13), '');
  first_order integer;
  last_order integer;
BEGIN
  first_order := position(E'      ORDER BY\n        EXISTS (' IN src);
  last_order := position(E'        random()\n      LIMIT 1;' IN src);
  IF first_order = 0 OR last_order <= first_order OR
     position('loan.deck_revision_id' IN substring(src FROM first_order FOR last_order-first_order)) = 0
    THEN RAISE EXCEPTION 'Unknown event loan ordering'; END IF;
  EXECUTE left(src, first_order - 1) || $draw$
      ORDER BY random()
      LIMIT 1;
      IF selected IS NULL AND EXISTS (
        SELECT FROM app.event_participant p
        JOIN app.event_lent_deck l ON l.event_id = p.event_id AND l.participant_id = p.id
        WHERE p.event_id = ev.id AND p.seat_index = bot.seat_index AND NOT p.dropped
      ) THEN
        RETURN jsonb_build_object('status','fail','data',jsonb_build_object('botDeck','invalid loan'));
      END IF;$draw$ || substring(src FROM last_order + length(E'        random()\n      LIMIT 1;'));
END $loans$;
COMMIT;
