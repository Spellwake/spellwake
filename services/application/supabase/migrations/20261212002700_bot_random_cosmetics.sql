BEGIN;

-- Deterministic per-seat cosmetic selection for AI bot seats.
-- For each cosmetic slot (back, sleeve, dice, playmat, pet, card_effect,
-- sleeve_effect, playmat_effect), flips an independent 50/50 coin derived
-- from the bot's match_seat.id:
--   - 50% default (free starter cosmetic or NULL for optional/effect slots)
--   - 50% uniform random pick from active non-default cosmetics that are
--     either free to all accounts or normally purchasable in the store
--     (excluding Patreon tier exclusives and any unpriced exclusive/admin-only
--     cosmetics).
-- Stable within a match across opening rolls and presentation refreshes,
-- fresh for every new bot seat and match.
CREATE OR REPLACE FUNCTION app.resolve_bot_appearance(
  p_seat_id uuid,
  p_free jsonb
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  v_back uuid := COALESCE((p_free->>'backId')::uuid, '00000000-0000-4000-8000-000000000001'::uuid);
  v_sleeve uuid := CASE
    WHEN p_free IS NULL THEN '00000000-0000-4000-8000-000000000002'::uuid
    ELSE (p_free->>'sleeveId')::uuid
  END;
  v_dice uuid := COALESCE((p_free->>'diceId')::uuid, '00000000-0000-4000-8000-000000000003'::uuid);
  v_playmat uuid := NULL;
  v_pet uuid := NULL;
  v_card_effect uuid := NULL;
  v_sleeve_effect uuid := NULL;
  v_playmat_effect uuid := NULL;
  slot_kind text;
  slot_default uuid;
  use_random boolean;
  pool uuid[];
  pool_len integer;
  pick_idx integer;
  picked uuid;
  result jsonb;
BEGIN
  IF p_seat_id IS NULL OR p_seat_id = '00000000-0000-0000-0000-000000000000'::uuid THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid bot seat identity';
  END IF;

  FOREACH slot_kind IN ARRAY ARRAY[
    'back',
    'sleeve',
    'dice',
    'playmat',
    'pet',
    'card_effect',
    'sleeve_effect',
    'playmat_effect'
  ] LOOP
    use_random := ((('x' || pg_catalog.substr(
      pg_catalog.md5(p_seat_id::text || ':' || slot_kind || ':coin'),
      1,
      7
    ))::bit(28)::integer) % 2) = 1;

    IF NOT use_random THEN
      CONTINUE;
    END IF;

    slot_default := CASE slot_kind
      WHEN 'back' THEN v_back
      WHEN 'sleeve' THEN v_sleeve
      WHEN 'dice' THEN v_dice
      WHEN 'card_effect' THEN 'e0000001-0001-4000-8000-000000000001'::uuid
      WHEN 'sleeve_effect' THEN 'e0000002-0001-4000-8000-000000000001'::uuid
      WHEN 'playmat_effect' THEN 'e0000004-0001-4000-8000-000000000001'::uuid
      ELSE NULL
    END;

    SELECT pg_catalog.array_agg(c.id ORDER BY c.id)
    INTO pool
    FROM app.cosmetic c
    WHERE c.kind = slot_kind
      AND c.state = 'active'
      AND c.id IS DISTINCT FROM slot_default
      AND (
        c.is_free
        OR (c.price_cents IS NOT NULL AND c.price_cents > 0)
        OR (c.price_coins IS NOT NULL AND c.price_coins > 0)
      )
      AND NOT EXISTS (
        SELECT 1 FROM app.tier_cosmetic tc WHERE tc.cosmetic_id = c.id
      );

    pool_len := COALESCE(pg_catalog.array_length(pool, 1), 0);
    IF pool_len <= 0 THEN
      CONTINUE;
    END IF;

    pick_idx := 1 + ((('x' || pg_catalog.substr(
      pg_catalog.md5(p_seat_id::text || ':' || slot_kind || ':pick'),
      1,
      7
    ))::bit(28)::integer) % pool_len);
    picked := pool[pick_idx];

    CASE slot_kind
      WHEN 'back' THEN v_back := picked;
      WHEN 'sleeve' THEN v_sleeve := picked;
      WHEN 'dice' THEN v_dice := picked;
      WHEN 'playmat' THEN v_playmat := picked;
      WHEN 'pet' THEN v_pet := picked;
      WHEN 'card_effect' THEN v_card_effect := picked;
      WHEN 'sleeve_effect' THEN v_sleeve_effect := picked;
      WHEN 'playmat_effect' THEN v_playmat_effect := picked;
    END CASE;
  END LOOP;

  result := jsonb_build_object(
    'backId', v_back,
    'sleeveId', v_sleeve,
    'diceId', v_dice,
    'playmatId', v_playmat
  );
  IF v_pet IS NOT NULL THEN
    result := result || jsonb_build_object('petId', v_pet);
  END IF;
  IF v_card_effect IS NOT NULL THEN
    result := result || jsonb_build_object('cardEffectId', v_card_effect);
  END IF;
  IF v_sleeve_effect IS NOT NULL THEN
    result := result || jsonb_build_object('sleeveEffectId', v_sleeve_effect);
  END IF;
  IF v_playmat_effect IS NOT NULL THEN
    result := result || jsonb_build_object('playmatEffectId', v_playmat_effect);
  END IF;
  RETURN result;
END $$;

REVOKE ALL ON FUNCTION app.resolve_bot_appearance(uuid, jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.resolve_bot_appearance(uuid, jsonb) TO service_role;

-- Patch app.read_native_human_presentation and app.read_my_active_session so
-- AI bot seats (basic or advanced) resolve through app.resolve_bot_appearance
-- while preserving all existing seat/owner/revision/lifecycle checks.
DO $migration$
DECLARE
  patch record;
  original text;
  revised text;
BEGIN
  FOR patch IN SELECT * FROM (VALUES
    (
      'app.read_native_human_presentation',
      $a$    IF lifecycle = 'deleted' THEN
      selection := p_free;
    ELSE
      selection := app.resolve_account_appearance(appearance_owner_id, library.back_id, library.sleeve_id, library.dice_id, library.playmat_id);$a$,
      $b$    IF seat.controller_kind = 'ai' THEN
      selection := app.resolve_bot_appearance(seat.id, p_free);
    ELSIF lifecycle = 'deleted' THEN
      selection := p_free;
    ELSE
      selection := app.resolve_account_appearance(appearance_owner_id, library.back_id, library.sleeve_id, library.dice_id, library.playmat_id);$b$
    ),
    (
      'app.read_my_active_session',
      $a$'diceId', CASE WHEN deck_owner.state IN ('active', 'deletion_pending')
            THEN app.resolve_account_appearance(deck_owner.id, d.back_id, d.sleeve_id, d.dice_id, d.playmat_id)->>'diceId'
            ELSE '00000000-0000-4000-8000-000000000003' END$a$,
      $b$'diceId', CASE
            WHEN s.controller_kind = 'ai'
              THEN app.resolve_bot_appearance(s.id, NULL)->>'diceId'
            WHEN deck_owner.state IN ('active', 'deletion_pending')
              THEN app.resolve_account_appearance(deck_owner.id, d.back_id, d.sleeve_id, d.dice_id, d.playmat_id)->>'diceId'
            ELSE '00000000-0000-4000-8000-000000000003' END$b$
    )
  ) AS edits(fn, needle, replacement)
  LOOP
    original := pg_get_functiondef(patch.fn::regproc);
    IF array_length(string_to_array(original, patch.needle), 1) IS DISTINCT FROM 2 THEN
      RAISE EXCEPTION 'Unexpected definition of % at %', patch.fn, patch.needle;
    END IF;
    revised := replace(original, patch.needle, patch.replacement);
    EXECUTE revised;
  END LOOP;
END $migration$;

COMMIT;
