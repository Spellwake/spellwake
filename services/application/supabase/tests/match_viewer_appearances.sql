-- Rollback-only checks with isolated metadata and entitlement fixtures.
BEGIN;
CREATE TEMP TABLE account(id uuid, state text);
CREATE TEMP TABLE match(id uuid, mode text, competitive boolean, share_host_decks boolean, host_id uuid);
CREATE TEMP TABLE match_seat(id uuid, match_id uuid, controller_kind text, seat_index int, account_id uuid, source_revision_id uuid, deck_accepted_at timestamptz);
CREATE TEMP TABLE deck(id uuid, account_id uuid, back_id uuid, sleeve_id uuid, dice_id uuid, playmat_id uuid, pet_id uuid);
CREATE TEMP TABLE deck_revision(id uuid, deck_id uuid, sealed_at timestamptz);
CREATE TEMP TABLE access_scope(allowed uuid);
CREATE FUNCTION pg_temp.can_read_match(uuid) RETURNS boolean LANGUAGE sql AS $$
  SELECT $1 = (SELECT allowed FROM pg_temp.access_scope)
$$;
CREATE FUNCTION pg_temp.deck_pet(pg_temp.deck) RETURNS uuid LANGUAGE sql AS $$ SELECT ($1).pet_id $$;
CREATE FUNCTION pg_temp.has_cosmetic(uuid,uuid,text) RETURNS boolean LANGUAGE sql AS $$ SELECT $2 IS NOT NULL AND $3='pet' $$;
CREATE FUNCTION pg_temp.resolve_account_appearance(uuid,uuid,uuid,uuid,uuid) RETURNS jsonb LANGUAGE sql AS $$
  SELECT jsonb_build_object('backId',$2,'sleeveId',$3,'diceId',$4,'playmatId',$5)
$$;
CREATE FUNCTION pg_temp.resolve_bot_appearance(uuid,jsonb) RETURNS jsonb LANGUAGE sql AS $$
  SELECT jsonb_build_object('backId',$1,'sleeveId',NULL,'diceId',$1,'playmatId',NULL)
$$;
DO $test$
DECLARE
  rpc regprocedure := 'app.read_match_appearances(uuid)'::regprocedure;
  player uuid := gen_random_uuid();
  room uuid := gen_random_uuid();
  seat uuid := gen_random_uuid();
  bot uuid := gen_random_uuid();
  deck_id uuid := gen_random_uuid();
  revision uuid := gen_random_uuid();
  pet uuid := gen_random_uuid();
  value jsonb;
BEGIN
  IF has_function_privilege('anon',rpc,'EXECUTE')
    OR NOT has_function_privilege('authenticated',rpc,'EXECUTE')
    OR app.read_match_appearances(room) IS NOT NULL THEN
    RAISE EXCEPTION 'invalid viewer appearance permissions';
  END IF;
  EXECUTE replace(pg_get_functiondef(rpc),'app.','pg_temp.');
  INSERT INTO pg_temp.account VALUES(player,'active');
  INSERT INTO pg_temp.match VALUES(room,'open',false,false,player);
  INSERT INTO pg_temp.deck VALUES(deck_id,player,gen_random_uuid(),NULL,gen_random_uuid(),NULL,pet);
  INSERT INTO pg_temp.deck_revision VALUES(revision,deck_id,now());
  INSERT INTO pg_temp.match_seat VALUES
    (bot,room,'ai',1,NULL,revision,now()),(seat,room,'human',0,player,revision,now()),
    (gen_random_uuid(),room,'human',2,player,revision,NULL);
  IF pg_temp.read_match_appearances(room) IS NOT NULL THEN RAISE EXCEPTION 'missing authorization'; END IF;
  INSERT INTO pg_temp.access_scope VALUES(room);
  value := pg_temp.read_match_appearances(room);
  IF jsonb_array_length(value->'seats') IS DISTINCT FROM 2 OR
     value#>>'{seats,0,seatId}' IS DISTINCT FROM seat::text OR
     value#>>'{seats,0,appearance,petId}' IS DISTINCT FROM pet::text OR
     value#>>'{seats,1,appearance,diceId}' IS DISTINCT FROM bot::text OR
     value::text LIKE '%' || deck_id::text || '%' OR value::text LIKE '%' || player::text || '%'
  THEN RAISE EXCEPTION 'unexpected public appearance'; END IF;
  UPDATE pg_temp.account SET state='deleted';
  IF jsonb_array_length(pg_temp.read_match_appearances(room)->'seats') IS DISTINCT FROM 1
  THEN RAISE EXCEPTION 'deleted owner still shown'; END IF;
  UPDATE pg_temp.access_scope SET allowed=gen_random_uuid();
  IF pg_temp.read_match_appearances(room) IS NOT NULL THEN RAISE EXCEPTION 'access changed'; END IF;
END $test$;
ROLLBACK;
