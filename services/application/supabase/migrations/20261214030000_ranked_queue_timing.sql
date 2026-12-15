-- Leave historical searches unmeasured. Never infer a wait from a deck's age.
ALTER TABLE app.queue_entry
  ADD COLUMN queued_at timestamptz,
  ADD COLUMN search_ended_at timestamptz,
  ADD COLUMN search_structure text,
  ADD COLUMN search_seats smallint,
  ADD CONSTRAINT ranked_queue_clock_order CHECK (
    search_ended_at IS NULL OR (queued_at IS NOT NULL AND search_ended_at >= queued_at)
  );

-- Only normalized choices from the accepted intent determine a queue's shape.
-- Mixed alternatives have no single comparable population.
CREATE FUNCTION app.stamp_ranked_queue_timing() RETURNS trigger
LANGUAGE plpgsql SET search_path = '' AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.state = 'queued' AND NEW.intent_receipt_id IS NOT NULL THEN
      NEW.queued_at := statement_timestamp();
      SELECT min(c->>'structure'), min((c->>'seatCount')::smallint)
      INTO NEW.search_structure, NEW.search_seats
      FROM jsonb_array_elements(NEW.preferences->'choices') choice
      CROSS JOIN LATERAL (SELECT choice->'configuration' AS c) normalized
      HAVING count(DISTINCT (c->>'structure', c->>'seatCount')) = 1;
    END IF;
  ELSIF OLD.state = 'queued' AND NEW.state IN ('claimed','canceled') AND OLD.queued_at IS NOT NULL THEN
    -- Claim is the end of matchmaking. Readying seats and loading the table
    -- must not inflate future estimates or change a previously observed wait.
    NEW.search_ended_at := greatest(OLD.queued_at, statement_timestamp());
  END IF;
  RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION app.stamp_ranked_queue_timing() FROM PUBLIC, anon, authenticated, service_role;
CREATE TRIGGER stamp_ranked_queue_timing BEFORE INSERT OR UPDATE OF state ON app.queue_entry
  FOR EACH ROW WHEN (NEW.competitive AND NEW.mode = 'collection')
  EXECUTE FUNCTION app.stamp_ranked_queue_timing();

CREATE INDEX ranked_queue_recent_waits ON app.queue_entry
  (format_id, search_structure, search_seats, search_ended_at DESC, id)
  WHERE competitive AND search_ended_at IS NOT NULL;

-- The caller must own a currently searching ranked entry. Never expose other
-- players' identities, individual timestamps, counts, or arbitrary queue probes.
CREATE FUNCTION app.read_ranked_queue_timing(p_entry uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  current_search app.queue_entry;
  estimate jsonb;
BEGIN
  SELECT * INTO current_search FROM app.queue_entry
    WHERE id = p_entry AND account_id = app.current_account_id()
      AND competitive AND mode = 'collection' AND state = 'queued' AND queued_at IS NOT NULL;
  IF NOT FOUND THEN RETURN NULL; END IF;

  WITH recent AS (
    SELECT claimed_room_id, search_ended_at,
      extract(epoch FROM search_ended_at - queued_at) AS seconds
    FROM app.queue_entry
    WHERE competitive AND format_id = current_search.format_id
      AND search_structure = current_search.search_structure
      AND search_seats = current_search.search_seats
      AND search_ended_at >= statement_timestamp() - interval '2 hours'
    ORDER BY search_ended_at DESC, id
    LIMIT 200
  ), sample AS (
    -- Cancellations count against confidence, never as fast matches.
    SELECT percentile_cont(ARRAY[0.2,0.5,0.8]) WITHIN GROUP (ORDER BY seconds)
      FILTER (WHERE claimed_room_id IS NOT NULL) AS p
    FROM recent
    HAVING count(DISTINCT claimed_room_id) >= 10
       AND count(claimed_room_id) >= 20
       AND count(claimed_room_id) * 4 >= count(*) * 3
       AND max(search_ended_at) FILTER (WHERE claimed_room_id IS NOT NULL)
           >= statement_timestamp() - interval '15 minutes'
  )
  SELECT jsonb_build_object(
    'lowSeconds', floor(p[1] / 5)::integer * 5,
    'highSeconds', greatest(5, ceil(p[3] / 5)::integer * 5)
  ) INTO estimate FROM sample
  WHERE p[3] <= 300 AND p[3] <= 3 * p[2] + 15;

  RETURN jsonb_build_object(
    'elapsedSeconds', greatest(0, floor(extract(epoch FROM statement_timestamp() - current_search.queued_at)))::bigint,
    'structure', current_search.search_structure,
    'seats', current_search.search_seats,
    'estimate', estimate
  );
END $$;
REVOKE ALL ON FUNCTION app.read_ranked_queue_timing(uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_ranked_queue_timing(uuid) TO authenticated;
