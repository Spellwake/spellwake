-- Random Limited is scheduled only. The calendar contains a sentinel until
-- the lobby closes. An explicit pack mix at a player table is unrelated.
ALTER TABLE app.collection_wildcard_pool
  DROP CONSTRAINT collection_wildcard_pool_set_code_mode_check,
  DROP CONSTRAINT collection_wildcard_pool_event_kind_check,
  ADD CHECK (set_code_mode IN ('none','chaos','mystery','current_play','flashback_draft','historical','weird')),
  ADD CHECK (event_kind IN ('weekly_swiss','spotlight_flashback_draft','friday_night_draft',
    'weekend_major_swiss','commander_bracket_showcase','sealed_challenge',
    'quarterly_prerelease_two_headed_giant','quarterly_prerelease_sealed'));

UPDATE app.collection_wildcard_pool SET enabled = false WHERE pool_key = 'wildcard-chaos-sealed';
UPDATE app.collection_wildcard_pool SET title = 'Chaos Phantom Draft',
  required_product_kind = NULL, required_product_qty = 0, trophy_title = 'Chaos Phantom Draft Champion'
WHERE pool_key = 'wildcard-chaos-draft';
INSERT INTO app.collection_wildcard_pool
  (pool_key,event_kind,title,format_key,set_code_mode,entry_coins,burn_coins,
   house_bonus_coins,house_bonus_max_players,required_product_kind,required_product_qty,
   min_players,max_players,trophy_title,enabled)
VALUES
  ('wildcard-mystery-draft','spotlight_flashback_draft','Mystery Phantom Draft','draft','mystery',
   600,0,200,64,NULL,0,6,64,'Mystery Phantom Draft Champion',true),
  ('wildcard-mystery-prerelease','quarterly_prerelease_sealed','Mystery Phantom Prerelease','sealed','mystery',
   600,0,250,64,NULL,0,4,64,'Mystery Phantom Prerelease Champion',true);
ALTER TABLE app.collection_wildcard_pool ADD CHECK (set_code_mode NOT IN ('chaos','mystery')
  OR (required_product_kind IS NULL AND required_product_qty = 0 OR NOT enabled));

-- Keep the existing DST-aware wildcard rotation. Free Open Play flights
-- share the same window but are listed in Open Play tables only.
ALTER TABLE app.collection_scheduled_occurrence ADD COLUMN play_mode text NOT NULL DEFAULT 'collection'
  CHECK (play_mode IN ('open','collection')),
  ADD CHECK (play_mode <> 'open' OR (entry_coins = 0 AND burn_coins = 0 AND house_bonus_coins = 0
    AND required_product_qty = 0 AND required_product_kind IS NULL AND set_code IN ('MYSTERY','CHAOS')));

CREATE FUNCTION app.mirror_open_phantom_flight() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  INSERT INTO app.collection_scheduled_occurrence
    (idempotency_key,play_mode,event_kind,title,format_key,set_code,starts_at,flight_label,
     entry_coins,burn_coins,house_bonus_coins,house_bonus_max_players,required_product_qty,
     min_players,max_players,trophy_title)
  VALUES ('open:'||NEW.idempotency_key,'open',NEW.event_kind,NEW.title,NEW.format_key,
     NEW.set_code,NEW.starts_at,NEW.flight_label,0,0,0,0,0,NEW.min_players,NEW.max_players,NEW.trophy_title)
  ON CONFLICT (idempotency_key) DO NOTHING;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.mirror_open_phantom_flight() FROM PUBLIC,anon,authenticated;
CREATE TRIGGER mirror_open_phantom AFTER INSERT OR UPDATE OF set_code ON app.collection_scheduled_occurrence
FOR EACH ROW WHEN (NEW.play_mode = 'collection' AND NEW.state = 'scheduled' AND
  NEW.set_code IN ('MYSTERY','CHAOS') AND NEW.required_product_qty = 0)
EXECUTE FUNCTION app.mirror_open_phantom_flight();

-- Amend unpublished inventory requirements only. Never change an active
-- lobby, existing hold or past result.
UPDATE app.collection_scheduled_occurrence o
SET idempotency_key = replace(o.idempotency_key,'wildcard-chaos-sealed','wildcard-mystery-prerelease'),
    title = w.title, event_kind = w.event_kind, trophy_title = w.trophy_title,
    set_code = upper(w.set_code_mode), required_product_kind = NULL, required_product_qty = 0
FROM app.collection_wildcard_pool w
WHERE o.state = 'scheduled' AND o.unified_event_id IS NULL AND o.limited_event_id IS NULL
  AND o.starts_at > clock_timestamp() AND o.set_code = 'CHAOS'
  AND w.pool_key = replace(split_part(o.idempotency_key,':',2),'wildcard-chaos-sealed','wildcard-mystery-prerelease')
  AND w.pool_key IN ('wildcard-chaos-draft','wildcard-mystery-prerelease');

-- Preserve the existing scheduler's locking, backfill and accounting paths.
DO $migration$
DECLARE
  src text;
BEGIN
  src := pg_get_functiondef('app.pick_weekly_limited_set(text,integer,date,text,text[])'::regprocedure);
  src := replace(src, $a$IF p_pool_mode = 'chaos' THEN$a$,
    $a$IF p_pool_mode = 'mystery' THEN RETURN 'MYSTERY';
  ELSIF p_pool_mode = 'chaos' THEN$a$);
  IF strpos(src,'RETURN ''MYSTERY''') = 0 THEN RAISE EXCEPTION 'Unexpected set picker'; END IF;
  EXECUTE src;
  -- A pool change must not add a second wildcard to a previously published day.
  src := pg_get_functiondef('app.materialize_collection_calendar_horizon(integer)'::regprocedure);
  src := replace(src,'IF wc_day_pos IS NOT NULL THEN',$a$IF wc_day_pos IS NOT NULL AND NOT EXISTS (
      SELECT FROM app.collection_scheduled_occurrence o
      WHERE o.idempotency_key LIKE 'wildcard:%:' || to_char(target_date,'YYYY-MM-DD')
    ) THEN$a$);
  IF strpos(src,'wildcard:%:') = 0 THEN RAISE EXCEPTION 'Unexpected weekly scheduler'; END IF;
  EXECUTE src;
  src := pg_get_functiondef('app.read_collection_event_calendar(timestamptz,timestamptz)'::regprocedure);
  src := replace(src,$a$THEN 'Chaos Mix'$a$,$a$THEN 'Chaos Mix'
      WHEN o.set_code = 'MYSTERY' THEN 'Set revealed at start'$a$);
  src := replace(src,'WHERE o.starts_at >= window_from', 'WHERE o.play_mode = ''collection'' AND o.starts_at >= window_from');
  IF strpos(src,'Set revealed at start') = 0 OR strpos(src,'o.play_mode') = 0 THEN RAISE EXCEPTION 'Unexpected calendar'; END IF;
  EXECUTE src;
  src := pg_get_functiondef('app.sweep_collection_event_lifecycle(integer)'::regprocedure);
  src := regexp_replace(src,$a$lim_econ,[[:space:]]+'collection',$a$,
    $a$CASE WHEN occ.play_mode = 'open' THEN 'open_free' ELSE lim_econ END, occ.play_mode,$a$);
  src := replace(src,$a$'collection', 'open', left(occ.title, 160)$a$,$a$occ.play_mode, 'open', left(occ.title, 160)$a$);
  src := replace(src,$a$CASE WHEN lim_pack_count > 0 THEN 'keeper' ELSE 'system_phantom' END$a$,
    $a$CASE WHEN occ.play_mode = 'open' THEN 'open_free' WHEN lim_pack_count > 0 THEN 'keeper' ELSE 'system_phantom' END$a$);
  src := replace(src,'false, lim_2hg, true,', 'false, lim_2hg, occ.play_mode = ''collection'',');
  IF strpos(src,'THEN ''open_free'' ELSE lim_econ') = 0 OR strpos(src,'lim_2hg, occ.play_mode') = 0
    OR strpos(src,'occ.play_mode, ''open''') = 0 OR strpos(src,'THEN ''open_free'' WHEN') = 0
    THEN RAISE EXCEPTION 'Unexpected scheduled lifecycle'; END IF;
  EXECUTE src;
END $migration$;

-- Resolve once under the event row lock after seats/pods are final. Deal into
-- event-only tables. No pack purchase, real inventory or supply operation.
ALTER TABLE app.event_draft_pack ADD COLUMN phantom_product_id uuid REFERENCES app.sealed_product(id);
ALTER TABLE app.event ADD COLUMN phantom_product_id uuid REFERENCES app.sealed_product(id);

-- A product line alone can also match a one-card topper, a promo or
-- a value booster. Resolve playable packs by the actual collation key.
CREATE FUNCTION app.phantom_kit_boosters(kit app.sealed_product) RETURNS uuid[]
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE
  packs uuid[];
  regular uuid;
  seeded uuid;
BEGIN
  IF kit.authored_contents_json IS NOT NULL THEN
    SELECT array_agg(child.id ORDER BY g.ord,copy) INTO packs
    FROM jsonb_array_elements(kit.authored_contents_json->'sealedGrants') WITH ORDINALITY g(line,ord)
    CROSS JOIN LATERAL generate_series(1,greatest(1,(g.line->>'quantity')::integer)) copy
    LEFT JOIN app.sealed_product child ON child.sku_key=g.line->>'skuKey'
      AND child.active AND NOT child.is_container
      AND jsonb_array_length(child.booster_config_json->'variants') > 0
      AND EXISTS (SELECT FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id=child.id);
    IF array_position(packs,NULL) IS NOT NULL THEN RETURN NULL; END IF;
    RETURN packs;
  END IF;

  SELECT sp.id INTO regular FROM app.sealed_product sp
  WHERE sp.set_id=kit.set_id AND sp.active AND NOT sp.is_container
    AND sp.product_line IN ('play_booster','draft_booster') AND sp.card_count BETWEEN 14 AND 20
    AND sp.booster_config_json->>'boosterKey' IN ('play','draft','default')
    AND jsonb_array_length(sp.booster_config_json->'variants') > 0
    AND EXISTS (SELECT FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id=sp.id)
  ORDER BY sp.product_line='play_booster' DESC,sp.sku_key LIMIT 1;
  IF regular IS NULL THEN RETURN NULL; END IF;
  packs := array_fill(regular,ARRAY[kit.pack_count]);
  -- Named kits may have one faction-specific booster in place of a regular pack.
  SELECT sp.id INTO seeded FROM app.sealed_product sp
  WHERE sp.set_id=kit.set_id AND sp.active AND NOT sp.is_container
    AND sp.booster_config_json->>'boosterKey' LIKE 'prerelease-%'
    AND right(kit.sku_key,length(sp.booster_config_json->>'boosterKey')-length('prerelease'))
        = substr(sp.booster_config_json->>'boosterKey',length('prerelease')+1)
    AND jsonb_array_length(sp.booster_config_json->'variants') > 0
    AND EXISTS (SELECT FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id=sp.id)
  ORDER BY sp.sku_key LIMIT 1;
  IF seeded IS NOT NULL THEN packs[1] := seeded; END IF;
  RETURN packs;
END $$;
REVOKE ALL ON FUNCTION app.phantom_kit_boosters(app.sealed_product) FROM PUBLIC,anon,authenticated;

-- Individual kits only. The catalog also files multipacks, blisters and
-- three-booster draft packs under prerelease_pack. Give each kit one ticket,
-- including every named guild, color or faction variant.
CREATE FUNCTION app.phantom_prerelease_kits() RETURNS SETOF app.sealed_product
LANGUAGE sql STABLE SET search_path = '' AS $$
  SELECT kit.* FROM app.sealed_product kit JOIN app.card_set cs ON cs.id=kit.set_id
  WHERE kit.active AND kit.is_container AND kit.product_line='prerelease_pack'
    AND kit.title ILIKE '%prerelease%' AND kit.title NOT ILIKE '%set of %'
    AND kit.pack_count > 0 AND cs.released_at <= current_date
    AND cardinality(app.phantom_kit_boosters(kit)) > 0
$$;
REVOKE ALL ON FUNCTION app.phantom_prerelease_kits() FROM PUBLIC,anon,authenticated;

CREATE FUNCTION app.deal_scheduled_phantom() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  mode_code text;
  products uuid[];
  product uuid;
  seat record;
  is_draft boolean := NEW.card_source = 'booster_draft';
  pack_id uuid;
  drawn jsonb;
  kit app.sealed_product;
  extra_cards jsonb;
  promo jsonb;
  seat_no integer := 0;
  n integer;
  inserted integer;
BEGIN
  SELECT o.set_code INTO mode_code FROM app.collection_scheduled_occurrence o
  WHERE o.unified_event_id = NEW.id AND o.idempotency_key = NEW.schedule_occurrence_key
    AND o.set_code IN ('CHAOS','MYSTERY') AND o.required_product_qty = 0;
  IF NOT FOUND THEN RETURN NEW; END IF;
  IF NEW.required_product_qty <> 0
     OR NEW.required_sealed_product_id IS NOT NULL OR (NOT is_draft AND NEW.card_source <> 'prerelease_sealed')
     OR (mode_code = 'CHAOS' AND NOT is_draft) THEN
    RAISE EXCEPTION 'Invalid scheduled phantom configuration';
  END IF;

  IF is_draft THEN
    -- Equal odds per released draft set, regardless of how many SKUs it has.
    SELECT array_agg(id ORDER BY random()) INTO products FROM (
      SELECT DISTINCT ON (cs.id) sp.id
      FROM app.sealed_product sp JOIN app.card_set cs ON cs.id = sp.set_id
      WHERE sp.active AND NOT sp.is_container AND sp.product_line IN ('play_booster','draft_booster')
        AND sp.card_count BETWEEN 14 AND 16 AND cs.released_at <= current_date
        AND sp.booster_config_json->>'boosterKey' IN ('play','draft','default')
        AND jsonb_array_length(sp.booster_config_json->'variants') > 0
        AND EXISTS (SELECT FROM app.sealed_product_sheet sh WHERE sh.sealed_product_id=sp.id)
      ORDER BY cs.id, sp.sku_key
    ) eligible;
    IF mode_code = 'MYSTERY' THEN
      NEW.phantom_product_id := products[1];
      SELECT upper(set_code) INTO NEW.pack_mix_label FROM app.sealed_product WHERE id = products[1];
    ELSE
      NEW.pack_mix_label := 'Chaos Mix';
    END IF;
  ELSE
    SELECT * INTO STRICT kit FROM app.phantom_prerelease_kits() ORDER BY random() LIMIT 1;
    NEW.phantom_product_id := kit.id;
    NEW.pack_mix_label := kit.title;
    -- Follow the store's authored kit contents or its standard child + promo
    -- recipe. Only the product choice is shared. Never grant inventory.
    products := app.phantom_kit_boosters(kit);
  END IF;
  IF coalesce(cardinality(products),0) < (CASE WHEN mode_code = 'CHAOS' THEN 3 ELSE 1 END) THEN
    RAISE EXCEPTION 'Missing collated phantom boosters';
  END IF;
  FOR seat IN SELECT id,seat_index,pod_index FROM app.event_participant
              WHERE event_id = NEW.id AND NOT dropped ORDER BY pod_index,seat_index LOOP
    IF NOT is_draft THEN
      extra_cards := coalesce(kit.authored_contents_json->'fixedCards','[]'::jsonb);
      IF kit.authored_contents_json IS NULL AND kit.card_count > 0 THEN
        promo := app.roll_prerelease_promo_v1(kit.set_id,upper(kit.set_code),app.new_pack_seed_v1());
        IF promo IS NOT NULL THEN extra_cards := jsonb_build_array(promo); END IF;
      END IF;
      INSERT INTO app.event_card_pool(event_id,participant_id,card_definition_id,printing_id,quantity,source_kind)
      SELECT NEW.id,seat.id,p.definition_id,p.id,greatest(1,(item->>'quantity')::integer),'sealed'
      FROM jsonb_array_elements(extra_cards) item JOIN app.printing p ON p.id=(item->>'printingId')::uuid;
      GET DIAGNOSTICS inserted = ROW_COUNT;
      IF inserted <> jsonb_array_length(extra_cards) THEN RAISE EXCEPTION 'Incomplete phantom kit'; END IF;
    END IF;
    FOR n IN 1..(CASE WHEN is_draft THEN 3 ELSE cardinality(products) END) LOOP
      product := products[CASE WHEN NOT is_draft THEN n WHEN mode_code = 'CHAOS'
        THEN 1 + mod(seat_no*3 + n-1,cardinality(products)) ELSE 1 END];
      drawn := app.draw_sealed_product_v1(product,app.new_pack_seed_v1())->'contents';
      IF is_draft THEN
        INSERT INTO app.event_draft_pack(event_id,pod_index,pack_number,origin_seat_index,
          holder_participant_id,awaiting_pick,phantom_product_id)
        VALUES (NEW.id,seat.pod_index,n,seat.seat_index,seat.id,n=1,product) RETURNING id INTO pack_id;
        INSERT INTO app.event_draft_item(pack_id,slot_index,card_definition_id,printing_id)
        SELECT pack_id,row_number() OVER (ORDER BY c.ord,copy)-1,p.definition_id,p.id
        FROM jsonb_array_elements(drawn) WITH ORDINALITY c(item,ord)
        CROSS JOIN LATERAL generate_series(1,(item->>'quantity')::integer) copy
        JOIN app.printing p ON p.id=(item->>'printingId')::uuid;
      ELSE
        INSERT INTO app.event_card_pool(event_id,participant_id,card_definition_id,printing_id,quantity,source_kind)
        SELECT NEW.id,seat.id,p.definition_id,p.id,(item->>'quantity')::integer,'sealed'
        FROM jsonb_array_elements(drawn) item JOIN app.printing p ON p.id=(item->>'printingId')::uuid;
      END IF;
      GET DIAGNOSTICS inserted = ROW_COUNT;
      IF inserted = 0 OR inserted IS DISTINCT FROM
        (SELECT sum(CASE WHEN is_draft THEN (item->>'quantity')::integer ELSE 1 END)
         FROM jsonb_array_elements(drawn) item) THEN
        RAISE EXCEPTION 'Incomplete phantom booster';
      END IF;
    END LOOP;
    seat_no := seat_no+1;
  END LOOP;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.deal_scheduled_phantom() FROM PUBLIC,anon,authenticated;
-- Alphabetical ordering runs event_assign_pods_on_start first.
CREATE TRIGGER event_deal_scheduled_phantom BEFORE UPDATE OF state ON app.event
FOR EACH ROW WHEN (OLD.state='lobby' AND NEW.state IN ('drafting','deckbuilding')
  AND NEW.origin='system_scheduled' AND NEW.limited_ownership IN ('system_phantom','open_free'))
EXECUTE FUNCTION app.deal_scheduled_phantom();


-- Reuse the existing pick/pass and pool-validated deck writers. Their direct
-- grants remain service-only. Browser callers go through the seat check below.
DO $migration$
DECLARE
  proc regprocedure;
  src text;
BEGIN
  FOREACH proc IN ARRAY ARRAY[
    'app.submit_native_ai_draft_pick(uuid,uuid,uuid[],uuid)'::regprocedure,
    'app.submit_native_ai_limited_deck(uuid,uuid,jsonb,jsonb,jsonb)'::regprocedure
  ] LOOP
    src := pg_get_functiondef(proc);
    src := replace(src,$a$AND controller_kind = 'ai' AND NOT dropped$a$,
      $a$AND (controller_kind = 'ai' OR (controller_kind = 'human' AND account_id = app.current_account_id()
        AND v_event.origin = 'system_scheduled' AND v_event.limited_ownership IN ('open_free','system_phantom')))
        AND NOT dropped$a$);
    IF strpos(src,'v_event.limited_ownership') = 0 THEN RAISE EXCEPTION 'Unexpected seat guard'; END IF;
    IF strpos(src,'v_pod_pack') > 0 THEN
      src := replace(src,'    ELSIF NOT EXISTS (',
        $a$    ELSIF v_pack.phantom_product_id IS NOT NULL AND v_pack.pack_number < 3 THEN
      UPDATE app.event_draft_pack SET awaiting_pick = true
      WHERE event_id = p_event_id AND pod_index = v_pack.pod_index AND pack_number = v_pack.pack_number+1;
    ELSIF NOT EXISTS ($a$);
      IF strpos(src,'v_pack.phantom_product_id') = 0 THEN RAISE EXCEPTION 'Unexpected draft rotation'; END IF;
    ELSE
      src := replace(src,$a$'AI Limited Deck'$a$,$a$CASE WHEN v_part.controller_kind='ai' THEN 'AI Limited Deck' ELSE 'Phantom Limited Deck' END$a$);
    END IF;
    EXECUTE src;
  END LOOP;
END $migration$;

CREATE FUNCTION app.phantom_seat_view(p_event_id uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SET search_path = '' AS $$
DECLARE
  seat uuid;
  active_pack app.event_draft_pack;
  cards jsonb;
  pool jsonb;
  label text;
BEGIN
  SELECT ep.id,e.pack_mix_label INTO seat,label
  FROM app.event_participant ep JOIN app.event e ON e.id=ep.event_id
  JOIN app.collection_scheduled_occurrence o ON o.unified_event_id=e.id
  WHERE ep.event_id=p_event_id AND ep.account_id=app.current_account_id() AND NOT ep.dropped
    AND e.origin='system_scheduled' AND e.state IN ('drafting','deckbuilding')
    AND o.set_code IN ('CHAOS','MYSTERY') AND e.limited_ownership IN ('system_phantom','open_free');
  IF NOT FOUND THEN RETURN NULL; END IF;
  SELECT * INTO active_pack FROM app.event_draft_pack WHERE event_id=p_event_id
    AND holder_participant_id=seat AND awaiting_pick ORDER BY pack_number LIMIT 1;
  WITH visible AS (
    SELECT di.id,di.printing_id,di.slot_index AS position,1 AS qty,true AS in_pack
    FROM app.event_draft_item di WHERE di.pack_id=active_pack.id AND di.picked_by_participant_id IS NULL AND NOT di.was_burned
    UNION ALL
    SELECT cp.id,cp.printing_id,0,cp.quantity,false FROM app.event_card_pool cp
    WHERE cp.event_id=p_event_id AND cp.participant_id=seat
  ), details AS (
    SELECT v.*,jsonb_build_object(
      'id',v.id,'quantity',qty,'name',cd.name,'manaCost',coalesce(cd.mana_cost,''),
      'manaValue',coalesce(cd.mana_value,0),'colors',coalesce(to_jsonb(cd.colors),'[]'::jsonb),
      'typeLine',coalesce(cd.type_line,''),'rarity',p.rarity,'faceUrl',p.image_ref
    ) AS info
    FROM visible v JOIN app.printing p ON p.id=v.printing_id JOIN app.card_definition cd ON cd.id=p.definition_id
  )
  SELECT jsonb_agg(info ORDER BY position) FILTER(WHERE in_pack),
    jsonb_agg(info ORDER BY id) FILTER(WHERE NOT in_pack) INTO cards,pool FROM details;
  RETURN jsonb_build_object('packId',active_pack.id,'packNumber',active_pack.pack_number,
    'pickNumber',active_pack.pick_step,'pack',coalesce(cards,'[]'),'pool',coalesce(pool,'[]'),'label',label);
END $$;
REVOKE ALL ON FUNCTION app.phantom_seat_view(uuid) FROM PUBLIC,anon,authenticated;

DO $migration$
DECLARE
  src text := pg_get_functiondef('app.read_event_participant_handles(uuid)'::regprocedure);
BEGIN
  src := replace(src,$a$'hostUsername', (SELECT$a$,
    $a$'phantom', CASE WHEN ev.state IN ('drafting','deckbuilding') AND ev.origin='system_scheduled'
        THEN app.phantom_seat_view(ev.id) END,
      'hostUsername', (SELECT$a$);
  IF strpos(src,'app.phantom_seat_view')=0 THEN RAISE EXCEPTION 'Unexpected participant view'; END IF;
  EXECUTE src;
END $migration$;

CREATE FUNCTION app.submit_phantom_action(p_event_id uuid,p_item_ids uuid[],p_basics jsonb DEFAULT NULL)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  seat uuid;
  phase text;
  main jsonb;
  side jsonb;
  available integer;
BEGIN
  SELECT ep.id,e.state INTO seat,phase
  FROM app.event e JOIN app.event_participant ep ON ep.event_id=e.id
  JOIN app.collection_scheduled_occurrence o ON o.unified_event_id=e.id
  WHERE e.id=p_event_id AND e.origin='system_scheduled' AND o.set_code IN ('CHAOS','MYSTERY')
    AND e.limited_ownership IN ('system_phantom','open_free')
    AND ep.controller_kind='human' AND ep.account_id=app.current_account_id() AND NOT ep.dropped
  FOR UPDATE OF e;
  IF NOT FOUND THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','unavailable'));
  END IF;
  IF phase='drafting' AND p_basics IS NULL AND cardinality(p_item_ids)=1 THEN
    RETURN app.submit_native_ai_draft_pick(p_event_id,seat,p_item_ids,NULL);
  END IF;
  IF phase <> 'deckbuilding' OR jsonb_typeof(p_basics) IS DISTINCT FROM 'object'
    OR p_item_ids IS NULL OR cardinality(p_item_ids)>256 THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('event','invalid phase or selection'));
  END IF;
  IF EXISTS (SELECT FROM jsonb_each_text(p_basics) b WHERE key NOT IN ('Plains','Island','Swamp','Mountain','Forest')
    OR value IS NULL OR value !~ '^[0-9]{1,2}$') THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('deck','invalid basic lands'));
  END IF;
  -- The client chooses pool copies only. The server derives both printings
  -- and the complementary sideboard, including duplicate cards in a pack.
  WITH chosen AS (SELECT id,count(*) AS qty FROM unnest(p_item_ids) id GROUP BY id),
  entries AS (
    SELECT jsonb_build_object('cardDefinitionId',cp.card_definition_id,'printingId',cp.printing_id) AS card,
      least(cp.quantity,coalesce(ch.qty,0)) AS used,cp.quantity AS total
    FROM app.event_card_pool cp LEFT JOIN chosen ch ON ch.id=cp.id
    WHERE cp.event_id=p_event_id AND cp.participant_id=seat
  )
  SELECT jsonb_agg(card||jsonb_build_object('quantity',used)) FILTER(WHERE used>0),
    jsonb_agg(card||jsonb_build_object('quantity',total-used)) FILTER(WHERE total>used),coalesce(sum(used),0)
  INTO main,side,available FROM entries;
  IF available <> cardinality(p_item_ids) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('pool','card unavailable'));
  END IF;
  RETURN app.submit_native_ai_limited_deck(p_event_id,seat,coalesce(main,'[]'),coalesce(side,'[]'),p_basics);
END $$;
REVOKE ALL ON FUNCTION app.submit_phantom_action(uuid,uuid[],jsonb) FROM PUBLIC,anon;
GRANT EXECUTE ON FUNCTION app.submit_phantom_action(uuid,uuid[],jsonb) TO authenticated;

-- A sealed event-only deck has no account owner. Accept it solely for its
-- assigned participant in that same scheduled event and mode.
DO $migration$
DECLARE
  src text := pg_get_functiondef('app.guard_event_participant_integrity()'::regprocedure);
BEGIN
  src := replace(src,'IF deck_owner IS NULL THEN',$a$IF deck_owner IS NULL AND EXISTS (
      SELECT FROM app.deck_revision r JOIN app.deck d ON d.id=r.deck_id
      JOIN app.event e ON e.id=NEW.event_id
      JOIN app.collection_scheduled_occurrence o ON o.unified_event_id=e.id
      WHERE r.id=NEW.deck_revision_id AND r.sealed_at IS NOT NULL AND d.mode=e.play_mode
        AND d.source_kind='system_pool' AND d.system_pool_ref='ai-limited:'||NEW.event_id::text||':'||NEW.id::text
        AND e.origin='system_scheduled' AND e.limited_ownership IN ('open_free','system_phantom')
        AND o.set_code IN ('MYSTERY','CHAOS')
    ) THEN RETURN NEW; END IF;
    IF deck_owner IS NULL THEN$a$);
  IF strpos(src,'ai-limited:')=0 THEN RAISE EXCEPTION 'Unexpected participant guard'; END IF;
  EXECUTE src;
END $migration$;

CREATE FUNCTION app.start_ready_phantom() RETURNS trigger LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  UPDATE app.event e SET state='running', current_round=1
  WHERE e.id=NEW.event_id AND e.state='deckbuilding' AND e.origin='system_scheduled'
    AND e.limited_ownership IN ('open_free','system_phantom')
    AND EXISTS (SELECT FROM app.collection_scheduled_occurrence o WHERE o.unified_event_id=e.id
                AND o.set_code IN ('MYSTERY','CHAOS'))
    AND NOT EXISTS (SELECT FROM app.event_participant p WHERE p.event_id=e.id AND NOT p.dropped AND p.deck_revision_id IS NULL);
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.start_ready_phantom() FROM PUBLIC,anon,authenticated;
CREATE TRIGGER event_phantom_decks_ready AFTER UPDATE OF deck_revision_id ON app.event_participant
FOR EACH ROW WHEN (OLD.deck_revision_id IS NULL AND NEW.deck_revision_id IS NOT NULL)
EXECUTE FUNCTION app.start_ready_phantom();
