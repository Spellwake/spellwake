-- 1. Define internal JSON envelope helpers `app.api_success` / `app.api_fail`
--    referenced by custom card baked-face and sealed-product still RPCs.
-- 2. Allow `ai-limited:` system-pool decks submitted by human participants in
--    both scheduled phantom AND player-hosted Limited events in
--    `app.guard_event_participant_integrity()`.

BEGIN;

CREATE OR REPLACE FUNCTION app.api_success(p_data jsonb)
RETURNS jsonb
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
  SELECT jsonb_build_object('status', 'success', 'data', coalesce(p_data, '{}'::jsonb));
$$;

CREATE OR REPLACE FUNCTION app.api_fail(p_data jsonb)
RETURNS jsonb
LANGUAGE sql
IMMUTABLE
SET search_path = ''
AS $$
  SELECT jsonb_build_object('status', 'fail', 'data', coalesce(p_data, '{}'::jsonb));
$$;

REVOKE ALL ON FUNCTION app.api_success(jsonb), app.api_fail(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.guard_event_participant_integrity()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $function$
DECLARE
  ev_play_mode text;
  ev_host_account_id uuid;
  ev_share_host_decks boolean;
  deck_owner uuid;
  deck_mode text;
BEGIN
  IF TG_OP = 'INSERT' AND NEW.controller_kind = 'human' AND NEW.account_id IS NOT NULL THEN
    PERFORM 1 FROM app.account WHERE id = NEW.account_id AND state = 'active';
    IF NOT FOUND THEN
      RAISE EXCEPTION 'account is not active';
    END IF;
  END IF;

  IF NEW.deck_revision_id IS NOT NULL
     AND NEW.controller_kind = 'human'
     AND NEW.account_id IS NOT NULL THEN
    SELECT e.play_mode, e.host_account_id, e.share_host_decks
    INTO ev_play_mode, ev_host_account_id, ev_share_host_decks
    FROM app.event e
    WHERE e.id = NEW.event_id;

    SELECT d.account_id, d.mode
    INTO deck_owner, deck_mode
    FROM app.deck_revision dr
    JOIN app.deck d ON d.id = dr.deck_id
    WHERE dr.id = NEW.deck_revision_id;

    IF deck_owner IS NULL AND EXISTS (
      SELECT 1
      FROM app.deck_revision r
      JOIN app.deck d ON d.id = r.deck_id
      JOIN app.event e ON e.id = NEW.event_id
      LEFT JOIN app.collection_scheduled_occurrence o ON o.unified_event_id = e.id
      WHERE r.id = NEW.deck_revision_id
        AND r.sealed_at IS NOT NULL
        AND d.mode = e.play_mode
        AND d.source_kind = 'system_pool'
        AND d.system_pool_ref = 'ai-limited:' || NEW.event_id::text || ':' || NEW.id::text
        AND (
          (
            e.origin = 'system_scheduled'
            AND o.id IS NOT NULL
            AND e.limited_ownership IN ('open_free', 'system_phantom')
          )
          OR (
            e.origin = 'player'
            AND e.card_source IN ('booster_draft', 'sealed_deck', 'cube_draft')
          )
        )
    ) THEN
      RETURN NEW;
    END IF;

    IF deck_owner IS NULL THEN
      RAISE EXCEPTION 'deck revision not found';
    END IF;
    IF deck_owner <> NEW.account_id
       AND NOT (coalesce(ev_share_host_decks, false) AND deck_owner = ev_host_account_id)
       AND NOT EXISTS (
         SELECT 1 FROM app.event_lent_deck l
         WHERE ev_play_mode = 'open'
           AND l.event_id = NEW.event_id
           AND l.participant_id = NEW.id
           AND l.host_account_id = ev_host_account_id
           AND l.host_account_id = deck_owner
           AND l.deck_revision_id = NEW.deck_revision_id
       ) THEN
      RAISE EXCEPTION 'deck revision does not belong to participant';
    END IF;
    IF ev_play_mode IS NOT NULL AND deck_mode IS DISTINCT FROM ev_play_mode THEN
      RAISE EXCEPTION 'deck revision mode does not match event play mode';
    END IF;
  END IF;

  RETURN NEW;
END $function$;

-- 3. Allow sealed_product assets in app.guard_market_listing() trigger (matching
--    app.create_listing / app.place_buy_order).
CREATE OR REPLACE FUNCTION app.guard_market_listing()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = ''
AS $function$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market history cannot be deleted';
  END IF;
  IF TG_OP = 'UPDATE' AND (
    OLD.state <> 'listed'
    OR (NEW.id, NEW.seller_id, NEW.asset_definition_id, NEW.hold_id, NEW.quantity, NEW.total_price_coins)
       IS DISTINCT FROM (OLD.id, OLD.seller_id, OLD.asset_definition_id, OLD.hold_id, OLD.quantity, OLD.total_price_coins)
    OR NEW.remaining_quantity > OLD.remaining_quantity
    OR NEW.revision < OLD.revision
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market terms and terminal facts cannot change';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM app.asset_definition WHERE id = NEW.asset_definition_id AND kind IN ('card', 'pack', 'sealed_product')) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'market lot must be one card printing or pack product';
  END IF;
  RETURN NEW;
END $function$;

COMMIT;
