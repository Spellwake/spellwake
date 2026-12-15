-- Checkout selection governs new intents only. Settled entitlements, history,
-- provider delivery and in-flight Stripe recovery are independent of the switch.
BEGIN;

CREATE TABLE app.cosmetic_checkout (
  singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
  provider text NOT NULL CHECK (provider IN ('off','stripe','kofi'))
);
INSERT INTO app.cosmetic_checkout(provider) VALUES ('off');

-- One code permanently identifies a cosmetic and its USD price. Retire the
-- listing instead of reusing codes, including when a product changes price.
CREATE TABLE app.kofi_listing (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  code text UNIQUE NOT NULL CHECK (code ~ '^[a-zA-Z0-9_-]{1,64}$'),
  cosmetic_id uuid NOT NULL REFERENCES app.cosmetic(id),
  cents integer NOT NULL CHECK (cents BETWEEN 1 AND 99999999),
  listed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  retired_at timestamptz CHECK (retired_at >= listed_at)
);
CREATE UNIQUE INDEX kofi_live_listing ON app.kofi_listing(cosmetic_id) WHERE retired_at IS NULL;
CREATE TABLE app.kofi_start (
  account_id uuid NOT NULL REFERENCES app.account(id),
  listing_id uuid NOT NULL REFERENCES app.kofi_listing(id),
  started_at timestamptz NOT NULL,
  PRIMARY KEY(account_id, listing_id)
);

-- Only normalized facts survive verification. No raw request, email or secret.
CREATE TABLE app.kofi_order (
  transaction_ref text PRIMARY KEY CHECK (length(transaction_ref) BETWEEN 1 AND 128),
  message_id text UNIQUE NOT NULL,
  paid_at timestamptz NOT NULL,
  currency text NOT NULL,
  total_cents bigint NOT NULL CHECK (total_cents >= 0),
  items jsonb NOT NULL,
  state text NOT NULL CHECK (state IN ('review','claim','paid','reversed')),
  account_id uuid REFERENCES app.account(id),
  claim_hash text NOT NULL UNIQUE CHECK (claim_hash ~ '^[0-9a-f]{64}$'),
  claim_until timestamptz NOT NULL DEFAULT (clock_timestamp() + interval '24 hours'),
  mail_sent_at timestamptz,
  CHECK ((state='paid') IS NOT TRUE OR account_id IS NOT NULL),
  CHECK (state IN ('paid','reversed') OR account_id IS NULL)
);
CREATE TABLE app.kofi_order_item (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  transaction_ref text NOT NULL REFERENCES app.kofi_order(transaction_ref),
  listing_id uuid NOT NULL REFERENCES app.kofi_listing(id),
  UNIQUE(transaction_ref,listing_id)
);
-- A confirmed reversal can precede delivery. It must still defeat late grants.
CREATE TABLE app.kofi_reversal (
  transaction_ref text PRIMARY KEY CHECK (length(transaction_ref) BETWEEN 1 AND 128),
  evidence_ref text UNIQUE NOT NULL CHECK (length(btrim(evidence_ref)) BETWEEN 1 AND 160),
  recorded_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
ALTER TABLE app.cosmetic_checkout ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.cosmetic_checkout FORCE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_listing ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_listing FORCE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_start ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_start FORCE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_order ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_order FORCE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_order_item ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_order_item FORCE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_reversal ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.kofi_reversal FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.cosmetic_checkout,app.kofi_listing,app.kofi_start,app.kofi_order,
  app.kofi_order_item,app.kofi_reversal FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT SELECT ON app.cosmetic_checkout,app.kofi_listing,app.kofi_order,app.kofi_order_item,
  app.kofi_reversal TO service_role;

CREATE FUNCTION app.guard_kofi_listing() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF TG_OP='DELETE' OR (TG_OP='UPDATE' AND (OLD.retired_at IS NOT NULL
    OR (OLD.id,OLD.code,OLD.cosmetic_id,OLD.cents,OLD.listed_at) IS DISTINCT FROM
       (NEW.id,NEW.code,NEW.cosmetic_id,NEW.cents,NEW.listed_at))) THEN
    RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='retire existing listings instead';
  END IF;
  IF TG_OP='INSERT' AND NOT EXISTS (
    SELECT 1 FROM app.cosmetic c WHERE c.id=NEW.cosmetic_id AND NOT c.is_free
      AND c.state='active' AND c.price_cents>0
      AND c.kind IN ('back','sleeve','dice','playmat','pet',
                     'card_effect','sleeve_effect','playmat_effect')
      AND NOT EXISTS(SELECT 1 FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id)
  ) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='ineligible cosmetic'; END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER kofi_listing_identity BEFORE INSERT OR UPDATE OR DELETE ON app.kofi_listing
  FOR EACH ROW EXECUTE FUNCTION app.guard_kofi_listing();

ALTER TABLE app.cosmetic_grant ADD COLUMN kofi_item_id uuid REFERENCES app.kofi_order_item(id);
CREATE UNIQUE INDEX kofi_grant_once ON app.cosmetic_grant(kofi_item_id) WHERE kofi_item_id IS NOT NULL;
ALTER TABLE app.cosmetic_grant DROP CONSTRAINT cosmetic_grant_check;
ALTER TABLE app.cosmetic_grant ADD CONSTRAINT cosmetic_grant_check CHECK (
  (source_kind='free' AND num_nonnulls(purchase_id,patreon_payment_id,kofi_item_id)=0)
  OR (num_nonnulls(purchase_id,patreon_payment_id,kofi_item_id)=1 AND (
    (source_kind='stripe_purchase' AND purchase_id IS NOT NULL)
    OR (source_kind='patreon_payment' AND patreon_payment_id IS NOT NULL)
    OR (source_kind='kofi_order' AND kofi_item_id IS NOT NULL)
  ))
);
-- The existing source trigger still enforces account locks, revision changes,
-- immutable history and deleted-account revocations for every source.
CREATE FUNCTION app.guard_kofi_grant() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF TG_OP='UPDATE' AND NEW.kofi_item_id IS DISTINCT FROM OLD.kofi_item_id THEN
    RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='immutable purchase line';
  END IF;
  IF NEW.source_kind='kofi_order' AND NOT EXISTS (
    SELECT 1 FROM app.kofi_order_item i JOIN app.kofi_listing l ON l.id=i.listing_id
    JOIN app.kofi_order o USING(transaction_ref) JOIN app.account a ON a.id=o.account_id
    WHERE i.id=NEW.kofi_item_id AND l.cosmetic_id=NEW.cosmetic_id AND o.account_id=NEW.account_id
      AND ((NEW.state='active' AND o.state='paid' AND a.state='active')
        OR (NEW.state='revoked' AND (o.state='reversed' OR a.state='deleted')))
  ) THEN RAISE EXCEPTION USING ERRCODE='23514',MESSAGE='purchase line does not authorize grant'; END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER kofi_grant_source BEFORE INSERT OR UPDATE ON app.cosmetic_grant
  FOR EACH ROW EXECUTE FUNCTION app.guard_kofi_grant();

-- Reuse the reservation read performed both before contacting Stripe and
-- inside reserve_stripe_purchase. Always replay existing command receipts.
ALTER FUNCTION app.read_stripe_reservation(uuid,uuid,uuid,uuid) RENAME TO prior_stripe_receipt;
REVOKE ALL ON FUNCTION app.prior_stripe_receipt(uuid,uuid,uuid,uuid) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE FUNCTION app.read_stripe_reservation(p_subject uuid,p_session uuid,p_request uuid,p_cosmetic uuid)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE prior jsonb;
BEGIN
  prior:=app.prior_stripe_receipt(p_subject,p_session,p_request,p_cosmetic);
  IF prior IS NOT NULL THEN RETURN prior; END IF;
  PERFORM 1 FROM app.cosmetic_checkout WHERE provider='stripe' FOR SHARE;
  IF NOT FOUND THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('cosmetic','unavailable')); END IF;
  RETURN NULL;
END $$;

ALTER FUNCTION app.read_cosmetic_catalogue_rich(text,uuid,integer) RENAME TO cosmetic_catalogue_base;
REVOKE ALL ON FUNCTION app.cosmetic_catalogue_base(text,uuid,integer) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
CREATE FUNCTION app.read_cosmetic_catalogue_rich(p_kind text,p_after uuid,p_limit integer)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE page jsonb; mode text; items jsonb;
BEGIN
  page:=app.cosmetic_catalogue_base(p_kind,p_after,p_limit);
  IF page->>'status'<>'success' THEN RETURN page; END IF;
  SELECT provider INTO mode FROM app.cosmetic_checkout;
  SELECT coalesce(jsonb_agg(item || jsonb_build_object(
    'priceCents',CASE WHEN mode='stripe' THEN c.price_cents END,
    'offer',CASE
      WHEN (item->>'owned')::boolean OR c.is_free OR EXISTS(
        SELECT 1 FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id) THEN NULL
      WHEN mode='stripe' AND c.price_cents>0 THEN jsonb_build_object('kind','stripe')
      WHEN mode='kofi' AND l.id IS NOT NULL THEN
        jsonb_build_object('kind','kofi','listingId',l.id,'priceCents',l.cents)
    END) ORDER BY c.id),'[]'::jsonb) INTO items
  FROM jsonb_array_elements(page#>'{data,items}') item
  JOIN app.cosmetic c ON c.id=(item->>'id')::uuid
  LEFT JOIN app.kofi_listing l ON l.cosmetic_id=c.id AND l.retired_at IS NULL AND l.listed_at<=now();
  RETURN jsonb_set(page,'{data,items}',items);
END $$;

CREATE FUNCTION app.start_kofi_checkout(p_listing uuid,p_cosmetic uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE actor uuid:=app.current_account_id(); link text;
BEGIN
  PERFORM 1 FROM app.account WHERE id=actor AND state='active' FOR NO KEY UPDATE;
  IF NOT FOUND OR actor IS DISTINCT FROM app.current_account_id() THEN
    RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
  END IF;
  SELECT l.code INTO link FROM app.kofi_listing l JOIN app.cosmetic c ON c.id=l.cosmetic_id
  CROSS JOIN app.cosmetic_checkout s WHERE s.provider='kofi' AND l.id=p_listing
    AND c.id=p_cosmetic AND l.retired_at IS NULL AND l.listed_at<=now() AND c.state='active'
    AND NOT c.is_free AND NOT app.has_cosmetic(actor,c.id,c.kind)
    AND NOT EXISTS(SELECT 1 FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id)
    AND NOT EXISTS(SELECT 1 FROM app.purchase p WHERE p.account_id=actor AND p.cosmetic_id=c.id AND p.state IN ('creating','pending'))
    FOR SHARE OF s,l;
  IF link IS NULL THEN RETURN '{"status":"fail","data":{"cosmetic":"unavailable"}}'::jsonb; END IF;
  DELETE FROM app.kofi_start WHERE started_at<now()-interval '1 day';
  INSERT INTO app.kofi_start(account_id,listing_id,started_at) VALUES(actor,p_listing,clock_timestamp())
    ON CONFLICT(account_id,listing_id) DO UPDATE SET started_at=excluded.started_at;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('url','https://ko-fi.com/s/'||link));
END $$;

-- The same writer handles exact matches and explicitly confirmed mailbox claims.
-- Callers lock the order first. Never reassign or reactivate a settled order.
CREATE FUNCTION app.bind_kofi_order(p_ref text,p_actor uuid) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  PERFORM 1 FROM app.account WHERE id=p_actor AND state='active' FOR NO KEY UPDATE;
  IF NOT FOUND OR EXISTS(
    SELECT 1 FROM app.kofi_order_item i JOIN app.kofi_listing l ON i.listing_id=l.id
    JOIN app.cosmetic c ON c.id=l.cosmetic_id
    WHERE i.transaction_ref=p_ref AND (c.state<>'active' OR c.is_free
      OR EXISTS(SELECT 1 FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id)
      OR app.has_cosmetic(p_actor,c.id,c.kind))
  ) THEN RETURN false; END IF;
  UPDATE app.kofi_order SET account_id=p_actor,state='paid'
    WHERE transaction_ref=p_ref AND state='claim' AND account_id IS NULL AND claim_until>clock_timestamp();
  IF NOT FOUND THEN RETURN false; END IF;
  INSERT INTO app.cosmetic_grant(account_id,cosmetic_id,source_kind,kofi_item_id,state)
    SELECT p_actor,l.cosmetic_id,'kofi_order',i.id,'active'
    FROM app.kofi_order_item i JOIN app.kofi_listing l ON l.id=i.listing_id
    WHERE i.transaction_ref=p_ref ORDER BY l.cosmetic_id;
  IF NOT FOUND THEN RAISE EXCEPTION 'empty order'; END IF;
  RETURN true;
END $$;

CREATE FUNCTION app.capture_kofi_order(p_ref text,p_message text,p_paid timestamptz,p_currency text,
  p_total bigint,p_items jsonb,p_email_hash text,p_claim_hash text) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE receipt app.kofi_order; matches uuid[]; lines uuid[]; expected bigint; actor uuid;
BEGIN
  PERFORM pg_advisory_xact_lock(hashtextextended('kofi:'||p_ref,0));
  -- The authenticated claim RPC takes a digest. Store only a second digest.
  p_claim_hash:=encode(sha256(convert_to(p_claim_hash,'UTF8')),'hex');
  IF EXISTS(SELECT 1 FROM app.kofi_reversal WHERE transaction_ref=p_ref) THEN RETURN 'reversed'; END IF;
  INSERT INTO app.kofi_order(transaction_ref,message_id,paid_at,currency,total_cents,items,state,claim_hash)
    VALUES(p_ref,p_message,p_paid,p_currency,p_total,p_items,'review',p_claim_hash) ON CONFLICT DO NOTHING;
  IF NOT FOUND THEN
    SELECT * INTO receipt FROM app.kofi_order WHERE transaction_ref=p_ref FOR UPDATE;
    IF NOT FOUND OR (receipt.paid_at,receipt.currency,receipt.total_cents,receipt.items,receipt.claim_hash)
      IS DISTINCT FROM (p_paid,p_currency,p_total,p_items,p_claim_hash)
      OR EXISTS (SELECT 1 FROM app.kofi_order WHERE message_id=p_message AND transaction_ref<>p_ref)
      THEN RETURN 'conflict'; END IF;
    IF receipt.state='claim' AND receipt.mail_sent_at IS NULL AND receipt.claim_until>now() THEN RETURN 'email'; END IF;
    RETURN 'duplicate';
  END IF;
  IF p_currency<>'USD' OR p_total<=0 OR jsonb_typeof(p_items)<>'array'
    OR jsonb_array_length(p_items) NOT BETWEEN 1 AND 50 OR p_paid>now()+interval '5 minutes' THEN RETURN 'review'; END IF;
  SELECT array_agg(DISTINCT l.id),sum(l.cents) INTO lines,expected
    FROM jsonb_array_elements(p_items) x JOIN app.kofi_listing l ON l.code=x->>'code'
    JOIN app.cosmetic c ON c.id=l.cosmetic_id
    WHERE x->'quantity'='1'::jsonb AND x->'variant'='false'::jsonb
      AND c.state='active' AND NOT c.is_free
      AND l.listed_at<=p_paid AND (l.retired_at IS NULL OR p_paid<l.retired_at)
      AND NOT EXISTS(SELECT 1 FROM app.tier_cosmetic t WHERE t.cosmetic_id=c.id);
  IF expected IS DISTINCT FROM p_total OR cardinality(lines) IS DISTINCT FROM jsonb_array_length(p_items)
    OR (SELECT count(DISTINCT cosmetic_id) FROM app.kofi_listing WHERE id=ANY(lines))<>cardinality(lines)
    THEN RETURN 'review'; END IF;
  INSERT INTO app.kofi_order_item(transaction_ref,listing_id) SELECT p_ref,unnest(lines);
  UPDATE app.kofi_order SET state='claim' WHERE transaction_ref=p_ref;
  -- A checkout address is never an authentication credential. Match against a
  -- recent signed-in start, preserving aliases and the case of the local part.
  IF cardinality(lines)=1 THEN
    SELECT array_agg(matched.id) INTO matches FROM (
    SELECT a.id FROM app.kofi_start s
    JOIN app.account a ON a.id=s.account_id JOIN auth.users u ON u.id=a.auth_subject
    WHERE s.listing_id=lines[1] AND a.state='active' AND u.email_confirmed_at IS NOT NULL
      AND u.deleted_at IS NULL AND (u.banned_until IS NULL OR u.banned_until<=now())
      AND s.started_at BETWEEN p_paid-interval '30 minutes' AND p_paid+interval '1 second'
      AND encode(sha256(convert_to(split_part(u.email,'@',1)||'@'||lower(split_part(u.email,'@',2)),'UTF8')),'hex')=p_email_hash
    FOR SHARE OF u) matched;
    IF cardinality(matches)=1 THEN
      actor:=matches[1];
      IF app.bind_kofi_order(p_ref,actor) THEN
        DELETE FROM app.kofi_start WHERE account_id=actor AND listing_id=lines[1];
        RETURN 'paid';
      END IF;
      UPDATE app.kofi_order SET state='review' WHERE transaction_ref=p_ref;
      RETURN 'review';
    END IF;
  END IF;
  RETURN 'email';
END $$;

CREATE FUNCTION app.ack_kofi_mail(p_ref text) RETURNS boolean
LANGUAGE sql SECURITY DEFINER SET search_path='' AS $$
  UPDATE app.kofi_order SET mail_sent_at=coalesce(mail_sent_at,clock_timestamp())
    WHERE transaction_ref=p_ref RETURNING true
$$;

CREATE FUNCTION app.claim_kofi_order(p_hash text,p_confirm boolean) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE actor uuid:=app.current_account_id(); receipt app.kofi_order; names jsonb;
BEGIN
  IF actor IS NULL THEN RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb; END IF;
  SELECT * INTO receipt FROM app.kofi_order
    WHERE claim_hash=encode(sha256(convert_to(p_hash,'UTF8')),'hex') FOR UPDATE;
  IF NOT FOUND OR (receipt.state<>'claim' AND NOT (receipt.state='paid' AND receipt.account_id=actor))
    OR receipt.claim_until<=clock_timestamp() THEN RETURN '{"status":"fail","data":{"claim":"unavailable"}}'::jsonb; END IF;
  PERFORM 1 FROM app.account WHERE id=actor AND state='active' FOR NO KEY UPDATE;
  IF NOT FOUND OR actor IS DISTINCT FROM app.current_account_id() THEN
    RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb;
  END IF;
  IF p_confirm AND receipt.state='claim' THEN
    IF NOT app.bind_kofi_order(receipt.transaction_ref,actor) THEN
      RETURN '{"status":"fail","data":{"claim":"unavailable"}}'::jsonb;
    END IF;
    receipt.state:='paid';
  END IF;
  SELECT jsonb_agg(coalesce(c.display_name,c.name,'Cosmetic') ORDER BY c.id) INTO names
    FROM app.kofi_order_item i JOIN app.kofi_listing l ON l.id=i.listing_id
    JOIN app.cosmetic c ON c.id=l.cosmetic_id WHERE i.transaction_ref=receipt.transaction_ref;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('names',names,'claimed',receipt.state='paid'));
END $$;

-- Full, manually verified reversals only. Unmatched reversals remain tombstones.
CREATE FUNCTION app.reverse_kofi_order(p_ref text,p_evidence text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  PERFORM pg_advisory_xact_lock(hashtextextended('kofi:'||p_ref,0));
  INSERT INTO app.kofi_reversal(transaction_ref,evidence_ref) VALUES(p_ref,p_evidence)
    ON CONFLICT(transaction_ref) DO NOTHING;
  IF NOT FOUND THEN RETURN false; END IF;
  UPDATE app.kofi_order SET state='reversed' WHERE transaction_ref=p_ref;
  UPDATE app.cosmetic_grant g SET state='revoked' FROM app.kofi_order_item i
    WHERE g.kofi_item_id=i.id AND i.transaction_ref=p_ref AND g.state='active';
  RETURN true;
END $$;

CREATE FUNCTION app.repair_cube_grant() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
BEGIN
  IF NEW.state='revoked' AND OLD.state='active'
    AND EXISTS(SELECT 1 FROM app.account WHERE id=NEW.account_id AND state<>'deleted')
    AND NOT EXISTS(SELECT 1 FROM app.cosmetic_grant WHERE account_id=NEW.account_id
      AND cosmetic_id=NEW.cosmetic_id AND state='active') THEN
    UPDATE app.cube SET
      back_id=CASE WHEN back_id=NEW.cosmetic_id THEN app.resolve_cosmetic(NEW.account_id,back_id,'back') ELSE back_id END,
      dice_id=CASE WHEN dice_id=NEW.cosmetic_id THEN app.resolve_cosmetic(NEW.account_id,dice_id,'dice') ELSE dice_id END,
      sleeve_id=nullif(sleeve_id,NEW.cosmetic_id),playmat_id=nullif(playmat_id,NEW.cosmetic_id)
      WHERE account_id=NEW.account_id AND NEW.cosmetic_id IN (back_id,dice_id,sleeve_id,playmat_id);
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER repair_cube_grant AFTER UPDATE OF state ON app.cosmetic_grant
  FOR EACH ROW EXECUTE FUNCTION app.repair_cube_grant();

-- Preserve the existing owner-only purchase wire format and UUID cursor.
CREATE OR REPLACE FUNCTION app.read_my_purchases(p_after uuid,p_limit integer) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path='' AS $$
DECLARE actor uuid:=app.current_account_id(); result jsonb;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 OR p_after='00000000-0000-0000-0000-000000000000'::uuid THEN
    RETURN '{"status":"fail","data":{"query":"invalid"}}'::jsonb;
  END IF;
  IF actor IS NULL THEN RETURN '{"status":"fail","data":{"session":"unauthorized"}}'::jsonb; END IF;
  SELECT coalesce(jsonb_agg(entry ORDER BY id),'[]') INTO result FROM (
    SELECT p.id,app.read_my_purchase(p.id)->'data' entry FROM app.purchase p
      WHERE p.account_id=actor AND (p_after IS NULL OR p.id>p_after)
    UNION ALL
    SELECT i.id,jsonb_build_object('purchaseId',i.id,'cosmeticId',l.cosmetic_id,'createdAt',o.paid_at,
      'state',o.state,'revision',CASE WHEN o.state='paid' THEN '1' ELSE '2' END,
      'price',jsonb_build_object('currency','usd','minorUnits',l.cents::text),
      'checkout',jsonb_build_object('status','unavailable'))
    FROM app.kofi_order_item i JOIN app.kofi_order o USING(transaction_ref) JOIN app.kofi_listing l ON l.id=i.listing_id
    WHERE o.account_id=actor AND o.state IN ('paid','reversed') AND (p_after IS NULL OR i.id>p_after)
    ORDER BY id LIMIT p_limit
  ) page;
  RETURN jsonb_build_object('status','success','data',jsonb_build_object('items',result,
    'nextCursor',CASE WHEN jsonb_array_length(result)=p_limit THEN result->-1->>'purchaseId' ELSE NULL END));
END $$;

REVOKE ALL ON FUNCTION app.guard_kofi_listing(),app.guard_kofi_grant(),app.repair_cube_grant(),
  app.bind_kofi_order(text,uuid),app.capture_kofi_order(text,text,timestamptz,text,bigint,jsonb,text,text),
  app.ack_kofi_mail(text),app.reverse_kofi_order(text,text),app.read_stripe_reservation(uuid,uuid,uuid,uuid),
  app.read_cosmetic_catalogue_rich(text,uuid,integer),app.start_kofi_checkout(uuid,uuid),app.claim_kofi_order(text,boolean)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.capture_kofi_order(text,text,timestamptz,text,bigint,jsonb,text,text),
  app.ack_kofi_mail(text),app.reverse_kofi_order(text,text),app.read_stripe_reservation(uuid,uuid,uuid,uuid) TO service_role;
GRANT EXECUTE ON FUNCTION app.read_cosmetic_catalogue_rich(text,uuid,integer),app.start_kofi_checkout(uuid,uuid),
  app.claim_kofi_order(text,boolean) TO authenticated;
COMMIT;
