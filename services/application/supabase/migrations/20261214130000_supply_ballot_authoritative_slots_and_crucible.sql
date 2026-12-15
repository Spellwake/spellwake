-- Expose authoritative `slotKind` on `read_supply_ballot` candidate items and
-- authoritative `crucibleWinners` on `read_supply_ballot` finalized publications so
-- clients render exact frozen ballot buckets and Crucible auto-drop allocations
-- without client-side heuristics or budget subtraction.
BEGIN;

CREATE OR REPLACE FUNCTION app.read_supply_ballot(
  p_season uuid,
  p_after uuid,
  p_limit integer
) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  season_row app.season;
  opening app.command_receipt;
  final app.command_receipt;
  cutoff timestamptz;
  open_now boolean;
  active boolean;
  qualified boolean;
  approved uuid[];
  publication jsonb := NULL;
  crucible_winners jsonb := '[]'::jsonb;
  items jsonb;
  cursor_id uuid := NULL;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN RETURN authority; END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;
  IF p_season IS NULL OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_season, p_after) OR p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('query', 'invalid'));
  END IF;
  SELECT * INTO season_row FROM app.season WHERE id = p_season;
  SELECT * INTO opening FROM app.command_receipt WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_open_v1' AND state = 'accepted';
  IF season_row.id IS NULL OR opening.id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('ballot', 'unavailable'));
  END IF;
  SELECT * INTO final FROM app.command_receipt WHERE principal_key = 'supply-season:' || p_season::text AND scope = 'supply_ballot_result_v1' AND state = 'accepted';
  cutoff := season_row.start_at - interval '168 hours';
  open_now := final.id IS NULL AND clock_timestamp() < cutoff;
  SELECT state = 'active' INTO active FROM app.account WHERE id = actor;
  qualified := EXISTS(SELECT 1 FROM app.game_participation WHERE account_id = actor AND real_game AND own_turns >= 3 AND completed_at <= clock_timestamp());
  SELECT coalesce(array_agg(set_id ORDER BY set_id), '{}'::uuid[]) INTO approved FROM app.set_ballot WHERE account_id = actor AND season_id = p_season;
  IF final.id IS NOT NULL THEN
    SELECT coalesce(jsonb_agg(
      jsonb_build_object(
        'setId', cs.id,
        'setCode', upper(coalesce(cs.code, w->>'setCode', '')),
        'name', cs.name,
        'dropQuantity', coalesce(
          (SELECT sd.quantity::text FROM app.supply_drop sd WHERE sd.season_id = p_season AND sd.set_id = cs.id),
          w->>'dropQuantity',
          '0'
        )
      )
      ORDER BY upper(coalesce(cs.code, w->>'setCode', '')), cs.id
    ), '[]'::jsonb)
    INTO crucible_winners
    FROM jsonb_array_elements(coalesce(final.normalized_source->'winners', '[]'::jsonb)) w
    JOIN app.card_set cs ON cs.id = (w->>'setId')::uuid
    WHERE coalesce((w->>'isCrucibleAuto')::boolean, false);

    publication := jsonb_build_object(
      'population', (SELECT jsonb_agg(jsonb_build_object('month', value->'month', 'accounts', value->'accounts') ORDER BY ordinal) FROM jsonb_array_elements(final.normalized_source->'population') WITH ORDINALITY x(value, ordinal)),
      'populationSum', final.normalized_source->'populationSum',
      'coefficient', final.normalized_source->'coefficient',
      'quantity', final.normalized_source->'quantity',
      'crucibleWinners', crucible_winners
    );
  END IF;
  SELECT coalesce(jsonb_agg(body ORDER BY id), '[]'::jsonb) INTO items FROM (
    SELECT s.id, jsonb_build_object(
      'setId', s.id,
      'name', s.name,
      'slotKind', candidate->>'slotKind',
      'approved', s.id = ANY(approved),
      'finalApprovals', CASE WHEN final.id IS NOT NULL THEN (SELECT t->'approvals' FROM jsonb_array_elements(final.normalized_source->'tallies') t WHERE t->>'setId' = s.id::text) END,
      'winner', CASE WHEN final.id IS NOT NULL THEN EXISTS(SELECT 1 FROM jsonb_array_elements(final.normalized_source->'winners') w WHERE w->>'setId' = s.id::text) END,
      'dropQuantity', CASE WHEN final.id IS NOT NULL THEN coalesce(
        (SELECT quantity::text FROM app.supply_drop WHERE season_id = p_season AND set_id = s.id),
        (SELECT w->>'dropQuantity' FROM jsonb_array_elements(final.normalized_source->'winners') w WHERE w->>'setId' = s.id::text LIMIT 1)
      ) END
    ) body
    FROM jsonb_array_elements(opening.normalized_source->'candidates') candidate
    JOIN app.card_set s ON s.id = (candidate->>'setId')::uuid
    WHERE NOT app.is_excluded_non_product_set(s.code, s.name)
      AND (p_after IS NULL OR s.id > p_after)
    ORDER BY s.id LIMIT p_limit
  ) page;
  IF jsonb_array_length(items) = p_limit THEN cursor_id := (items->-1->>'setId')::uuid; END IF;
  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'accountId', actor,
      'seasonId', p_season,
      'cutoff', cutoff,
      'openedAt', opening.normalized_source->'openedAt',
      'isOpen', open_now,
      'canVote', open_now AND active AND qualified,
      'qualifies', qualified,
      'approvedSetIds', approved,
      'publication', publication,
      'items', items,
      'nextCursor', cursor_id
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_supply_ballot(uuid, uuid, integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_supply_ballot(uuid, uuid, integer)
  TO authenticated;

NOTIFY pgrst, 'reload schema';

COMMIT;
