-- Synthetic provider facts only. Runs in the isolated Postgres test harness.
BEGIN;
DO $$
DECLARE
  actor uuid:=gen_random_uuid(); subject uuid:=gen_random_uuid(); session_key uuid:=gen_random_uuid();
  other_actor uuid:=gen_random_uuid(); other_subject uuid:=gen_random_uuid();
  item uuid:='00000000-0000-4000-8000-0000000000ad'; listing uuid:=gen_random_uuid();
  stripe_item uuid:=gen_random_uuid(); command uuid:=gen_random_uuid(); receipt jsonb;
  email_hash text:=encode(sha256('buyer@example.org'::bytea),'hex');
  lines jsonb:='[{"code":"testItem","quantity":1,"variant":false}]';
  paid timestamptz; page jsonb; offer jsonb; mode text;
  extra_kind text; extra_id uuid; extra_listing uuid;
  terms jsonb:='{"version":1,"priceId":"price_fixture","currency":"usd","minorUnits":"500","apiVersion":"2026-10-28.endive","live":false,"successUrl":"https://app.example/return","cancelUrl":"https://app.example/cancel"}';
BEGIN
  INSERT INTO auth.users(id,email,email_confirmed_at) VALUES
    (subject,'buyer@example.org',now()),(other_subject,'other@example.org',now());
  PERFORM test_fixture.seed_auth_authority(subject,session_key);
  PERFORM test_fixture.seed_auth_authority(other_subject,gen_random_uuid());
  INSERT INTO app.account(id,auth_subject,username,sign_in_method,created_at,state) VALUES
    (actor,subject,'test_kofi_buyer','email_code',now(),'active'),
    (other_actor,other_subject,'test_kofi_other','email_code',now(),'active');
  INSERT INTO app.asset_owner(id,account_id,state) VALUES(actor,actor,'active'),(other_actor,other_actor,'active');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(subject)::text,true);
  INSERT INTO app.cosmetic(id,kind,asset_ref,state,is_free,display_name,price_cents) VALUES
    (item,'sleeve','test-only:kofi','active',false,'Test sleeve',500),
    (stripe_item,'back','test-only:stripe','active',false,'Test back',500);
  INSERT INTO app.kofi_listing(id,code,cosmetic_id,cents,listed_at)
    VALUES(listing,'testItem',item,300,now()-interval '1 minute');
  ASSERT NOT has_table_privilege('authenticated','app.kofi_order','SELECT');
  ASSERT NOT has_function_privilege('authenticated','app.capture_kofi_order(text,text,timestamptz,text,bigint,jsonb,text,text)','EXECUTE');
  ASSERT NOT has_function_privilege('anon','app.claim_kofi_order(text,boolean)','EXECUTE');
  UPDATE app.cosmetic_checkout SET provider='off';
  ASSERT app.start_kofi_checkout(listing,item)->>'status'='fail';
  ASSERT app.reserve_stripe_purchase(subject,session_key,command,stripe_item,terms)->>'status'='fail';
  FOREACH mode IN ARRAY ARRAY['off','stripe','kofi'] LOOP
    UPDATE app.cosmetic_checkout SET provider=mode;
    SELECT x->'offer' INTO offer FROM jsonb_array_elements(
      app.read_cosmetic_catalogue_rich('sleeve',NULL,100)#>'{data,items}') x WHERE x->>'id'=item::text;
    ASSERT offer IS NOT NULL AND (CASE WHEN mode='off' THEN offer='null'::jsonb ELSE offer->>'kind'=mode END);
    IF mode='stripe' THEN
      receipt:=app.reserve_stripe_purchase(subject,session_key,command,stripe_item,terms);
      ASSERT receipt->>'status'='success',receipt::text;
    END IF;
  END LOOP;
  ASSERT app.reserve_stripe_purchase(subject,session_key,command,stripe_item,NULL)=receipt;
  FOREACH extra_kind IN ARRAY ARRAY['pet','card_effect','sleeve_effect','playmat_effect'] LOOP
    extra_id:=gen_random_uuid();
    INSERT INTO app.cosmetic(id,kind,asset_ref,state,is_free,display_name,price_cents)
      VALUES(extra_id,extra_kind,'test-only:'||extra_kind,'active',false,'Test '||extra_kind,149);
    INSERT INTO app.kofi_listing(code,cosmetic_id,cents,listed_at)
      VALUES('extra_'||extra_kind,extra_id,149,now()-interval '1 minute') RETURNING id INTO extra_listing;
    SELECT x->'offer' INTO offer FROM jsonb_array_elements(
      app.read_cosmetic_catalogue_rich(extra_kind,NULL,100)#>'{data,items}') x WHERE x->>'id'=extra_id::text;
    ASSERT offer=jsonb_build_object('kind','kofi','listingId',extra_listing,'priceCents',149);
    ASSERT app.start_kofi_checkout(extra_listing,extra_id)#>>'{data,url}'='https://ko-fi.com/s/extra_'||extra_kind;
  END LOOP;
  ASSERT app.read_stripe_reservation(subject,session_key,gen_random_uuid(),item)#>>'{data,cosmetic}'='unavailable';
  ASSERT app.start_kofi_checkout(listing,stripe_item)->>'status'='fail';
  ASSERT app.start_kofi_checkout(listing,item)#>>'{data,url}'='https://ko-fi.com/s/testItem';
  paid:=clock_timestamp();
  UPDATE app.cosmetic_checkout SET provider='off';
  ASSERT app.capture_kofi_order('under','a',paid,'USD',299,lines,email_hash,'a')='review';
  ASSERT app.capture_kofi_order('variant','b',paid,'USD',300,jsonb_set(lines,'{0,variant}','true'),email_hash,'b')='review';
  ASSERT app.capture_kofi_order('exact','c',paid,'USD',300,lines,email_hash,'c')='paid';
  ASSERT app.capture_kofi_order('exact','c',paid,'USD',300,lines,email_hash,'c')='duplicate';
  ASSERT app.capture_kofi_order('exact','d',paid,'USD',400,lines,email_hash,'c')='conflict';
  INSERT INTO app.profile(account_id,default_back_id,default_sleeve_id,default_dice_id)
    VALUES(actor,(SELECT id FROM app.cosmetic WHERE is_free AND kind='back' AND state='active' ORDER BY id LIMIT 1),
      item,(SELECT id FROM app.cosmetic WHERE is_free AND kind='dice' AND state='active' ORDER BY id LIMIT 1));
  INSERT INTO app.cube(account_id,name,mode,sleeve_id) VALUES(actor,'Test cube','open',item);
  FOREACH mode IN ARRAY ARRAY['stripe','kofi','off'] LOOP
    UPDATE app.cosmetic_checkout SET provider=mode;
    ASSERT app.has_cosmetic(actor,item,'sleeve');
    ASSERT (SELECT default_sleeve_id FROM app.profile WHERE account_id=actor)=item;
    ASSERT (SELECT sleeve_id FROM app.cube WHERE account_id=actor)=item;
    ASSERT app.start_kofi_checkout(listing,item)->>'status'='fail';
    page:=app.read_my_purchases(NULL,100)#>'{data,items}';
    ASSERT jsonb_array_length(page)=2 AND page @> jsonb_build_array(jsonb_build_object('cosmeticId',item,'state','paid'));
  END LOOP;
  ASSERT app.reverse_kofi_order('exact','proof-a');
  ASSERT NOT app.reverse_kofi_order('exact','proof-a');
  ASSERT NOT app.has_cosmetic(actor,item,'sleeve');
  ASSERT (SELECT default_sleeve_id FROM app.profile WHERE account_id=actor) IS DISTINCT FROM item;
  ASSERT (SELECT sleeve_id FROM app.cube WHERE account_id=actor) IS NULL;
  ASSERT app.capture_kofi_order('exact','c',paid,'USD',300,lines,email_hash,'c')='reversed';
  UPDATE app.cosmetic_checkout SET provider='kofi';
  ASSERT app.start_kofi_checkout(listing,item)->>'status'='success';
  paid:=clock_timestamp();
  UPDATE app.kofi_listing SET retired_at=clock_timestamp() WHERE id=listing;
  ASSERT app.start_kofi_checkout(listing,item)->>'status'='fail';
  ASSERT app.capture_kofi_order('different','e',paid,'USD',300,lines,'other','e')='email';
  ASSERT app.capture_kofi_order('different','e',paid,'USD',300,lines,'other','e')='email';
  ASSERT app.ack_kofi_mail('different');
  ASSERT app.capture_kofi_order('different','e',paid,'USD',300,lines,'other','e')='duplicate';
  ASSERT app.claim_kofi_order('e',false)#>>'{data,claimed}'='false';
  ASSERT NOT app.has_cosmetic(actor,item,'sleeve');
  ASSERT app.claim_kofi_order((SELECT claim_hash FROM app.kofi_order WHERE transaction_ref='different'),true)->>'status'='fail';
  UPDATE app.cosmetic_checkout SET provider='stripe';
  ASSERT app.claim_kofi_order('e',true)#>>'{data,claimed}'='true';
  ASSERT app.claim_kofi_order('e',true)#>>'{data,claimed}'='true';
  ASSERT app.has_cosmetic(actor,item,'sleeve');
  PERFORM set_config('request.jwt.claims',test_fixture.claims_for_subject(other_subject)::text,true);
  ASSERT app.claim_kofi_order('e',true)->>'status'='fail';
  ASSERT app.read_my_purchases(NULL,100)#>'{data,items}'='[]'::jsonb;
  ASSERT app.reverse_kofi_order('before','proof-b');
  ASSERT app.capture_kofi_order('before','f',paid,'USD',300,lines,email_hash,'f')='reversed';
  ASSERT app.capture_kofi_order('expired','g',paid,'USD',300,lines,'other','g')='email';
  UPDATE app.kofi_order SET claim_until=now()-interval '1 second' WHERE transaction_ref='expired';
  ASSERT app.claim_kofi_order('g',true)->>'status'='fail';
  ASSERT NOT app.has_cosmetic(other_actor,item,'sleeve');
END $$;
ROLLBACK;
