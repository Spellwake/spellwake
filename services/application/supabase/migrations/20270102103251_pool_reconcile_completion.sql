BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- Install after all invalidators. A matching row with a NULL cursor means
-- complete, including an empty pool. Legacy rule-only pins restart once.
ALTER TABLE app.ai_pool_reconcile_checkpoint ALTER COLUMN last_deck DROP NOT NULL;
CREATE FUNCTION app.ai_pool_generation()
RETURNS numeric LANGUAGE sql STABLE SECURITY INVOKER SET search_path = '' AS $$
  SELECT coalesce(sum(generation),0) FROM app.read_generation
  WHERE scope='ai_pool' AND owner_id IS NULL
$$;
REVOKE ALL ON FUNCTION app.ai_pool_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE OR REPLACE FUNCTION app.reconcile_ai_system_pool_legality_page(p_commander_legality uuid,p_after uuid,p_limit integer)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET lock_timeout = '2s' AS $$
DECLARE
  decks uuid[];
  checkpoint uuid;
  pinned jsonb;
  current_rules jsonb;
  current_pin jsonb;
  pool_generation numeric;
  published integer := 0;
BEGIN
  IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 32 THEN
    RAISE EXCEPTION 'invalid reconciliation limit' USING ERRCODE = '22023';
  END IF;
  IF NOT pg_try_advisory_xact_lock(183025276,1) THEN
    RAISE EXCEPTION 'pool reconciliation busy' USING ERRCODE = '55P03';
  END IF;
  SELECT app.ai_pool_rule_version(p_commander_legality),app.ai_pool_generation()
    INTO current_rules,pool_generation;
  current_pin := jsonb_build_array(current_rules,pool_generation);
  SELECT last_deck,rule_version INTO checkpoint,pinned FROM app.ai_pool_reconcile_checkpoint WHERE singleton;
  IF p_after IS NOT NULL AND (checkpoint IS DISTINCT FROM p_after OR pinned IS DISTINCT FROM current_pin) THEN
    RAISE EXCEPTION 'pool checkpoint changed' USING ERRCODE = '40001';
  END IF;
  IF pinned IS DISTINCT FROM current_pin THEN
    checkpoint := NULL;
  ELSIF checkpoint IS NULL THEN
    RETURN jsonb_build_object('nextCursor',NULL,'skipped',true);
  END IF;

  -- Bound every phase, including publishing, locking and cleanup, to the
  -- requested page. Fail on contention instead of waiting with other locks.
  SELECT array_agg(page.deck_id ORDER BY page.deck_id) INTO decks FROM (
    SELECT e.deck_id FROM app.ai_system_pool_entry e JOIN app.deck d ON d.id=e.deck_id
    -- The two reconciliation reasons are durable eligibility markers.
    -- Include them after a restart and on later runs, never manual disables.
    WHERE (e.active OR (e.legality_revision_id IS NOT NULL AND
           e.deactivation_reason IN ('stage2_card_disabled','legality_revision_pruned')))
      AND (checkpoint IS NULL OR e.deck_id>checkpoint)
    ORDER BY e.deck_id LIMIT p_limit FOR UPDATE OF e NOWAIT FOR SHARE OF d NOWAIT
  ) page;
  IF decks IS NOT NULL THEN
    INSERT INTO app.ai_pool_reconcile_stage
      SELECT e.* FROM app.ai_system_pool_entry e WHERE e.deck_id=ANY(decks);
    -- Reconsider a disabled deck only in the private page. The existing
    -- checks operate on active candidates and stamp a revision only after
    -- validating the format. Clear the old stamp so missing/empty rules
    -- cannot accidentally reactivate a deck using its previous approval.
    UPDATE app.ai_pool_reconcile_stage
      SET active=true,stage2_verified=true,deactivation_reason=NULL,legality_revision_id=NULL
      WHERE deck_id=ANY(decks) AND NOT active;
    PERFORM app.reconcile_ai_pool_page(p_commander_legality,decks);
    UPDATE app.ai_system_pool_entry e
      SET active=s.active,stage2_verified=s.stage2_verified,deactivation_reason=s.deactivation_reason,
          legality_revision_id=s.legality_revision_id,points_total=s.points_total,
          game_changer_count=s.game_changer_count,commander_bracket=s.commander_bracket,
          tier=s.tier,updated_at=s.updated_at
      FROM app.ai_pool_reconcile_stage s
      WHERE e.deck_id=s.deck_id AND s.deck_id=ANY(decks)
        AND (e.active OR (s.active AND s.legality_revision_id IS NOT NULL))
        AND (e.active,e.stage2_verified,e.deactivation_reason,e.legality_revision_id,e.points_total,
         e.game_changer_count,e.commander_bracket,e.tier) IS DISTINCT FROM
        (s.active,s.stage2_verified,s.deactivation_reason,s.legality_revision_id,s.points_total,
         s.game_changer_count,s.commander_bracket,s.tier);
    GET DIAGNOSTICS published = ROW_COUNT;
    DELETE FROM app.ai_pool_reconcile_stage WHERE deck_id=ANY(decks);
    checkpoint := decks[cardinality(decks)];
  END IF;
  -- Each changed row above fires pool_inputs exactly once. Advance only by
  -- our own writes. Adopting the latest value could swallow a concurrent edit
  -- behind the cursor. A commit after this check invalidates the next call.
  pool_generation := pool_generation + published;
  IF app.ai_pool_rule_version(p_commander_legality) IS DISTINCT FROM current_rules
     OR app.ai_pool_generation() <> pool_generation THEN
    RAISE EXCEPTION 'pool inputs changed during reconciliation' USING ERRCODE = '40001';
  END IF;
  IF cardinality(decks) IS DISTINCT FROM p_limit THEN checkpoint := NULL; END IF;
  INSERT INTO app.ai_pool_reconcile_checkpoint(singleton,last_deck,rule_version)
    VALUES(true,checkpoint,jsonb_build_array(current_rules,pool_generation))
    ON CONFLICT(singleton) DO UPDATE SET last_deck=excluded.last_deck,rule_version=excluded.rule_version;
  RETURN jsonb_build_object('nextCursor',checkpoint);
END $$;
REVOKE ALL ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer)
  FROM PUBLIC,anon,authenticated,service_role,supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.reconcile_ai_system_pool_legality_page(uuid,uuid,integer) TO service_role;
COMMIT;
