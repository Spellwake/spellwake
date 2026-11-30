-- Expand Magic Sealed Product Catalog to full 22-line / 11-model coverage,
-- container unpacking metadata, legality scopes, and MTGJSON collation flags.
BEGIN;

ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_product_line_check,
  ADD CONSTRAINT sealed_product_product_line_check CHECK (product_line IN (
    'draft_booster',
    'play_booster',
    'set_booster',
    'collector_booster',
    'jumpstart_booster',
    'theme_booster',
    'micro_booster',
    'promo_pack',
    'tournament_pack',
    'prerelease_pack',
    'booster_box',
    'bundle',
    'gift_bundle',
    'commander_deck',
    'precon_deck',
    'starter_kit',
    'duel_deck',
    'secret_lair',
    'box_set',
    'anthology_box',
    'multiplayer_box',
    'sealed_case'
  ));

ALTER TABLE app.sealed_product
  DROP CONSTRAINT IF EXISTS sealed_product_physical_model_kind_check,
  ADD CONSTRAINT sealed_product_physical_model_kind_check CHECK (physical_model_kind IN (
    'booster_pack',
    'prerelease_pack',
    'booster_box',
    'bundle_box',
    'commander_precon_box',
    'starter_kit_box',
    'secret_lair_sleeve',
    'collector_vault_box',
    'vintage_deck_box',
    'multiplayer_board_box',
    'master_carton'
  ));

ALTER TABLE app.sealed_product
  ADD COLUMN IF NOT EXISTS legality_scope text NOT NULL DEFAULT 'tournament_legal'
    CHECK (legality_scope IN ('tournament_legal', 'casual_un_set', 'memorabilia_gold_border')),
  ADD COLUMN IF NOT EXISTS pack_count integer
    CHECK (pack_count IS NULL OR pack_count > 0),
  ADD COLUMN IF NOT EXISTS card_count integer
    CHECK (card_count IS NULL OR card_count > 0),
  ADD COLUMN IF NOT EXISTS is_container boolean NOT NULL DEFAULT false;

ALTER TABLE app.sealed_product_sheet
  ADD COLUMN IF NOT EXISTS is_foil boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS finish_kind text NOT NULL DEFAULT 'nonfoil'
    CHECK (finish_kind IN (
      'nonfoil',
      'traditional',
      'etched',
      'galaxy',
      'surge',
      'fractured',
      'halo',
      'gilded',
      'neon_ink',
      'pattern_foil',
      'double_rainbow'
    )),
  ADD COLUMN IF NOT EXISTS is_fixed boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS balance_colors boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS allow_duplicates boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS reveal_chapter smallint NOT NULL DEFAULT 0
    CHECK (reveal_chapter >= 0);

GRANT SELECT (legality_scope, pack_count, card_count, is_container)
  ON app.sealed_product TO authenticated;
GRANT SELECT (is_foil, finish_kind, is_fixed, balance_colors, allow_duplicates, reveal_chapter)
  ON app.sealed_product_sheet TO authenticated;

CREATE OR REPLACE FUNCTION app.read_sealed_product_catalog(p_set_code text, p_product_line text) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  norm_set text := nullif(upper(btrim(coalesce(p_set_code, ''))), '');
  norm_line text := nullif(lower(btrim(coalesce(p_product_line, ''))), '');
  items jsonb;
BEGIN
  IF actor IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  SELECT coalesce(jsonb_agg(jsonb_build_object(
    'id', sp.id,
    'skuKey', sp.sku_key,
    'setCode', sp.set_code,
    'title', sp.title,
    'productLine', sp.product_line,
    'physicalModelKind', sp.physical_model_kind,
    'legalityScope', sp.legality_scope,
    'packCount', sp.pack_count,
    'cardCount', sp.card_count,
    'isContainer', sp.is_container,
    'msrpUsdCents', sp.msrp_usd_cents,
    'basePriceCoins', sp.base_price_coins::text,
    'packEquivalentUnits', sp.pack_equivalent_units,
    'recipe', sp.recipe_json
  ) ORDER BY sp.set_code ASC, sp.pack_equivalent_units ASC, sp.sku_key ASC), '[]'::jsonb)
  INTO items
  FROM app.sealed_product sp
  WHERE sp.active
    AND (norm_set IS NULL OR upper(sp.set_code) = norm_set)
    AND (norm_line IS NULL OR sp.product_line = norm_line);

  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('products', items));
END $$;

REVOKE ALL ON FUNCTION app.read_sealed_product_catalog(text, text)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_sealed_product_catalog(text, text) TO authenticated;

-- Extend session-bound economy command transport to accept `container_unpack`
-- alongside `pack_open` while preserving exact receipt scope and idempotency.
CREATE OR REPLACE FUNCTION app.economy_command_terms(p_input jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE SET search_path='' AS $$
DECLARE kind text; command jsonb; keys text[]; expected text[]; request_id uuid; target uuid;
 scope_name text; terms jsonb; assets uuid[]; policy uuid;
BEGIN
 IF jsonb_typeof(p_input) IS DISTINCT FROM 'object' OR octet_length(p_input::text)>65536
 OR (SELECT array_agg(k ORDER BY k) FROM jsonb_object_keys(p_input) k) IS DISTINCT FROM ARRAY['command','kind']::text[]
 OR jsonb_typeof(p_input->'kind') IS DISTINCT FROM 'string'
 OR jsonb_typeof(p_input->'command') IS DISTINCT FROM 'object' THEN RETURN NULL; END IF;
 kind:=p_input->>'kind'; command:=p_input->'command';
 SELECT array_agg(k ORDER BY k) INTO keys FROM jsonb_object_keys(command) k;
 IF jsonb_typeof(command->'requestId') IS DISTINCT FROM 'string' THEN RETURN NULL; END IF;
 request_id:=(command->>'requestId')::uuid;
 IF kind='trade_create' THEN
  expected:=ARRAY['give','recipientId','request','requestId']; scope_name:='trade_create';
  IF jsonb_typeof(command->'recipientId') IS DISTINCT FROM 'string' THEN RETURN NULL; END IF;
  target:=(command->>'recipientId')::uuid;
  assets:=app.bundle_asset_ids(command->'give')||app.bundle_asset_ids(command->'request');
  IF cardinality(assets)=0 OR '00000000-0000-0000-0000-000000000000'::uuid=ANY(assets) THEN RETURN NULL; END IF;
  terms:=jsonb_build_object('give',command->'give','request',command->'request');
 ELSIF kind='trade_response' THEN
  expected:=ARRAY['action','requestId','tradeId']; scope_name:='trade_response';
  IF jsonb_typeof(command->'tradeId') IS DISTINCT FROM 'string'
  OR jsonb_typeof(command->'action') IS DISTINCT FROM 'string'
  OR command->>'action' NOT IN ('accept','reject','cancel') THEN RETURN NULL; END IF;
  target:=(command->>'tradeId')::uuid; terms:=jsonb_build_object('action',command->>'action');
 ELSIF kind='listing_create' THEN
  expected:=ARRAY['lot','requestId','totalPrice']; scope_name:='market_create';
  assets:=app.bundle_asset_ids(jsonb_build_array(command->'lot')); target:=assets[1];
  IF jsonb_typeof(command->'totalPrice') IS DISTINCT FROM 'string'
  OR command->>'totalPrice' !~ '^[1-9][0-9]{0,77}$' THEN RETURN NULL; END IF;
  terms:=jsonb_build_object('quantity',command->'lot'->>'quantity','price',command->>'totalPrice');
 ELSIF kind IN ('listing_cancel','listing_buy') THEN
  IF jsonb_typeof(command->'listingId') IS DISTINCT FROM 'string' THEN RETURN NULL; END IF;
  target:=(command->>'listingId')::uuid;
  IF kind='listing_cancel' THEN
   expected:=ARRAY['listingId','requestId']; scope_name:='market_cancel'; terms:='{}'::jsonb;
  ELSE
   expected:=ARRAY['expectedRevision','expectedTotal','listingId','requestId']; scope_name:='market_buy';
   IF jsonb_typeof(command->'expectedRevision') IS DISTINCT FROM 'string'
   OR jsonb_typeof(command->'expectedTotal') IS DISTINCT FROM 'string'
   OR command->>'expectedRevision' !~ '^[1-9][0-9]{0,77}$'
   OR command->>'expectedTotal' !~ '^[1-9][0-9]{0,77}$' THEN RETURN NULL; END IF;
   terms:=jsonb_build_object('revision',command->>'expectedRevision','price',command->>'expectedTotal');
  END IF;
 ELSIF kind='pack_buy' THEN
  expected:=ARRAY['expectedPolicyId','expectedRevision','expectedTotal','quantity','recipeId','requestId']; scope_name:='pack_purchase';
  IF jsonb_typeof(command->'recipeId') IS DISTINCT FROM 'string'
  OR jsonb_typeof(command->'expectedPolicyId') IS DISTINCT FROM 'string'
  OR jsonb_typeof(command->'quantity') IS DISTINCT FROM 'string'
  OR jsonb_typeof(command->'expectedRevision') IS DISTINCT FROM 'string'
  OR jsonb_typeof(command->'expectedTotal') IS DISTINCT FROM 'string'
  OR command->>'quantity' !~ '^[1-9][0-9]{0,3}$'
  OR command->>'expectedRevision' !~ '^(0|[1-9][0-9]{0,77})$'
  OR command->>'expectedTotal' !~ '^[1-9][0-9]{0,77}$' THEN RETURN NULL; END IF;
  IF (command->>'quantity')::integer>1000 THEN RETURN NULL; END IF;
  target:=(command->>'recipeId')::uuid; policy:=(command->>'expectedPolicyId')::uuid;
  IF policy='00000000-0000-0000-0000-000000000000'::uuid THEN RETURN NULL; END IF;
  terms:=jsonb_build_object('quantity',(command->>'quantity')::integer,'policy',policy,
   'revision',command->>'expectedRevision','total',command->>'expectedTotal');
 ELSIF kind IN ('pack_open','container_unpack') THEN
  expected:=ARRAY['inventoryAssetId','requestId']; scope_name:='pack_open';
  IF jsonb_typeof(command->'inventoryAssetId') IS DISTINCT FROM 'string' THEN RETURN NULL; END IF;
  target:=(command->>'inventoryAssetId')::uuid; terms:=jsonb_build_object('inventoryAssetId',target);
 ELSE RETURN NULL;
 END IF;
 IF keys IS DISTINCT FROM expected OR request_id='00000000-0000-0000-0000-000000000000'::uuid
 OR target IS NULL OR target='00000000-0000-0000-0000-000000000000'::uuid THEN RETURN NULL; END IF;
 RETURN jsonb_build_object('requestId',request_id,'scope',scope_name,'targetId',target,'terms',terms);
EXCEPTION WHEN invalid_text_representation OR invalid_parameter_value OR numeric_value_out_of_range THEN RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.economy_command_terms(jsonb) FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.execute_economy_command(p_subject uuid,p_session uuid,p_input jsonb) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path='' AS $$
DECLARE parsed jsonb; actor_id uuid; peer_id uuid; target uuid; request_id uuid;
 player app.account; command jsonb; kind text; result jsonb;
BEGIN
 IF current_setting('transaction_isolation')<>'read committed' THEN
  RAISE EXCEPTION USING ERRCODE='40001',MESSAGE='economy session command requires read committed'; END IF;
 parsed:=app.economy_command_terms(p_input);
 IF parsed IS NULL THEN RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','invalid')); END IF;
 target:=(parsed->>'targetId')::uuid; request_id:=(parsed->>'requestId')::uuid;
 kind:=p_input->>'kind'; command:=p_input->'command';
 PERFORM id FROM auth.users WHERE id=p_subject FOR KEY SHARE;
 SELECT id INTO actor_id FROM app.account WHERE auth_subject=p_subject;
 IF actor_id IS NULL THEN RAISE EXCEPTION USING ERRCODE='28000',MESSAGE='verified economy account required'; END IF;
 IF kind='trade_create' THEN peer_id:=target;
 ELSIF kind='trade_response' THEN
  SELECT CASE WHEN t.sender_id=actor_id THEN t.recipient_id ELSE t.sender_id END INTO peer_id
  FROM app.trade_offer t WHERE t.id=target AND actor_id IN (t.sender_id,t.recipient_id);
 ELSIF kind='listing_buy' THEN
  SELECT seller_id INTO peer_id FROM app.market_listing WHERE id=target;
 END IF;
 PERFORM id FROM app.account WHERE id IN (actor_id,peer_id) ORDER BY id FOR NO KEY UPDATE;
 player:=app.lock_session_account(p_subject,p_session);
 IF player.id IS DISTINCT FROM actor_id THEN RAISE EXCEPTION USING ERRCODE='28000',MESSAGE='verified economy account changed'; END IF;
 CASE kind
 WHEN 'trade_create' THEN result:=app.create_trade(actor_id,target,command->'give',command->'request',request_id);
 WHEN 'trade_response' THEN result:=app.respond_trade(actor_id,target,command->>'action',request_id);
 WHEN 'listing_create' THEN result:=app.create_listing(actor_id,target,command->'lot'->>'quantity',command->>'totalPrice',request_id);
 WHEN 'listing_cancel' THEN result:=app.cancel_listing(actor_id,target,request_id);
 WHEN 'listing_buy' THEN result:=app.buy_listing(actor_id,target,command->>'expectedRevision',command->>'expectedTotal',request_id);
 WHEN 'pack_buy' THEN result:=app.buy_packs(actor_id,target,(command->>'quantity')::integer,
  (command->>'expectedPolicyId')::uuid,command->>'expectedRevision',command->>'expectedTotal',request_id);
 WHEN 'pack_open', 'container_unpack' THEN result:=app.open_pack(actor_id,target,request_id);
 END CASE;
 player:=app.lock_session_account(p_subject,p_session);
 IF player.id IS DISTINCT FROM actor_id THEN RAISE EXCEPTION USING ERRCODE='28000',MESSAGE='verified economy account changed'; END IF;
 RETURN result;
EXCEPTION WHEN invalid_authorization_specification THEN
 RETURN jsonb_build_object('status','fail','data',jsonb_build_object('session','unauthorized'));
WHEN check_violation THEN
 IF SQLERRM='request identity was used for different command terms' THEN
  RETURN jsonb_build_object('status','fail','data',jsonb_build_object('request','conflict')); END IF;
 RAISE;
END $$;
REVOKE ALL ON FUNCTION app.execute_economy_command(uuid,uuid,jsonb)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.execute_economy_command(uuid,uuid,jsonb) TO service_role;

COMMIT;
