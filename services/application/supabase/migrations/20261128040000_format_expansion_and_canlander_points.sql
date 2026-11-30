-- Expand official paper formats (7 Scryfall-native + pre-fire-modern + canadian-highlander),
-- add Game Changer & Universes Beyond catalogue metadata columns, update catalogue validation
-- and final publication to persist them, add immutable versioned Canadian Highlander point
-- manifests bound to legality_revision_id, and enforce Canlander rules inside the latest
-- app.accept_match_decks (preserving custom-card isolation and share_host_decks).
BEGIN;

-- 1. Seed expanded paper formats (Zero-Alchemy: never seed alchemy/historic/timeless/brawl).
INSERT INTO app.format (key, name, next_competitive_sequence, last_ranked_sequence)
VALUES
  ('pauper', 'Pauper', 1, 0),
  ('premodern', 'Premodern', 1, 0),
  ('predh', 'PreDH', 1, 0),
  ('paupercommander', 'Pauper Commander', 1, 0),
  ('duel', 'Duel Commander', 1, 0),
  ('oldschool', 'Old School 93/94', 1, 0),
  ('oathbreaker', 'Oathbreaker', 1, 0),
  ('pre-fire-modern', 'Pre-FIRE Modern', 1, 0),
  ('canadian-highlander', 'Canadian Highlander', 1, 0)
ON CONFLICT (key) DO NOTHING;

-- 2. Additive catalogue metadata columns for Commander Game Changers and Universes Beyond.
ALTER TABLE app.card_definition
  ADD COLUMN IF NOT EXISTS is_game_changer boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS ub_only_oracle boolean NOT NULL DEFAULT false;

ALTER TABLE app.printing
  ADD COLUMN IF NOT EXISTS is_universes_beyond boolean NOT NULL DEFAULT false;

GRANT SELECT (is_game_changer, ub_only_oracle) ON app.card_definition TO authenticated;
GRANT SELECT (is_universes_beyond) ON app.printing TO authenticated;

-- 3. Allow optional boolean gameChanger and isUniversesBeyond keys in catalogue staging and
--    persist them during finish_catalogue_publication (preserving all existing invariants).
CREATE OR REPLACE FUNCTION app.validate_catalogue_metadata(p_record jsonb) RETURNS void
LANGUAGE plpgsql IMMUTABLE SET search_path = '' AS $$
DECLARE
  key text;
  identity uuid;
  finishes jsonb;
BEGIN
  IF jsonb_typeof(p_record) IS DISTINCT FROM 'object'
    OR NOT p_record ?& ARRAY['externalPrintingRef','oracleRef','name','set','collectorNumber','language','rarity','finishes','layout','faceNames']
    OR p_record - ARRAY['externalPrintingRef','oracleRef','name','set','collectorNumber','language','rarity','finishes','layout','faceNames','gameChanger','isUniversesBeyond'] <> '{}'
    OR (p_record ? 'gameChanger' AND jsonb_typeof(p_record->'gameChanger') IS DISTINCT FROM 'boolean')
    OR (p_record ? 'isUniversesBeyond' AND jsonb_typeof(p_record->'isUniversesBeyond') IS DISTINCT FROM 'boolean')
    OR jsonb_typeof(p_record->'set') IS DISTINCT FROM 'object'
    OR NOT (p_record->'set') ?& ARRAY['externalRef','name','code']
    OR (p_record->'set') - ARRAY['externalRef','name','code'] <> '{}' THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid catalogue metadata shape';
  END IF;
  FOREACH key IN ARRAY ARRAY['externalPrintingRef','oracleRef'] LOOP
    identity := (p_record->>key)::uuid;
    IF identity IS NULL OR identity = '00000000-0000-0000-0000-000000000000'::uuid OR identity::text <> p_record->>key THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'canonical catalogue identity required';
    END IF;
  END LOOP;
  identity := (p_record->'set'->>'externalRef')::uuid;
  IF identity IS NULL OR identity = '00000000-0000-0000-0000-000000000000'::uuid OR identity::text <> p_record->'set'->>'externalRef'
    OR jsonb_typeof(p_record->'name') IS DISTINCT FROM 'string' OR length(p_record->>'name') NOT BETWEEN 1 AND 1024
    OR jsonb_typeof(p_record->'collectorNumber') IS DISTINCT FROM 'string' OR length(p_record->>'collectorNumber') NOT BETWEEN 1 AND 128
    OR jsonb_typeof(p_record->'language') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->>'language' ~ '^[A-Za-z0-9_-]{1,16}$', false)
    OR jsonb_typeof(p_record->'rarity') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->>'rarity' ~ '^[!-~]{1,64}$', false)
    OR jsonb_typeof(p_record->'layout') IS DISTINCT FROM 'string' OR length(p_record->>'layout') NOT BETWEEN 1 AND 64
    OR jsonb_typeof(p_record->'set'->'name') IS DISTINCT FROM 'string' OR length(p_record->'set'->>'name') NOT BETWEEN 1 AND 1024
    OR jsonb_typeof(p_record->'set'->'code') IS DISTINCT FROM 'string' OR NOT coalesce(p_record->'set'->>'code' ~ '^[A-Za-z0-9]{1,16}$', false)
    OR jsonb_typeof(p_record->'faceNames') IS DISTINCT FROM 'array' OR jsonb_array_length(p_record->'faceNames') NOT BETWEEN 1 AND 16
    OR EXISTS(SELECT 1 FROM jsonb_array_elements(p_record->'faceNames') face WHERE jsonb_typeof(face) <> 'string' OR length(face#>>'{}') NOT BETWEEN 1 AND 1024) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid catalogue labels or identity';
  END IF;
  finishes := p_record->'finishes';
  IF jsonb_typeof(finishes) IS DISTINCT FROM 'array' OR jsonb_array_length(finishes) NOT BETWEEN 1 AND 3
    OR EXISTS(SELECT 1 FROM jsonb_array_elements(finishes) finish WHERE jsonb_typeof(finish) <> 'string' OR finish#>>'{}' NOT IN ('nonfoil','foil','etched'))
    OR (SELECT count(DISTINCT finish) FROM jsonb_array_elements(finishes) finish) <> jsonb_array_length(finishes) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'distinct supported source finishes required';
  END IF;
END $$;

CREATE OR REPLACE FUNCTION app.finish_catalogue_publication(p_publication uuid) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' SET statement_timeout = '55s' AS $$
DECLARE
  publication app.command_receipt;
  terms jsonb;
  total bigint;
  printings bigint;
  definitions bigint;
  sets bigint;
  unpublished uuid[];
  commander_subset boolean;
BEGIN
  PERFORM pg_advisory_xact_lock(hashtextextended('spellwake:catalogue-publication', 0));
  SELECT * INTO STRICT publication
  FROM app.command_receipt
  WHERE id = p_publication
    AND principal_key = 'cataloguer:scryfall-metadata-v1'
    AND scope = 'catalogue_source'
  FOR UPDATE;
  IF publication.state = 'accepted' THEN RETURN publication.id; END IF;
  IF publication.state <> 'pending' THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue publication cannot finish';
  END IF;
  terms := publication.result_ref::jsonb;
  commander_subset := publication.request_ref = 'sha256:212faafc74b0c9305381f00c91021d089e9d17a602ea86f14890e4610ad4062c:scryfall-catalogue-metadata-v1:commander-pilot:sha256:0a48b1be271b981739d4a0858ab61c54fce785d3868591acaab20801a0a79feb';
  IF (SELECT count(*) FROM app.command_receipt
      WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
        AND scope = 'catalogue_batch'
        AND target_ref = p_publication::text
        AND state = 'accepted') <> (terms->>'batchCount')::bigint THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue batches are incomplete';
  END IF;

  CREATE TEMP TABLE spellwake_catalogue_release_records ON COMMIT DROP AS
  SELECT r.definition_id, item metadata
  FROM app.card_definition_revision r
  CROSS JOIN jsonb_array_elements(r.source_metadata->'records') item
  WHERE r.catalogue_receipt_id = p_publication;
  CREATE UNIQUE INDEX ON spellwake_catalogue_release_records((metadata->>'externalPrintingRef'));

  SELECT count(*), coalesce(sum(jsonb_array_length(metadata->'finishes')), 0),
         count(DISTINCT definition_id), count(DISTINCT metadata->'set'->>'externalRef')
  INTO total, printings, definitions, sets
  FROM pg_temp.spellwake_catalogue_release_records;
  IF total <> (terms->>'supportedRecords')::bigint
    OR printings <> (terms->>'printingCount')::bigint
    OR definitions <> (terms->>'definitionCount')::bigint
    OR sets <> (terms->>'setCount')::bigint
    OR EXISTS(SELECT 1 FROM pg_temp.spellwake_catalogue_release_records
              GROUP BY metadata->'set'->>'externalRef'
              HAVING count(DISTINCT metadata->'set') <> 1) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue projection coverage or set identity differs';
  END IF;

  IF commander_subset THEN
    IF EXISTS(SELECT 1 FROM app.card_definition d JOIN app.command_receipt prior ON prior.id = d.catalogue_receipt_id
              JOIN app.card_definition_revision staged ON staged.definition_id = d.id AND staged.catalogue_receipt_id = p_publication
              WHERE prior.state = 'accepted')
      OR EXISTS(SELECT 1 FROM app.card_set s JOIN app.command_receipt prior ON prior.id = s.catalogue_receipt_id
                JOIN pg_temp.spellwake_catalogue_release_records record ON record.metadata->'set'->>'externalRef' = s.external_set_ref
                WHERE prior.state = 'accepted' AND (s.name, s.code) IS DISTINCT FROM (record.metadata->'set'->>'name', record.metadata->'set'->>'code'))
      OR EXISTS(SELECT 1 FROM pg_temp.spellwake_catalogue_release_records record
                JOIN app.printing p ON p.external_printing_ref = record.metadata->>'externalPrintingRef'
                JOIN app.command_receipt prior ON prior.id = p.catalogue_receipt_id
                WHERE prior.state = 'accepted' AND (p.rarity, p.collector_number, p.language) IS DISTINCT FROM (record.metadata->>'rarity', record.metadata->>'collectorNumber', record.metadata->>'language')) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'Commander catalogue subset conflicts with accepted metadata';
    END IF;
  ELSIF EXISTS(SELECT 1 FROM app.card_definition d JOIN app.command_receipt prior ON prior.id = d.catalogue_receipt_id
               JOIN app.card_definition_revision staged ON staged.definition_id = d.id AND staged.catalogue_receipt_id = p_publication
               WHERE prior.state = 'accepted' AND (prior.result_ref::jsonb->>'sourceUpdatedAt')::timestamptz >= (terms->>'sourceUpdatedAt')::timestamptz)
    OR EXISTS(SELECT 1 FROM app.card_set s JOIN app.command_receipt prior ON prior.id = s.catalogue_receipt_id
              JOIN pg_temp.spellwake_catalogue_release_records record ON record.metadata->'set'->>'externalRef' = s.external_set_ref
              WHERE prior.state = 'accepted' AND (prior.result_ref::jsonb->>'sourceUpdatedAt')::timestamptz >= (terms->>'sourceUpdatedAt')::timestamptz) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'catalogue source does not advance current metadata';
  END IF;

  IF (SELECT count(*) FROM pg_temp.spellwake_catalogue_release_records record
      CROSS JOIN jsonb_array_elements(record.metadata->'finishes') finishes(value)
      JOIN app.printing p ON p.external_printing_ref = record.metadata->>'externalPrintingRef'
                         AND p.finish = (finishes.value#>>'{}')
                         AND p.definition_id = record.definition_id
      JOIN app.card_set s ON s.id = p.set_id
                         AND s.external_set_ref = record.metadata->'set'->>'externalRef') <> printings THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'materialized catalogue identities are incomplete';
  END IF;

  SELECT coalesce(array_agg(id), '{}') INTO unpublished
  FROM app.command_receipt
  WHERE principal_key = 'cataloguer:scryfall-metadata-v1'
    AND scope = 'catalogue_source'
    AND state = 'pending'
    AND id <> p_publication;

  UPDATE app.card_set s
  SET name = source.metadata->>'name',
      code = source.metadata->>'code',
      catalogue_receipt_id = p_publication
  FROM (SELECT DISTINCT metadata->'set' metadata FROM pg_temp.spellwake_catalogue_release_records) source
  WHERE s.external_set_ref = source.metadata->>'externalRef'
    AND ((s.name, s.code) IS DISTINCT FROM (source.metadata->>'name', source.metadata->>'code')
         OR s.catalogue_receipt_id IS NULL
         OR s.catalogue_receipt_id = ANY(unpublished));

  UPDATE app.printing p
  SET rarity = record.metadata->>'rarity',
      collector_number = record.metadata->>'collectorNumber',
      language = record.metadata->>'language',
      is_universes_beyond = coalesce((record.metadata->>'isUniversesBeyond')::boolean, false),
      catalogue_receipt_id = p_publication
  FROM pg_temp.spellwake_catalogue_release_records record
  CROSS JOIN jsonb_array_elements(record.metadata->'finishes') finishes(value)
  WHERE p.external_printing_ref = record.metadata->>'externalPrintingRef'
    AND p.finish = (finishes.value#>>'{}')
    AND ((p.rarity, p.collector_number, p.language, p.is_universes_beyond)
           IS DISTINCT FROM (record.metadata->>'rarity', record.metadata->>'collectorNumber', record.metadata->>'language', coalesce((record.metadata->>'isUniversesBeyond')::boolean, false))
         OR p.catalogue_receipt_id IS NULL
         OR p.catalogue_receipt_id = ANY(unpublished));

  UPDATE app.card_definition d
  SET name = r.source_metadata->'common'->>'name',
      is_game_changer = agg.any_game_changer,
      ub_only_oracle = agg.all_ub,
      catalogue_receipt_id = p_publication
  FROM app.card_definition_revision r
  JOIN (
    SELECT definition_id,
           bool_or(coalesce((metadata->>'gameChanger')::boolean, false)) AS any_game_changer,
           bool_and(coalesce((metadata->>'isUniversesBeyond')::boolean, false)) AS all_ub
    FROM pg_temp.spellwake_catalogue_release_records
    GROUP BY definition_id
  ) agg ON agg.definition_id = r.definition_id
  WHERE r.definition_id = d.id AND r.catalogue_receipt_id = p_publication;

  INSERT INTO app.card_face(definition_revision_id, face_index, name, characteristics_ref)
  SELECT r.id, ordinality - 1, face#>>'{}', r.rules_text_ref || '#face=' || (ordinality - 1)::text
  FROM app.card_definition_revision r
  CROSS JOIN jsonb_array_elements(r.source_metadata->'common'->'faceNames') WITH ORDINALITY faces(face, ordinality)
  WHERE r.catalogue_receipt_id = p_publication;

  UPDATE app.command_receipt
  SET state = 'accepted',
      response_payload = jsonb_build_object('status', 'success', 'data', jsonb_build_object('resourceId', p_publication))
  WHERE id = p_publication;

  DROP TABLE pg_temp.spellwake_catalogue_release_records;
  RETURN p_publication;
END $$;

-- 4. Versioned points manifest bound to (format_id, legality_revision_id) for Canadian Highlander.
CREATE TABLE IF NOT EXISTS app.format_card_points (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  format_id uuid NOT NULL REFERENCES app.format(id) ON DELETE RESTRICT,
  legality_revision_id uuid NOT NULL REFERENCES app.legality_revision(id) ON DELETE RESTRICT,
  definition_id uuid NOT NULL REFERENCES app.card_definition(id) ON DELETE RESTRICT,
  points integer NOT NULL CHECK (points BETWEEN 1 AND 10),
  UNIQUE (format_id, legality_revision_id, definition_id)
);

CREATE INDEX IF NOT EXISTS format_card_points_revision_idx
  ON app.format_card_points (format_id, legality_revision_id);

ALTER TABLE app.format_card_points ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.format_card_points FORCE ROW LEVEL SECURITY;
REVOKE ALL ON app.format_card_points FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT SELECT (format_id, legality_revision_id, definition_id, points)
  ON app.format_card_points TO authenticated;
GRANT SELECT ON app.format_card_points TO service_role;

DROP POLICY IF EXISTS format_card_points_read ON app.format_card_points;
CREATE POLICY format_card_points_read
  ON app.format_card_points
  FOR SELECT TO authenticated
  USING ((SELECT app.current_account_id()) IS NOT NULL);

-- Mirror app.card_legality immutability: reject UPDATE/DELETE unconditionally, and freeze INSERT
-- once legality_revision_id is referenced by any match.
DROP TRIGGER IF EXISTS format_card_points_history ON app.format_card_points;
DROP TRIGGER IF EXISTS format_card_points_insert_guard ON app.format_card_points;
CREATE TRIGGER format_card_points_history
  BEFORE UPDATE OR DELETE ON app.format_card_points
  FOR EACH ROW EXECUTE FUNCTION app.reject_history_change();
CREATE TRIGGER format_card_points_insert_guard
  BEFORE INSERT ON app.format_card_points
  FOR EACH ROW EXECUTE FUNCTION app.guard_reference_dictionary();

-- 5. Build Canadian Highlander admission checks directly on top of the latest
--    20261124020000_custom_cards_rpcs.sql app.accept_match_decks body (preserving
--    host_id fencing, allow_custom_cards isolation, stage2_playable, and share_host_decks).
CREATE OR REPLACE FUNCTION app.accept_match_decks(
  p_match uuid, p_expected numeric, p_release uuid, p_qualification text, p_inputs jsonb, p_request uuid
) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  receipt app.command_receipt;
  source_match app.match;
  format_row app.format;
  vintage_format_id uuid;
  profile app.table_profile_revision;
  actors uuid[];
  item jsonb;
  seat app.match_seat;
  revision app.deck_revision;
  library app.deck;
  accepted_at timestamptz;
  fingerprint text;
  required_count bigint;
  has_custom boolean;
  tot_entries bigint;
  canlander_main_count numeric;
  canlander_points numeric;
BEGIN
  IF current_setting('transaction_isolation') <> 'read committed' THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'match deck acceptance requires read committed retry';
  END IF;
  IF p_match IS NULL OR p_request IS NULL OR p_request = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_expected IS NULL OR p_expected::text !~ '^(0|[1-9][0-9]{0,77})$'
     OR p_release IS NULL OR p_qualification IS NULL OR length(btrim(p_qualification)) NOT BETWEEN 1 AND 2048
     OR jsonb_typeof(p_inputs) IS DISTINCT FROM 'array' OR octet_length(p_inputs::text) > 1048576 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid admission identity or artifact envelope';
  END IF;
  fingerprint := encode(sha256(convert_to(jsonb_build_object('basis', p_expected::text, 'release', p_release, 'qualification', p_qualification, 'inputs', p_inputs)::text, 'UTF8')), 'hex');
  INSERT INTO app.command_receipt(principal_key, request_ref, scope, target_ref, payload_hash, state, result_ref)
  VALUES ('admission:' || p_match::text, p_request::text, 'match_decks_v1', p_match::text, fingerprint, 'pending', '')
  ON CONFLICT DO NOTHING RETURNING * INTO receipt;
  IF receipt.id IS NULL THEN
    SELECT * INTO STRICT receipt FROM app.command_receipt WHERE principal_key = 'admission:' || p_match::text AND scope = 'match_decks_v1' AND request_ref = p_request::text FOR UPDATE;
    IF receipt.payload_hash <> fingerprint OR receipt.target_ref <> p_match::text THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'admission request terms conflict';
    END IF;
    IF receipt.state = 'pending' THEN RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'admission disposition is pending'; END IF;
    RETURN receipt.response_payload;
  END IF;
  SELECT array_agg(DISTINCT a ORDER BY a) INTO actors FROM (
    SELECT account_id a FROM app.match_seat WHERE match_id = p_match AND account_id IS NOT NULL
    UNION SELECT sponsor_id FROM app.match_seat WHERE match_id = p_match AND sponsor_id IS NOT NULL
    UNION SELECT host_id FROM app.match WHERE id = p_match AND host_id IS NOT NULL
  ) roster;
  PERFORM id FROM app.account WHERE id = ANY(actors) ORDER BY id FOR NO KEY UPDATE;
  SELECT * INTO source_match FROM app.match WHERE id = p_match FOR NO KEY UPDATE;
  IF source_match.id IS NULL OR source_match.state <> 'admitting' OR source_match.revision <> p_expected OR EXISTS (SELECT 1 FROM app.game WHERE match_id = p_match)
     OR EXISTS (SELECT 1 FROM app.match_result WHERE match_id = p_match) OR EXISTS (SELECT 1 FROM app.match_seat WHERE match_id = p_match AND deck_accepted_at IS NOT NULL) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('match', 'stale, accepted or started'));
  END IF;
  IF EXISTS (SELECT 1 FROM app.match_seat WHERE match_id = p_match AND ((account_id IS NOT NULL AND NOT (account_id = ANY(COALESCE(actors, '{}'::uuid[])))) OR (sponsor_id IS NOT NULL AND NOT (sponsor_id = ANY(COALESCE(actors, '{}'::uuid[])))))) THEN
    RAISE EXCEPTION USING ERRCODE = '40001', MESSAGE = 'admission roster changed before account fencing';
  END IF;
  IF EXISTS (SELECT 1 FROM unnest(actors) members(actor_id) WHERE NOT EXISTS (SELECT 1 FROM app.account a WHERE a.id = members.actor_id AND a.state = 'active')) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'unavailable'));
  END IF;
  SELECT * INTO STRICT profile FROM app.table_profile_revision WHERE id = source_match.profile_id;
  SELECT * INTO STRICT format_row FROM app.format WHERE id = source_match.format_id;
  IF format_row.key = 'canadian-highlander' THEN
    SELECT id INTO vintage_format_id FROM app.format WHERE key = 'vintage';
  END IF;
  SELECT count(*) INTO required_count FROM app.match_seat WHERE match_id = p_match;
  IF profile.admission_qualification_ref IS NULL OR required_count NOT BETWEEN profile.minimum_seats AND profile.seat_capacity
     OR jsonb_array_length(p_inputs) <> required_count OR EXISTS (SELECT 1 FROM app.match_seat WHERE match_id = p_match AND (seat_index < 0 OR seat_index >= profile.seat_capacity)) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('profile', 'qualified roster and complete inputs required'));
  END IF;
  PERFORM id FROM app.qualified_release WHERE id = p_release FOR SHARE;
  IF NOT FOUND THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('release', 'unavailable')); END IF;
  PERFORM id FROM app.legality_revision WHERE id = source_match.legality_revision_id FOR SHARE;

  FOR item IN SELECT v FROM jsonb_array_elements(p_inputs) v ORDER BY v->>'seatId' LOOP
    IF jsonb_typeof(item) IS DISTINCT FROM 'object'
       OR jsonb_typeof(item->'seatId') IS DISTINCT FROM 'string' OR (item->>'seatId') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
       OR jsonb_typeof(item->'revisionId') IS DISTINCT FROM 'string' OR (item->>'revisionId') !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
       OR jsonb_typeof(item->'snapshotRef') IS DISTINCT FROM 'string' OR length(btrim(item->>'snapshotRef')) NOT BETWEEN 1 AND 2048
       OR EXISTS (SELECT 1 FROM jsonb_object_keys(item) k WHERE k NOT IN ('seatId', 'revisionId', 'snapshotRef')) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid accepted seat input';
    END IF;
    SELECT * INTO seat FROM app.match_seat WHERE id = (item->>'seatId')::uuid AND match_id = p_match FOR NO KEY UPDATE;
    IF seat.id IS NULL THEN RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('seat', 'unavailable')); END IF;
    SELECT * INTO revision FROM app.deck_revision WHERE id = (item->>'revisionId')::uuid FOR SHARE;
    SELECT * INTO library FROM app.deck WHERE id = revision.deck_id FOR SHARE;
    has_custom := revision.id IS NOT NULL AND app.deck_revision_has_custom_cards(revision.id);
    SELECT totals.entry_count INTO tot_entries FROM app.deck_revision_card_totals(revision.id) AS totals;

    IF revision.id IS NULL OR revision.sealed_at IS NULL OR library.id IS NULL
       OR library.mode <> source_match.mode OR library.format_id <> source_match.format_id
       OR tot_entries < 1
       OR (has_custom AND (NOT source_match.allow_custom_cards OR source_match.mode <> 'open' OR source_match.competitive))
       OR (seat.controller_kind = 'human' AND (
            seat.sponsor_id IS NOT NULL
            OR library.source_kind <> 'account'
            OR (library.account_id IS DISTINCT FROM seat.account_id
                AND NOT (source_match.mode = 'open' AND NOT source_match.competitive AND source_match.share_host_decks AND library.account_id = source_match.host_id))
          ))
       OR (seat.controller_kind = 'ai' AND NOT (
            library.source_kind = 'system_pool'
            OR (library.source_kind = 'account' AND (
              library.account_id = seat.sponsor_id
              OR (source_match.mode = 'open' AND NOT source_match.competitive AND source_match.share_host_decks AND library.account_id = source_match.host_id)
            ))
          )) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'unavailable or incompatible'));
    END IF;

    IF has_custom AND EXISTS (
      SELECT 1 FROM app.deck_custom_entry ce
      JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
      WHERE ce.revision_id = revision.id AND NOT cr.stage2_playable
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('cards', 'unsupported or not legal in accepted revision'));
    END IF;

    IF EXISTS (
      SELECT 1 FROM app.deck_entry e WHERE e.revision_id = revision.id AND (
        (SELECT count(*) FROM app.release_card_program program JOIN app.card_definition_revision body ON body.id = program.definition_revision_id WHERE program.release_id = p_release AND body.definition_id = e.definition_id) <> 1
        OR NOT EXISTS (
          SELECT 1 FROM app.card_legality l
          WHERE l.definition_id = e.definition_id
            AND l.legality_revision_id = source_match.legality_revision_id
            AND l.status IN ('legal', 'restricted')
            AND (
              l.format_id = source_match.format_id
              OR (format_row.key = 'canadian-highlander' AND vintage_format_id IS NOT NULL AND l.format_id = vintage_format_id)
            )
        )
      )
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('cards', 'unsupported or not legal in accepted revision'));
    END IF;

    -- Canadian Highlander hard admission enforcement bound to legality_revision_id:
    -- strict allowlist (main only), >=100 main cards, singleton enforcement on pointed/non-basic
    -- definitions, and quantity-weighted <=10 points against app.format_card_points.
    IF format_row.key = 'canadian-highlander' THEN
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section <> 'main'
      ) OR (has_custom AND EXISTS (
        SELECT 1 FROM app.deck_custom_entry ce WHERE ce.revision_id = revision.id AND ce.section <> 'main'
      )) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander allows main deck cards only'));
      END IF;
      SELECT coalesce((SELECT sum(e.quantity) FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section = 'main'), 0)
           + coalesce((SELECT sum(ce.quantity) FROM app.deck_custom_entry ce WHERE ce.revision_id = revision.id AND ce.section = 'main'), 0)
      INTO canlander_main_count;
      IF canlander_main_count < 100 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander requires at least 100 main deck cards'));
      END IF;
      -- Reject duplicate copies of any pointed card (no pointed card has an any-number exemption).
      IF EXISTS (
        SELECT 1
        FROM app.deck_entry e
        JOIN app.format_card_points p
          ON p.definition_id = e.definition_id
         AND p.format_id = source_match.format_id
         AND p.legality_revision_id = source_match.legality_revision_id
        WHERE e.revision_id = revision.id AND e.section = 'main'
        GROUP BY e.definition_id
        HAVING sum(e.quantity) > 1
      ) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander singleton rule violated'));
      END IF;
      SELECT coalesce(sum(p.points * e.quantity), 0) INTO canlander_points
      FROM app.deck_entry e
      JOIN app.format_card_points p
        ON p.definition_id = e.definition_id
       AND p.format_id = source_match.format_id
       AND p.legality_revision_id = source_match.legality_revision_id
      WHERE e.revision_id = revision.id AND e.section = 'main';
      IF canlander_points > 10 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander 10-point budget exceeded'));
      END IF;
    END IF;
  END LOOP;

  IF (SELECT count(DISTINCT v->>'seatId') FROM jsonb_array_elements(p_inputs) v) <> required_count THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('seat', 'duplicate input'));
  END IF;

  PERFORM i.id FROM app.inventory_asset i JOIN app.asset_owner o ON o.id = i.owner_id
  WHERE o.account_id = ANY(actors) ORDER BY i.id FOR NO KEY UPDATE OF i;

  IF source_match.mode = 'collection' AND EXISTS (
    SELECT 1 FROM jsonb_array_elements(p_inputs) input JOIN app.match_seat s ON s.id = (input->>'seatId')::uuid
    JOIN app.deck_entry e ON e.revision_id = (input->>'revisionId')::uuid
    WHERE s.controller_kind = 'human' AND NOT EXISTS (
      SELECT 1 FROM app.release_card_program program JOIN app.card_definition_revision body ON body.id = program.definition_revision_id
      WHERE program.release_id = p_release AND body.definition_id = e.definition_id AND program.unlimited_basic_land)
    GROUP BY s.account_id, e.printing_id HAVING e.printing_id IS NULL OR sum(e.quantity) >
      COALESCE((SELECT i.owned_quantity - COALESCE((SELECT sum(line.quantity) FROM app.hold_line line JOIN app.asset_hold h ON h.id = line.hold_id WHERE line.inventory_asset_id = i.id AND h.state = 'held'), 0)
        FROM app.inventory_asset i JOIN app.asset_owner o ON o.id = i.owner_id JOIN app.asset_definition d ON d.id = i.asset_definition_id
        WHERE o.account_id = s.account_id AND o.state = 'active' AND d.kind = 'card' AND d.printing_id = e.printing_id), 0)
  ) THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('collection', 'not enough available copies'));
  END IF;

  accepted_at := clock_timestamp();
  FOR item IN SELECT v FROM jsonb_array_elements(p_inputs) v ORDER BY v->>'seatId' LOOP
    UPDATE app.match_seat SET source_revision_id = (item->>'revisionId')::uuid, deck_snapshot_ref = item->>'snapshotRef', deck_accepted_at = accepted_at WHERE id = (item->>'seatId')::uuid;
  END LOOP;
  UPDATE app.match m SET accepted_release_id = p_release, admission_qualification_ref = p_qualification, revision = m.revision + 1 WHERE m.id = p_match;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_match, 'revision', (p_expected + 1)::text, 'releaseId', p_release, 'qualificationRef', p_qualification));
END $$;

REVOKE ALL ON FUNCTION app.validate_catalogue_metadata(jsonb)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
REVOKE ALL ON FUNCTION app.finish_catalogue_publication(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.finish_catalogue_publication(uuid) TO service_role;
REVOKE ALL ON FUNCTION app.accept_match_decks(uuid, numeric, uuid, text, jsonb, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;

COMMIT;
