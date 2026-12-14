-- Limited events allow changes from the registered pool unless the event
-- explicitly locks its list. Ranking has no bearing on deck construction.
ALTER TABLE app.event ADD COLUMN continuous_construction boolean NOT NULL DEFAULT true;

-- Used by both the private seat read and the locked save. No caller-supplied
-- participant or deck can confer authority.
CREATE FUNCTION app.limited_edit_minimum(ev app.event, seat app.event_participant)
RETURNS integer LANGUAGE sql STABLE SET search_path='' AS $$
  SELECT CASE WHEN f.key IN ('commander','brawl') OR c.is_commander_cube THEN 60
              ELSE coalesce(c.min_deck_size,40) END
  FROM app.deck_revision r JOIN app.deck d ON d.id=r.deck_id
  JOIN app.format f ON f.id=d.format_id
  LEFT JOIN app.cube_revision cr ON cr.id=ev.cube_revision_id
  LEFT JOIN app.cube c ON c.id=cr.cube_id
  WHERE r.id=seat.deck_revision_id AND r.sealed_at IS NOT NULL
    AND seat.event_id=ev.id AND seat.account_id=app.current_account_id()
    AND seat.controller_kind='human' AND NOT seat.dropped
    AND (d.account_id=seat.account_id OR (d.source_kind='system_pool'
      AND d.system_pool_ref='ai-limited:'||ev.id::text||':'||seat.id::text))
    AND ev.card_source IN ('booster_draft','sealed_deck','prerelease_sealed','cube_draft','cube_sealed')
    AND ev.continuous_construction
    AND ev.state='running' AND ev.current_round BETWEEN 1 AND ev.total_rounds-1
    AND ev.tournament_structure<>'single_match'
    AND (EXISTS (
      SELECT FROM app.event_pairing p WHERE p.event_id=ev.id AND p.round_number=ev.current_round
        AND seat.id IN (p.participant_a_id,p.participant_b_id) AND p.state='completed'
        AND (ev.tournament_structure<>'single_elimination' OR p.is_bye OR p.winner_participant_id=seat.id)
    ) OR EXISTS (
      SELECT FROM app.event_pod_seat p WHERE p.event_id=ev.id AND p.round_number=ev.current_round
        AND p.participant_id=seat.id AND p.state='completed' AND NOT p.is_final_pod
    ))
    AND EXISTS (SELECT FROM app.event_card_pool cp WHERE cp.participant_id=seat.id AND cp.event_id=ev.id)
    AND NOT EXISTS (SELECT FROM app.deck_custom_entry WHERE revision_id=r.id)
    AND NOT EXISTS (SELECT FROM app.deck_entry WHERE revision_id=r.id AND section NOT IN ('main','sideboard'))
    -- Only edit registrations whose full non-basic pool is accounted for.
    AND NOT EXISTS (
      SELECT FROM (
        SELECT cp.card_definition_id def,cp.printing_id printing,cp.quantity qty
          FROM app.event_card_pool cp WHERE cp.participant_id=seat.id AND cp.event_id=ev.id
        UNION ALL
        SELECT de.definition_id,de.printing_id,-de.quantity FROM app.deck_entry de
          WHERE de.revision_id=r.id AND de.section IN ('main','sideboard')
      ) items LEFT JOIN app.card_definition cd ON cd.id=items.def
      WHERE cd.id IS NULL OR cd.name NOT IN ('Plains','Island','Swamp','Mountain','Forest')
      GROUP BY items.def,items.printing HAVING sum(items.qty)<>0
    )
$$;

-- Event-only system decks are not library decks. Read only the authenticated
-- player's registered list, including its sideboard, in the authorized event.
CREATE FUNCTION app.tournament_limited_deck(ev app.event) RETURNS jsonb
LANGUAGE sql STABLE SET search_path='' AS $$
  SELECT jsonb_build_object(
    'name',d.name,'revisionId',r.id,'round',ev.current_round,
    'editMinimum',app.limited_edit_minimum(ev,ep),
    'cards',(SELECT coalesce(jsonb_agg(jsonb_build_object(
      'id',de.id,'section',de.section,'quantity',de.quantity,
      'definition',jsonb_build_object('name',cd.name,'mana_cost',cd.mana_cost,
        'mana_value',cd.mana_value,'colors',cd.colors,'type_line',cd.type_line),
      'printing',jsonb_build_object('external_printing_ref',p.external_printing_ref,
        'rarity',p.rarity,'image_ref',p.image_ref)) ORDER BY de.section,de.id),'[]')
      FROM app.deck_entry de JOIN app.card_definition cd ON cd.id=de.definition_id
      LEFT JOIN app.printing p ON p.id=de.printing_id
      WHERE de.revision_id=r.id AND de.section IN ('main','sideboard','commander'))
  )
  FROM app.event_participant ep JOIN app.deck_revision r ON r.id=ep.deck_revision_id
  JOIN app.deck d ON d.id=r.deck_id
  WHERE ep.event_id=ev.id AND ep.account_id=app.current_account_id() AND ep.controller_kind='human'
    AND r.sealed_at IS NOT NULL AND (d.account_id=ep.account_id OR
      (d.source_kind='system_pool' AND d.system_pool_ref='ai-limited:'||ev.id::text||':'||ep.id::text))
  ORDER BY ep.dropped,ep.seat_index LIMIT 1
$$;
REVOKE ALL ON FUNCTION app.tournament_limited_deck(app.event),
  app.limited_edit_minimum(app.event,app.event_participant)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

DO $migration$
DECLARE src text:=pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
BEGIN
  src:=replace(src,$a$'hostUsername', (SELECT$a$,
    $a$'limitedDeck', CASE WHEN ev.state IN ('running','completed') AND ev.card_source<>'constructed'
      THEN app.tournament_limited_deck(ev) END,
      'hostUsername', (SELECT$a$);
  IF strpos(src,'app.tournament_limited_deck')=0 THEN RAISE EXCEPTION 'Unexpected participant view'; END IF;
  EXECUTE src;
END $migration$;

CREATE FUNCTION app.submit_tournament_deck(p_event_id uuid,p_round integer,p_expected uuid,
  p_main uuid[],p_basics jsonb,p_side_basics jsonb)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE
  ev app.event;
  seat app.event_participant;
  minimum integer;
  library uuid;
  revision uuid;
  next_number integer;
  entries jsonb;
BEGIN
  -- Serialize with round advancement. A late save must never apply to a later round.
  SELECT * INTO ev FROM app.event WHERE id=p_event_id AND state='running' AND current_round=p_round
    AND EXISTS (SELECT FROM app.event_participant WHERE event_id=p_event_id
      AND account_id=app.current_account_id() AND deck_revision_id=p_expected AND NOT dropped)
    FOR UPDATE;
  IF FOUND THEN
    SELECT * INTO seat FROM app.event_participant WHERE event_id=p_event_id
      AND account_id=app.current_account_id() AND deck_revision_id=p_expected AND NOT dropped FOR UPDATE;
    minimum:=app.limited_edit_minimum(ev,seat);
  END IF;
  IF minimum IS NULL THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','edit window closed'));
  END IF;
  IF p_main IS NULL OR cardinality(p_main)>256 OR jsonb_typeof(p_basics) IS DISTINCT FROM 'object'
     OR jsonb_typeof(p_side_basics) IS DISTINCT FROM 'object' THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','invalid selection'));
  END IF;
  IF EXISTS (SELECT FROM (SELECT * FROM jsonb_each_text(p_basics) UNION ALL
          SELECT * FROM jsonb_each_text(p_side_basics)) b
      WHERE key NOT IN ('Plains','Island','Swamp','Mountain','Forest') OR value IS NULL OR value !~ '^[0-9]{1,2}$')
    OR EXISTS (SELECT FROM unnest(p_main) id_in(id)
      LEFT JOIN app.deck_entry de ON de.id=id_in.id AND de.revision_id=p_expected AND de.section IN ('main','sideboard')
      LEFT JOIN app.card_definition cd ON cd.id=de.definition_id
      GROUP BY id_in.id,de.quantity,cd.name
      HAVING cd.name IS NULL OR cd.name IN ('Plains','Island','Swamp','Mountain','Forest') OR count(*)>de.quantity) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','card unavailable'));
  END IF;

  -- Move existing copies only. All remaining copies stay in the sideboard.
  WITH picked AS (SELECT id,count(*) qty FROM unnest(p_main) id GROUP BY id),
  pool AS (
    SELECT de.definition_id,de.printing_id,de.quantity,coalesce(picked.qty,0) chosen
    FROM app.deck_entry de JOIN app.card_definition cd ON cd.id=de.definition_id
    LEFT JOIN picked ON picked.id=de.id
    WHERE de.revision_id=p_expected AND de.section IN ('main','sideboard')
      AND cd.name NOT IN ('Plains','Island','Swamp','Mountain','Forest')
  ), parts AS (
    SELECT definition_id,printing_id,'main' section,chosen qty FROM pool
    UNION ALL SELECT definition_id,printing_id,'sideboard',quantity-chosen FROM pool
    UNION ALL
    SELECT land.definition_id,land.id,b.section,kv.value::int
    FROM (VALUES ('main',p_basics),('sideboard',p_side_basics)) b(section,counts)
    CROSS JOIN LATERAL jsonb_each_text(b.counts) kv
    JOIN LATERAL (
      SELECT p.definition_id,p.id FROM app.card_definition cd JOIN app.printing p ON p.definition_id=cd.id
      WHERE cd.name=kv.key ORDER BY NOT EXISTS(SELECT FROM app.deck_entry de
        WHERE de.revision_id=p_expected AND de.printing_id=p.id),p.id LIMIT 1
    ) land ON true
  ), grouped AS (
    SELECT definition_id,printing_id,section,sum(qty)::int quantity FROM parts
    WHERE qty>0 GROUP BY definition_id,printing_id,section
  ) SELECT coalesce(jsonb_agg(grouped),'[]') INTO entries FROM grouped;
  IF (SELECT coalesce(sum((x->>'quantity')::int),0) FROM jsonb_array_elements(entries) x
      WHERE x->>'section'='main') < minimum THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','main deck too small'));
  END IF;
  SELECT d.id INTO STRICT library FROM app.deck d JOIN app.deck_revision r ON d.id=r.deck_id
    WHERE r.id=p_expected FOR NO KEY UPDATE OF d;
  SELECT max(revision_number)+1 INTO next_number FROM app.deck_revision WHERE deck_id=library;
  INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
    VALUES(library,next_number,clock_timestamp()) RETURNING id INTO revision;
  INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision,x.definition_id,x.printing_id,x.section,x.quantity
      FROM jsonb_populate_recordset(NULL::app.deck_entry,entries) x;
  UPDATE app.deck_revision SET sealed_at=clock_timestamp() WHERE id=revision;
  -- The next pairing reads this pointer. Leave the library and past matches intact.
  UPDATE app.event_participant SET deck_revision_id=revision WHERE id=seat.id;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('deckRevisionId',revision));
END $$;
REVOKE ALL ON FUNCTION app.submit_tournament_deck(uuid,integer,uuid,uuid[],jsonb,jsonb)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.submit_tournament_deck(uuid,integer,uuid,uuid[],jsonb,jsonb) TO authenticated;
