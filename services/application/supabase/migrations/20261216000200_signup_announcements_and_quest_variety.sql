BEGIN;

-- 1. Suppress pre-existing published announcements for brand-new accounts.
--    Returning accounts continue to receive announcements published since they
--    joined; newly registered accounts only see announcements published after
--    signup (including previously scheduled notices whose publish_at is still
--    in the future).
CREATE OR REPLACE FUNCTION app.register_account(
  p_subject uuid,
  p_session uuid,
  p_username text,
  p_back uuid,
  p_sleeve uuid,
  p_dice uuid
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  result uuid;
  existing_method text;
  existing_state text;
  authority jsonb;
  owner uuid;
  coin uuid;
  inventory uuid;
  operation uuid;
  user_email text;
  email_hash text := NULL;
BEGIN
  SELECT u.email INTO user_email
  FROM auth.users u
  WHERE u.id = p_subject
  FOR KEY SHARE;
  IF NOT FOUND THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'Auth subject unavailable';
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('signup:' || p_subject::text, 0));

  SELECT id, sign_in_method, state INTO result, existing_method, existing_state
  FROM app.account
  WHERE auth_subject = p_subject
  FOR UPDATE;

  authority := app.read_auth_session_authority(p_subject, p_session);
  IF authority IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '28000', MESSAGE = 'verified live Auth authority required';
  END IF;

  IF result IS NOT NULL THEN
    IF existing_method IS DISTINCT FROM authority->>'method' OR existing_state <> 'active' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'account method or lifecycle does not permit registration';
    END IF;
    RETURN result;
  END IF;

  IF user_email IS NOT NULL AND btrim(user_email) <> '' THEN
    IF app.email_domain_is_disposable(user_email) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'disposable email domains are not permitted';
    END IF;
    email_hash := encode(sha256(convert_to(app.normalize_email(user_email), 'UTF8')), 'hex');
    IF EXISTS (
      SELECT 1 FROM app.account a
      WHERE a.normalized_email_hash = email_hash
        AND a.state IN ('active', 'deletion_pending')
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '23505', MESSAGE = 'an account already exists for this email address';
    END IF;
  END IF;

  IF NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_back AND kind = 'back' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_sleeve AND kind = 'sleeve' AND state = 'active' AND is_free)
     OR NOT EXISTS (SELECT 1 FROM app.cosmetic WHERE id = p_dice AND kind = 'dice' AND state = 'active' AND is_free) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'qualified free cosmetics are not configured';
  END IF;

  INSERT INTO app.account(auth_subject, username, sign_in_method, normalized_email_hash, created_at, state)
  VALUES (p_subject, p_username, authority->>'method', email_hash, clock_timestamp(), 'active')
  RETURNING id INTO result;

  INSERT INTO app.profile(account_id, default_back_id, default_sleeve_id, default_dice_id)
  VALUES (result, p_back, p_sleeve, p_dice);

  INSERT INTO app.asset_owner(account_id, state)
  VALUES (result, 'active')
  RETURNING id INTO owner;

  INSERT INTO app.asset_definition(kind, currency_key)
  VALUES ('coin', 'coin')
  ON CONFLICT (currency_key) DO NOTHING;

  SELECT id INTO STRICT coin
  FROM app.asset_definition
  WHERE kind = 'coin' AND currency_key = 'coin';

  inventory := app.ensure_inventory(owner, coin);

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('signup', result::text, 'signup', result, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  -- Staged signup coins: 4,500 on Day 0 + 10,000 across the unified welcome-v2 Milestone.
  INSERT INTO app.ledger_posting(operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref)
  VALUES (operation, inventory, 'credit', 4500, 'signup', result::text);

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

  INSERT INTO app.cosmetic_grant(account_id, cosmetic_id, source_kind, state)
  SELECT result, id, 'free', 'active'
  FROM app.cosmetic
  WHERE is_free AND state = 'active';

  PERFORM app.ensure_account_quests(result);
  PERFORM app.ensure_account_milestones(result);

  -- Mark already-published system announcements seen so brand-new accounts
  -- do not receive prior changelog/format-update modals on first join.
  INSERT INTO app.system_announcement_seen(account_id, announcement_id)
  SELECT result, id
  FROM app.system_announcement
  WHERE publish_at <= statement_timestamp()
  ON CONFLICT DO NOTHING;

  RETURN result;
END $$;

-- 2. Avoid assigning overlapping daily quests of the same objective family
--    (`fact_kind`), e.g. two "Play N lands" quests at once.
--    Prefers a distinct `fact_kind` (weighted 75/25 between 500 and 750 coins)
--    before falling back to distinct `definition_id` when the player already
--    holds every available `fact_kind`.
CREATE OR REPLACE FUNCTION app.pick_daily_quest_definition(
  p_actor uuid,
  p_exclude_ids uuid[] DEFAULT '{}'::uuid[]
) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  desired_reward numeric;
  excluded_ids uuid[] := coalesce(p_exclude_ids, '{}'::uuid[]);
  held_fact_kinds text[];
  picked uuid;
BEGIN
  desired_reward := CASE WHEN random() < 0.75 THEN 500 ELSE 750 END;

  SELECT coalesce(array_agg(DISTINCT fk), '{}'::text[]) INTO held_fact_kinds
  FROM (
    SELECT d.fact_kind AS fk
    FROM app.quest_assignment q
    JOIN app.quest_definition_revision d ON d.id = q.definition_id
    WHERE q.account_id = p_actor
      AND q.completed_at IS NULL
      AND q.replaced_by_id IS NULL
      AND d.fact_kind IS NOT NULL
    UNION
    SELECT d.fact_kind AS fk
    FROM app.quest_definition_revision d
    WHERE d.id = ANY(excluded_ids)
      AND d.fact_kind IS NOT NULL
  ) used_kinds;

  -- Tier 1: desired reward tier AND distinct fact_kind.
  SELECT d.id INTO picked
  FROM app.quest_definition_revision d
  WHERE d.reroll_enabled = true
    AND d.fact_kind IS NOT NULL
    AND d.fact_schema_revision IS NOT NULL
    AND d.objective_qualification_ref IS NOT NULL
    AND d.reward_coins = desired_reward
    AND NOT (d.id = ANY(excluded_ids))
    AND NOT (d.fact_kind = ANY(held_fact_kinds))
    AND NOT EXISTS (
      SELECT 1
      FROM app.quest_assignment q
      WHERE q.account_id = p_actor
        AND q.definition_id = d.id
        AND q.completed_at IS NULL
        AND q.replaced_by_id IS NULL
    )
  ORDER BY gen_random_uuid()
  LIMIT 1;

  -- Tier 2: any reward tier with a distinct fact_kind.
  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
      AND NOT (d.id = ANY(excluded_ids))
      AND NOT (d.fact_kind = ANY(held_fact_kinds))
      AND NOT EXISTS (
        SELECT 1
        FROM app.quest_assignment q
        WHERE q.account_id = p_actor
          AND q.definition_id = d.id
          AND q.completed_at IS NULL
          AND q.replaced_by_id IS NULL
      )
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  -- Tier 3: all fact_kinds are already active; prefer desired reward and distinct definition_id.
  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
      AND d.reward_coins = desired_reward
      AND NOT (d.id = ANY(excluded_ids))
      AND NOT EXISTS (
        SELECT 1
        FROM app.quest_assignment q
        WHERE q.account_id = p_actor
          AND q.definition_id = d.id
          AND q.completed_at IS NULL
          AND q.replaced_by_id IS NULL
      )
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  -- Tier 4: any distinct definition_id not currently held or excluded.
  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
      AND NOT (d.id = ANY(excluded_ids))
      AND NOT EXISTS (
        SELECT 1
        FROM app.quest_assignment q
        WHERE q.account_id = p_actor
          AND q.definition_id = d.id
          AND q.completed_at IS NULL
          AND q.replaced_by_id IS NULL
      )
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  -- Tier 5: ultimate fallback if every enabled definition is already active.
  IF picked IS NULL THEN
    SELECT d.id INTO picked
    FROM app.quest_definition_revision d
    WHERE d.reroll_enabled = true
      AND d.fact_kind IS NOT NULL
      AND d.fact_schema_revision IS NOT NULL
      AND d.objective_qualification_ref IS NOT NULL
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  RETURN picked;
END $$;

-- 3. Prefer a distinct `fact_kind` (not matching the replaced quest or any
--    other active quest) during quest rerolls before falling back to any
--    different `definition_key`.
CREATE OR REPLACE FUNCTION app.reroll_quest_command(
  p_subject uuid,
  p_session uuid,
  p_request uuid,
  p_assignment uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  player app.account;
  receipt app.command_receipt;
  previous app.quest_assignment;
  selected uuid;
  source_day text;
  other_fact_kinds text[];
  other_definition_ids uuid[];
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'quest reroll requires read committed retry';
  END IF;
  player := app.lock_session_account(p_subject, p_session);
  IF p_request IS NULL OR p_assignment IS NULL OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_request, p_assignment) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;
  receipt := app.begin_account_command(player.id, p_request, 'quest_reroll_intent_v1', p_assignment::text, jsonb_build_object('assignmentId', p_assignment));
  IF receipt.state <> 'pending' THEN
    RETURN receipt.response_payload;
  END IF;
  IF player.state <> 'active' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO previous
  FROM app.quest_assignment
  WHERE id = p_assignment AND account_id = player.id
  FOR NO KEY UPDATE;
  IF previous.id IS NULL OR previous.completed_at IS NOT NULL OR previous.replaced_by_id IS NOT NULL THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('assignment', 'unavailable'));
  END IF;
  source_day := to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD');

  SELECT
    coalesce(array_agg(DISTINCT d.fact_kind) FILTER (WHERE d.fact_kind IS NOT NULL), '{}'::text[]),
    coalesce(array_agg(DISTINCT q.definition_id), '{}'::uuid[])
  INTO other_fact_kinds, other_definition_ids
  FROM app.quest_assignment q
  JOIN app.quest_definition_revision d ON d.id = q.definition_id
  WHERE q.account_id = player.id
    AND q.id <> previous.id
    AND q.completed_at IS NULL
    AND q.replaced_by_id IS NULL;

  -- Tier 1: distinct fact_kind from both the replaced quest and all other active quests.
  SELECT candidate.id INTO selected
  FROM app.quest_definition_revision candidate
  JOIN app.quest_definition_revision original ON original.id = previous.definition_id
  WHERE candidate.reroll_enabled
    AND candidate.fact_kind IS NOT NULL
    AND candidate.fact_schema_revision IS NOT NULL
    AND candidate.objective_qualification_ref IS NOT NULL
    AND candidate.definition_key <> original.definition_key
    AND candidate.fact_kind IS DISTINCT FROM original.fact_kind
    AND NOT (candidate.fact_kind = ANY(other_fact_kinds))
  ORDER BY gen_random_uuid()
  LIMIT 1;

  -- Tier 2: distinct fact_kind from the replaced quest, distinct definition_id from other active quests.
  IF selected IS NULL THEN
    SELECT candidate.id INTO selected
    FROM app.quest_definition_revision candidate
    JOIN app.quest_definition_revision original ON original.id = previous.definition_id
    WHERE candidate.reroll_enabled
      AND candidate.fact_kind IS NOT NULL
      AND candidate.fact_schema_revision IS NOT NULL
      AND candidate.objective_qualification_ref IS NOT NULL
      AND candidate.definition_key <> original.definition_key
      AND candidate.fact_kind IS DISTINCT FROM original.fact_kind
      AND NOT (candidate.id = ANY(other_definition_ids))
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  -- Tier 3: different definition_key and distinct definition_id from other active quests.
  IF selected IS NULL THEN
    SELECT candidate.id INTO selected
    FROM app.quest_definition_revision candidate
    JOIN app.quest_definition_revision original ON original.id = previous.definition_id
    WHERE candidate.reroll_enabled
      AND candidate.fact_kind IS NOT NULL
      AND candidate.fact_schema_revision IS NOT NULL
      AND candidate.objective_qualification_ref IS NOT NULL
      AND candidate.definition_key <> original.definition_key
      AND NOT (candidate.id = ANY(other_definition_ids))
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  -- Tier 4: fallback to any enabled definition with a different definition_key.
  IF selected IS NULL THEN
    SELECT candidate.id INTO selected
    FROM app.quest_definition_revision candidate
    JOIN app.quest_definition_revision original ON original.id = previous.definition_id
    WHERE candidate.reroll_enabled
      AND candidate.fact_kind IS NOT NULL
      AND candidate.fact_schema_revision IS NOT NULL
      AND candidate.objective_qualification_ref IS NOT NULL
      AND candidate.definition_key <> original.definition_key
    ORDER BY gen_random_uuid()
    LIMIT 1;
  END IF;

  IF selected IS NULL THEN
    RAISE EXCEPTION USING ERRCODE = '55000', MESSAGE = 'quest reroll selection unavailable';
  END IF;
  UPDATE app.command_receipt
  SET normalized_source = jsonb_build_object('version', 'quest-reroll-equal-v1', 'definitionId', selected, 'day', source_day)
  WHERE id = receipt.id;
  RETURN app.apply_quest_reroll(receipt.id, player.id, p_assignment, selected, source_day);
EXCEPTION
  WHEN invalid_authorization_specification THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('session', 'unauthorized'));
  WHEN check_violation THEN
    IF SQLERRM = 'request identity was used for different command terms' THEN
      RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'conflict'));
    END IF;
    RAISE;
END $$;

COMMIT;
