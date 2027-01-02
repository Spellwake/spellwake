BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

-- A generation is the sum of all committed increments for a scope. No writer
-- waits on a shard while holding a catalogue, owner or game lock. The initial
-- snapshot starts at zero, so installation needs no backfill.
CREATE TABLE app.read_generation (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  scope text NOT NULL,
  owner_id uuid,
  generation bigint NOT NULL
);
CREATE INDEX read_generation_scope ON app.read_generation(scope, owner_id);
ALTER TABLE app.read_generation ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.read_generation FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.read_generation FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE FUNCTION app.bump_read_generation(p_scope text, p_owner uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  UPDATE app.read_generation SET generation = generation + 1 WHERE id = (
    SELECT id FROM app.read_generation WHERE scope = p_scope
      AND (owner_id = p_owner OR (p_owner IS NULL AND owner_id IS NULL))
    LIMIT 1 FOR UPDATE SKIP LOCKED
  );
  IF NOT FOUND THEN
    INSERT INTO app.read_generation(scope, owner_id, generation) VALUES (p_scope, p_owner, 1);
  END IF;
END $$;

CREATE FUNCTION app.advance_read_generation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
BEGIN
  IF TG_LEVEL = 'STATEMENT' THEN
    PERFORM app.bump_read_generation(TG_ARGV[0], NULL);
  ELSE
    IF TG_OP <> 'DELETE' AND NEW.account_id IS NOT NULL THEN
      PERFORM app.bump_read_generation(TG_ARGV[0], NEW.account_id);
    END IF;
    IF TG_OP <> 'INSERT' AND OLD.account_id IS NOT NULL AND
        (TG_OP = 'DELETE' OR OLD.account_id IS DISTINCT FROM NEW.account_id) THEN
      PERFORM app.bump_read_generation(TG_ARGV[0], OLD.account_id);
    END IF;
  END IF;
  RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION app.bump_read_generation(text,uuid), app.advance_read_generation()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

CREATE TABLE app.supply_product_projection (
  pool_id uuid PRIMARY KEY,
  inputs jsonb NOT NULL,
  products jsonb NOT NULL
);
ALTER TABLE app.supply_product_projection ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.supply_product_projection FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.supply_product_projection FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
