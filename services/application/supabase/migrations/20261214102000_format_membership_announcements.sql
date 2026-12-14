-- Compare complete format membership independently of per-card legality. A
-- reprint can stay legal across rotations and a ban is not a set departure.
BEGIN;

CREATE TABLE app.format_announcement_membership (
  format_key text PRIMARY KEY CHECK (format_key IN ('standard','crucible','commander')),
  members jsonb NOT NULL CHECK (jsonb_typeof(members)='object' AND members <> '{}'),
  observed_at timestamptz NOT NULL CHECK (isfinite(observed_at))
);
ALTER TABLE app.format_announcement_membership ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.format_announcement_membership FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.format_announcement_membership
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

-- Seed only known snapshots. Standard establishes its baseline on the first
-- successful calendar check. Never infer Standard sets from surviving reprints.
INSERT INTO app.format_announcement_membership
SELECT 'crucible', jsonb_object_agg(set_code,set_code), statement_timestamp()
FROM app.crucible_active_set HAVING count(*) > 0;
INSERT INTO app.format_announcement_membership
SELECT 'commander', jsonb_object_agg(substr(oracle_ref,17),name), statement_timestamp()
FROM app.card_definition
WHERE is_game_changer AND oracle_ref ~ '^scryfall:oracle:[0-9a-f-]{36}$'
HAVING count(*) > 0 AND count(*) = (
  SELECT game_changer_count FROM app.commander_bracket_manifest ORDER BY published_at DESC,id DESC LIMIT 1
);

-- Keys are Oracle UUIDs for Commander and uppercase set codes otherwise.
-- The read/compare/write and notice share one transaction. The clock is the
-- start of the observation, so slower imports cannot overwrite newer snapshots.
CREATE FUNCTION app.publish_format_membership(
  p_format text, p_members jsonb, p_exited text[], p_observed_at timestamptz
) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  prev app.format_announcement_membership;
  members_now jsonb := p_members;
  removed text;
  added text;
  heading text;
  copy text;
BEGIN
  IF p_format IS NULL OR p_format NOT IN ('standard','crucible','commander')
     OR p_observed_at IS NULL OR NOT isfinite(p_observed_at)
     OR p_members IS NULL OR jsonb_typeof(p_members)<>'object' OR p_members='{}'
     OR p_exited IS NULL OR array_position(p_exited,NULL) IS NOT NULL THEN
    RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='invalid format snapshot';
  END IF;
  IF EXISTS (
    SELECT FROM jsonb_each(p_members)
    WHERE jsonb_typeof(value)<>'string' OR btrim(value #>> '{}')=''
       OR CASE WHEN p_format='commander' THEN key !~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
               ELSE key !~ '^[A-Z0-9]{2,8}$' END
  ) OR p_members ?| p_exited THEN
    RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='invalid format member';
  END IF;

  IF p_format='standard' THEN
    -- The calendar also lists digital-only sets. Only the Spellwake paper
    -- catalogue can introduce sets to the rotation notice.
    SELECT jsonb_object_agg(m.key,m.value) INTO members_now
    FROM jsonb_each(p_members) m
    WHERE EXISTS (SELECT FROM app.card_set s WHERE upper(s.code)=m.key);
    IF members_now IS NULL THEN
      RAISE EXCEPTION USING ERRCODE='22023', MESSAGE='no Standard paper sets';
    END IF;
  END IF;

  INSERT INTO app.format_announcement_membership VALUES(p_format,members_now,p_observed_at)
    ON CONFLICT DO NOTHING;
  SELECT * INTO STRICT prev FROM app.format_announcement_membership
    WHERE format_key=p_format FOR UPDATE;
  IF prev.observed_at >= p_observed_at THEN RETURN false; END IF;

  IF p_format='standard' THEN
    -- Missing, postponed or undated entries never count as exits. Preserve
    -- their identity until the feed explicitly confirms the departure.
    members_now := (prev.members - p_exited) || members_now;
  END IF;
  UPDATE app.format_announcement_membership SET members=members_now,observed_at=p_observed_at
    WHERE format_key=p_format;
  IF prev.members=members_now THEN RETURN false; END IF;

  SELECT string_agg(value, ', ' ORDER BY value,key) INTO removed
    FROM jsonb_each_text(prev.members) WHERE NOT members_now ? key;
  SELECT string_agg(value, ', ' ORDER BY value,key) INTO added
    FROM jsonb_each_text(members_now) WHERE NOT prev.members ? key;

  IF p_format='commander' THEN
    IF removed IS NULL AND added IS NULL THEN RETURN false; END IF;
    heading := 'Commander Game Changers updated';
    copy := concat_ws(E'\n', 'Added — ' || added, 'Removed — ' || removed);
  ELSE
    IF removed IS NULL THEN RETURN false; END IF;
    -- Advance even for muted releases. The existing scheduled publisher owns
    -- the announcement for this transition, irrespective of importer order.
    IF p_format='crucible' AND EXISTS (
      SELECT FROM app.crucible_scheduled_release WHERE kind='season_reveal'
        AND canceled_at IS NULL AND effective_at > prev.observed_at AND effective_at <= p_observed_at
    ) THEN RETURN false; END IF;
    heading := initcap(p_format) || ' has rotated';
    copy := concat_ws(E'\n', 'Rotated out — ' || removed, 'Rotated in — ' || added);
  END IF;

  INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary)
  VALUES ('membership:' || p_format || ':' || gen_random_uuid(),
          CASE WHEN p_format='commander' THEN 'format_update' ELSE 'rotation' END,
          p_format,heading,left(copy,2000));
  RETURN true;
END $$;
REVOKE ALL ON FUNCTION app.publish_format_membership(text,jsonb,text[],timestamptz)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.publish_format_membership(text,jsonb,text[],timestamptz) TO service_role;

-- Changes in list size are covered by Oracle identity comparison too.
CREATE OR REPLACE FUNCTION app.announce_commander_manifest() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE previous text[];
BEGIN
  SELECT permanent_fast_mana_card_names INTO previous FROM app.commander_bracket_manifest
    WHERE id <> NEW.id ORDER BY published_at DESC,id DESC LIMIT 1;
  IF FOUND AND NOT (previous @> NEW.permanent_fast_mana_card_names
                    AND previous <@ NEW.permanent_fast_mana_card_names) THEN
    INSERT INTO app.system_announcement(event_key,kind,format_key,title,summary)
    VALUES ('commander:' || NEW.id, 'format_update', 'commander', 'Commander brackets updated',
      'The permanent fast mana list changed. Check the bracket on your Commander decks before your next game.');
  END IF;
  RETURN NULL;
END $$;

-- Retire the old size heuristic while preserving the ban/restriction diff.
DO $patch$
DECLARE
  src text := pg_get_functiondef('app.announce_legality_changes(uuid,text[])'::regprocedure);
  first_marker integer := strpos(src, '-- Ignore individual catalogue corrections');
  last_marker integer := strpos(src, 'IF changes IS NOT NULL THEN');
  marker text := 'PERFORM app.announce_legality_changes(v_target_rev,ARRAY[''crucible'']);';
BEGIN
  IF first_marker=0 OR last_marker<=first_marker THEN RAISE EXCEPTION 'rotation diff hook missing'; END IF;
  src := left(src,first_marker-1) || substr(src,last_marker);
  EXECUTE replace(src,'  departures integer;', '');

  -- The fast Crucible publisher also runs without a full Scryfall import.
  src := pg_get_functiondef('app.publish_crucible_legality(text,text[],text[])'::regprocedure);
  IF strpos(src,marker)=0 THEN RAISE EXCEPTION 'Crucible publication hook missing'; END IF;
  EXECUTE replace(src,marker,marker || $hook$
  IF cardinality(v_upper_sets)>0 THEN
    PERFORM app.publish_format_membership('crucible',
      (SELECT jsonb_object_agg(set_code,set_code) FROM app.crucible_active_set),
      ARRAY[]::text[],statement_timestamp());
  END IF;
  $hook$);
END $patch$;
COMMIT;
