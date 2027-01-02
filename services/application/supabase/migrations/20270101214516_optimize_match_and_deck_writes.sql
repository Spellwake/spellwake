BEGIN;

CREATE OR REPLACE FUNCTION app.save_deck_contents(p_actor uuid, p_deck uuid, p_expected_revision uuid, p_entries jsonb, p_request uuid, p_custom_entries jsonb DEFAULT '[]'::jsonb)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
  receipt app.command_receipt;
  saved app.deck;
  revision uuid;
  next_number numeric;
  entry jsonb;
  v_custom_rev uuid;
  v_custom_playable boolean;
  section_name text;
  count_text text;
  terms jsonb;
  custom_arr jsonb := COALESCE(p_custom_entries, '[]'::jsonb);
BEGIN
  terms := jsonb_build_object('expectedRevision', p_expected_revision, 'entries', p_entries);
  IF jsonb_typeof(custom_arr) = 'array' AND jsonb_array_length(custom_arr) > 0 THEN
    terms := terms || jsonb_build_object('customEntries', custom_arr);
  END IF;

  receipt := app.begin_account_command(p_actor, p_request, 'deck_save', p_deck::text, terms);
  IF receipt.state <> 'pending' THEN RETURN receipt.response_payload; END IF;

  PERFORM id FROM app.account WHERE id = p_actor AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('account', 'account unavailable'));
  END IF;

  SELECT * INTO saved
  FROM app.deck
  WHERE id = p_deck AND account_id = p_actor AND source_kind = 'account'
  FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'deck unavailable'));
  END IF;

  IF saved.current_revision_id IS DISTINCT FROM p_expected_revision THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('revision', 'deck changed; reload before saving'));
  END IF;

  IF p_entries IS NULL OR jsonb_typeof(p_entries) <> 'array' OR jsonb_typeof(custom_arr) <> 'array' THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'expected deck entry array'));
  END IF;

  IF jsonb_array_length(p_entries) + jsonb_array_length(custom_arr) > 1000 THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'too many deck entries'));
  END IF;

  IF jsonb_array_length(custom_arr) > 0 THEN
    IF saved.mode <> 'open' THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom cards require open play'));
    END IF;
    IF NOT app.account_has_custom_cards_access(p_actor) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('supporter', 'supporter_required'));
    END IF;
  END IF;

  BEGIN
    -- Resolve both identities together. A catalogue publication commonly
    -- covers the entire deck, so check each distinct receipt just once.
    IF EXISTS (
      WITH entries AS MATERIALIZED (
        SELECT e, (e->>'definitionId')::uuid AS card, (e->>'printingId')::uuid AS art
        FROM jsonb_array_elements(p_entries) e
      ), checked AS MATERIALIZED (
        SELECT e, card, art, d.id AS definition, pr.id AS printing,
               d.catalogue_receipt_id AS card_source, pr.catalogue_receipt_id AS art_source
        FROM entries
        LEFT JOIN app.card_definition d ON d.id = card
        LEFT JOIN app.printing pr ON pr.id = art AND pr.definition_id = card
      ), publications AS MATERIALIZED (
        SELECT card_source AS source FROM checked UNION SELECT art_source FROM checked
      )
      SELECT FROM checked
      WHERE jsonb_typeof(e) <> 'object'
         OR (e - ARRAY['definitionId', 'printingId', 'section', 'quantity']) <> '{}'::jsonb
         OR jsonb_typeof(e->'definitionId') IS DISTINCT FROM 'string'
         OR jsonb_typeof(e->'section') IS DISTINCT FROM 'string'
         OR jsonb_typeof(e->'quantity') IS DISTINCT FROM 'string'
         OR (e ? 'printingId' AND jsonb_typeof(e->'printingId') NOT IN ('string', 'null'))
         OR (e->>'section') !~ '^[a-z][a-z0-9_]{0,31}$'
         OR (e->>'quantity') !~ '^[1-9][0-9]{0,77}$'
         OR definition IS NULL OR (art IS NOT NULL AND printing IS NULL)
      UNION ALL
      SELECT FROM publications WHERE NOT app.catalogue_source_visible(source)
      UNION ALL
      SELECT FROM entries GROUP BY card, art, e->>'section' HAVING count(*) > 1
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid deck entry';
    END IF;

    FOR entry IN SELECT value FROM jsonb_array_elements(custom_arr) LOOP
      IF jsonb_typeof(entry) <> 'object'
         OR (entry - ARRAY['customCardRevisionId', 'section', 'quantity']) <> '{}'::jsonb
         OR jsonb_typeof(entry->'customCardRevisionId') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'section') IS DISTINCT FROM 'string'
         OR jsonb_typeof(entry->'quantity') IS DISTINCT FROM 'string' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid custom entry shape';
      END IF;
      v_custom_rev := (entry->>'customCardRevisionId')::uuid;
      section_name := entry->>'section';
      count_text := entry->>'quantity';
      IF section_name !~ '^[a-z][a-z0-9_]{0,31}$'
         OR count_text !~ '^[1-9][0-9]{0,77}$' THEN
        RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid custom deck entry';
      END IF;

      SELECT cr.stage2_playable INTO v_custom_playable
      FROM app.custom_card_revision cr
      JOIN app.custom_card cc ON cc.id = cr.custom_card_id
      WHERE cr.id = v_custom_rev
        AND cc.account_id = p_actor
        AND cc.archived_at IS NULL;

      IF NOT FOUND THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom card unavailable'));
      END IF;
      IF NOT v_custom_playable THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('customEntries', 'custom card is not playable'));
      END IF;
    END LOOP;

    IF EXISTS (
      SELECT 1 FROM jsonb_array_elements(custom_arr) e
      GROUP BY (e->>'customCardRevisionId')::uuid, e->>'section'
      HAVING count(*) > 1
    ) THEN
      RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'duplicate custom deck entry';
    END IF;
  EXCEPTION WHEN invalid_parameter_value OR invalid_text_representation THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('entries', 'invalid deck entries'));
  END;

  SELECT COALESCE(max(revision_number), 0) + 1 INTO next_number
  FROM app.deck_revision WHERE deck_id = p_deck;

  INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
  VALUES (p_deck, next_number, clock_timestamp())
  RETURNING id INTO revision;

  -- Resolve unspecified Open Play Commander printings at save/import time and
  -- merge any duplicate (definition, printing, section) pairs.
  INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
  SELECT revision, resolved.card, resolved.art, resolved.zone, sum(resolved.qty)
  FROM (
    SELECT (e->>'definitionId')::uuid AS card,
      e->>'section' AS zone,
      (e->>'quantity')::numeric AS qty,
      coalesce(
        (e->>'printingId')::uuid,
        CASE WHEN saved.mode = 'open'
          AND EXISTS (SELECT FROM app.format WHERE id = saved.format_id AND key = 'commander')
          THEN (
            SELECT pr.id
            FROM app.printing pr
            LEFT JOIN app.card_set s ON s.id = pr.set_id
            WHERE pr.definition_id = (e->>'definitionId')::uuid
              AND app.catalogue_source_visible(pr.catalogue_receipt_id)
            ORDER BY
              CASE WHEN s.id IS NOT NULL AND NOT app.is_excluded_non_product_set(s.code, s.name) THEN 0 ELSE 1 END,
              (lower(COALESCE(pr.language, 'en')) = 'en') DESC,
              (lower(COALESCE(pr.finish, 'nonfoil')) IN ('nonfoil', 'non-foil')) DESC,
              pr.id
            LIMIT 1
          )
        END
      ) AS art
    FROM jsonb_array_elements(p_entries) e
  ) resolved
  GROUP BY resolved.card, resolved.art, resolved.zone;

  INSERT INTO app.deck_custom_entry(revision_id, custom_card_revision_id, section, quantity)
  SELECT revision, (e->>'customCardRevisionId')::uuid, e->>'section', (e->>'quantity')::numeric
  FROM jsonb_array_elements(custom_arr) e;

  UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = revision;
  UPDATE app.deck SET current_revision_id = revision WHERE id = p_deck;

  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', revision));
END $function$;

CREATE OR REPLACE FUNCTION app.read_native_room_source(p_room uuid, p_basis numeric, p_release uuid, p_legality uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
 SET plan_cache_mode TO 'force_generic_plan'
AS $function$
DECLARE
  lobby app.room; profile app.table_profile_revision; release app.qualified_release;
  slot app.room_slot; selected app.deck_revision; entries jsonb; custom_entries jsonb;
  slots jsonb := '[]'; terms jsonb; source_status text;
  official_count bigint; custom_count bigint; total_count bigint; total_quantity numeric;
  inconsistent boolean; missing_program boolean;
  use_v2 boolean := false;
  unavailable constant jsonb := '{"status":"fail","data":{"source":"unavailable"}}'::jsonb;
BEGIN
  IF p_room IS NULL OR p_release IS NULL OR p_legality IS NULL
     OR '00000000-0000-0000-0000-000000000000'::uuid IN (p_room, p_release, p_legality)
     OR p_basis IS NULL OR p_basis::text !~ '^(0|[1-9][0-9]{0,77})$' THEN
    RETURN unavailable;
  END IF;
  SELECT * INTO lobby FROM app.room WHERE id = p_room AND revision = p_basis AND state IN ('lobby', 'countdown');
  IF lobby.id IS NULL THEN RETURN unavailable; END IF;
  SELECT * INTO profile FROM app.table_profile_revision WHERE id = lobby.profile_id;
  SELECT * INTO release FROM app.qualified_release WHERE id = p_release;
  IF profile.id IS NULL OR profile.admission_qualification_ref IS NULL OR release.id IS NULL
     OR NOT EXISTS (SELECT 1 FROM app.legality_revision WHERE id = p_legality)
     OR (SELECT count(*) FROM app.room_slot WHERE room_id = lobby.id AND retired_at IS NULL
         AND (account_id IS NOT NULL OR sponsor_id IS NOT NULL)) NOT BETWEEN 1 AND 6 THEN
    RETURN unavailable;
  END IF;

  use_v2 := lobby.allow_custom_cards OR EXISTS (
    SELECT 1 FROM app.room_slot s
    WHERE s.room_id = lobby.id AND s.retired_at IS NULL
      AND s.deck_revision_id IS NOT NULL
      AND app.deck_revision_has_custom_cards(s.deck_revision_id)
  );

  FOR slot IN
    SELECT * FROM app.room_slot
    WHERE room_id = lobby.id AND retired_at IS NULL
      AND (account_id IS NOT NULL OR sponsor_id IS NOT NULL)
    ORDER BY seat_index
  LOOP
    entries := NULL;
    custom_entries := NULL;
    source_status := 'unselected';
    IF slot.deck_revision_id IS NOT NULL THEN
      source_status := 'unsupported';
      SELECT * INTO selected FROM app.deck_revision WHERE id = slot.deck_revision_id AND sealed_at IS NOT NULL;
      IF selected.id IS NOT NULL AND app.room_seat_can_use_deck(
        lobby.id,
        CASE WHEN slot.controller_kind = 'human' THEN slot.account_id ELSE slot.sponsor_id END,
        selected.id,
        slot.controller_kind
      ) THEN
        -- Keep ambiguous releases and mismatched printings distinct from
        -- unsupported decks. Count each entry once, even for a bad release.
        SELECT count(*), coalesce(sum(e.quantity), 0),
               bool_or(programs.n > 1 OR (e.printing_id IS NOT NULL AND pr.id IS NULL)),
               bool_or(programs.n = 0)
        INTO official_count, total_quantity, inconsistent, missing_program
        FROM app.deck_entry e
        LEFT JOIN app.printing pr ON pr.id = e.printing_id AND pr.definition_id = e.definition_id
        CROSS JOIN LATERAL (
          SELECT count(*) AS n
          FROM app.card_definition_revision b
          JOIN app.release_card_program p ON p.definition_revision_id = b.id
          WHERE b.definition_id = e.definition_id AND p.release_id = p_release
        ) programs
        WHERE e.revision_id = selected.id;
        IF inconsistent THEN
          RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native room card identity is inconsistent';
        END IF;
        SELECT count(*), total_quantity + coalesce(sum(quantity), 0)
        INTO custom_count, total_quantity
        FROM app.deck_custom_entry WHERE revision_id = selected.id;
        total_count := official_count + custom_count;
        IF total_count BETWEEN 1 AND 1000 AND total_quantity <= 1000
           AND missing_program IS NOT TRUE
           AND NOT EXISTS (
             SELECT 1 FROM app.deck_custom_entry ce JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
             WHERE ce.revision_id = selected.id AND NOT cr.stage2_playable
           ) THEN
          entries := app.native_deck_source(p_release, selected.id);
          IF jsonb_array_length(entries) IS DISTINCT FROM official_count THEN
            RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native room entry projection is incomplete';
          END IF;
          IF use_v2 THEN
            custom_entries := app.native_custom_deck_source(selected.id);
            IF jsonb_array_length(custom_entries) IS DISTINCT FROM custom_count THEN
              RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'native room custom entry projection is incomplete';
            END IF;
          END IF;
          source_status := 'available';
        END IF;
      END IF;
    END IF;

    slots := slots || jsonb_build_array(
      jsonb_build_object(
        'slotId', slot.id,
        'seatIndex', slot.seat_index::text,
        'accountId', slot.account_id,
        'sponsorId', slot.sponsor_id,
        'controllerKind', slot.controller_kind,
        'teamRef', slot.team_ref,
        'ready', slot.ready,
        'sourceStatus', source_status,
        'selectedRevisionId', slot.deck_revision_id,
        'entries', entries
      ) || CASE WHEN use_v2 THEN jsonb_build_object('customEntries', custom_entries) ELSE '{}'::jsonb END
    );
  END LOOP;

  terms := jsonb_build_object(
    'version', CASE WHEN use_v2 THEN 'native-room-source-v2' ELSE 'native-room-source-v1' END,
    'room', jsonb_build_object(
      'id', lobby.id, 'revision', lobby.revision::text, 'hostId', lobby.host_id, 'state', lobby.state,
      'configurationId', lobby.configuration_id, 'profileId', lobby.profile_id, 'formatId', lobby.format_id,
      'mode', lobby.mode, 'competitive', lobby.competitive, 'structure', lobby.structure,
      'planechaseEnabled', lobby.planechase_enabled,
      'rangeOfInfluence', lobby.range_of_influence,
      'countdownAt', to_char(lobby.countdown_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
    ) || CASE WHEN use_v2 THEN jsonb_build_object('allowCustomCards', lobby.allow_custom_cards, 'shareHostDecks', lobby.share_host_decks) ELSE '{}'::jsonb END,
    'profile', jsonb_build_object(
      'id', profile.id, 'key', coalesce(lobby.event_variant, profile.key), 'revisionRef', profile.revision_ref, 'rulesRef', profile.rules_ref,
      'planarPoolRef', profile.planar_pool_ref, 'minimumSeats', profile.minimum_seats::text,
      'seatCapacity', profile.seat_capacity::text, 'qualificationRef', profile.admission_qualification_ref
    ),
    'release', jsonb_build_object(
      'id', release.id, 'releaseRef', release.release_ref, 'kernelRef', release.kernel_ref,
      'rulesRef', release.rules_ref, 'programManifestRef', release.program_manifest_ref, 'evidenceRef', release.evidence_ref
    ),
    'legalityRevisionId', p_legality,
    'slots', slots
  );

  IF octet_length(terms::text) > 2097152 THEN RETURN unavailable; END IF;
  RETURN jsonb_build_object('status', 'success', 'data', jsonb_build_object('sourceHash', app.auth_json_hash(terms), 'terms', terms));
END $function$;

CREATE OR REPLACE FUNCTION app.accept_match_decks(p_match uuid, p_expected numeric, p_release uuid, p_qualification text, p_inputs jsonb, p_request uuid)
 RETURNS jsonb
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
 SET plan_cache_mode TO 'force_generic_plan'
AS $function$
DECLARE
  receipt app.command_receipt;
  source_match app.match;
  format_row app.format;
  vintage_format_id uuid;
  effective_legality_revision_id uuid;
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
  canlander_main_count numeric;
  canlander_points numeric;
  cmd_count numeric;
  cmd_distinct bigint;
  main_count numeric;
  sb_count numeric;
  required_assets uuid[];
  required_quantities numeric[];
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
  effective_legality_revision_id := source_match.legality_revision_id;
  IF NOT EXISTS (
    SELECT 1 FROM app.card_legality cl
    WHERE cl.legality_revision_id = effective_legality_revision_id
      AND cl.format_id = source_match.format_id
  ) AND EXISTS (
    SELECT 1 FROM app.card_legality cl
    WHERE cl.legality_revision_id = effective_legality_revision_id
  ) THEN
    SELECT COALESCE((
      SELECT lr.id
      FROM app.legality_revision lr
      WHERE lr.effective_at <= statement_timestamp()
        AND EXISTS (
          SELECT 1 FROM app.card_legality cl
          WHERE cl.legality_revision_id = lr.id
            AND cl.format_id = source_match.format_id
        )
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1
    ), effective_legality_revision_id)
    INTO effective_legality_revision_id;
  END IF;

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

    IF revision.id IS NULL OR revision.sealed_at IS NULL OR library.id IS NULL
       OR (library.format_id <> source_match.format_id AND NOT (source_match.event_id IS NOT NULL AND format_row.key IN ('draft', 'sealed', 'cube') AND EXISTS (SELECT 1 FROM app.format lf WHERE lf.id = library.format_id AND lf.key IN ('draft', 'sealed', 'cube'))))
       OR (CASE WHEN seat.controller_kind = 'ai' AND source_match.mode = 'collection'
                    AND (app.is_player_collection_room(source_match.room_id)
                      OR EXISTS (
                        SELECT FROM app.room r JOIN app.event ev ON ev.id = r.scheduled_event_id
                        WHERE r.id = source_match.room_id AND r.mode = 'collection'
                          AND ev.id = source_match.event_id AND ev.card_source = 'constructed'
                      ))
               THEN NOT app.room_seat_can_use_deck(source_match.room_id, seat.sponsor_id, revision.id, 'ai')
               ELSE library.mode <> source_match.mode END)
       OR (NOT has_custom AND NOT EXISTS (SELECT FROM app.deck_entry WHERE revision_id = revision.id))
       OR (has_custom AND (format_row.key IN ('draft', 'sealed', 'cube', 'duel', 'tlr') OR NOT source_match.allow_custom_cards OR source_match.mode <> 'open' OR source_match.competitive))
       OR (seat.controller_kind = 'human' AND NOT (seat.sponsor_id IS NULL AND library.source_kind = 'system_pool' AND library.system_pool_ref = 'custom-playtest:' || source_match.room_id::text || ':human' AND library.source_manifest_ref = 'custom-playtest:' || seat.account_id::text AND EXISTS (SELECT 1 FROM app.room r WHERE r.id = source_match.room_id AND r.is_custom_playtest)) AND NOT (source_match.event_id IS NOT NULL AND format_row.key IN ('draft', 'sealed', 'cube') AND seat.sponsor_id IS NULL AND library.source_kind = 'system_pool' AND EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = source_match.event_id AND ep.account_id = seat.account_id AND ep.deck_revision_id = revision.id)) AND (
            seat.sponsor_id IS NOT NULL
            OR library.source_kind <> 'account'
            OR (library.account_id IS DISTINCT FROM seat.account_id
                AND NOT (source_match.mode = 'open' AND NOT source_match.competitive AND (source_match.share_host_decks OR
                  (seat.controller_kind='human' AND app.has_room_deck_loan(source_match.room_id,seat.account_id,revision.id)))
                AND library.account_id = source_match.host_id))
          ))
       OR (seat.controller_kind = 'ai' AND NOT (
            library.source_kind = 'system_pool'
            OR (library.source_kind = 'account' AND (
              library.account_id = seat.sponsor_id
              OR (source_match.mode = 'open' AND NOT source_match.competitive AND (source_match.share_host_decks OR
                  (seat.controller_kind='human' AND app.has_room_deck_loan(source_match.room_id,seat.account_id,revision.id)))
                AND library.account_id = source_match.host_id)
            ))
          )) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'unavailable or incompatible'));
    END IF;

    IF has_custom AND EXISTS (
      SELECT 1 FROM app.deck_custom_entry ce
      JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
      WHERE ce.revision_id = revision.id AND ce.section <> 'considering' AND NOT cr.stage2_playable
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('cards', 'unsupported or not legal in accepted revision'));
    END IF;

    IF EXISTS (
      SELECT 1
      FROM (
        SELECT
          e.definition_id,
          sum(e.quantity) AS copies,
          bool_or(e.section = 'commander') AS in_commander,
          COALESCE(
            max(l_exact.status),
            CASE WHEN format_row.key = 'canadian-highlander' THEN max(l_vintage.status) ELSE NULL END
          ) AS status
        FROM app.deck_entry e
        LEFT JOIN app.card_legality l_exact
          ON l_exact.definition_id = e.definition_id
         AND l_exact.format_id = source_match.format_id
         AND l_exact.legality_revision_id = effective_legality_revision_id
        LEFT JOIN app.card_legality l_vintage
          ON format_row.key = 'canadian-highlander'
         AND vintage_format_id IS NOT NULL
         AND l_vintage.definition_id = e.definition_id
         AND l_vintage.format_id = vintage_format_id
         AND l_vintage.legality_revision_id = effective_legality_revision_id
        WHERE e.revision_id = revision.id
          AND e.section <> 'considering'
          AND NOT (format_row.key = 'commander' AND e.section = 'sideboard')
        GROUP BY e.definition_id
      ) q
      WHERE (SELECT count(*) FROM app.release_card_program program JOIN app.card_definition_revision body ON body.id = program.definition_revision_id WHERE program.release_id = p_release AND body.definition_id = q.definition_id) <> 1
         OR (format_row.key NOT IN ('draft', 'sealed', 'cube') AND (
              COALESCE(q.status, '') NOT IN ('legal', 'restricted')
              OR (q.status = 'restricted' AND (
                   format_row.key NOT IN ('vintage', 'oldschool', 'duel', 'tlr', 'canadian-highlander')
                   OR q.copies > 1
                   OR (format_row.key IN ('duel', 'tlr') AND q.in_commander)
                 ))
            ))
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('cards', 'unsupported or not legal in accepted revision'));
    END IF;

    -- Canadian Highlander hard admission enforcement bound to legality_revision_id:
    -- fail-closed points table, main-only (+ considering ignored), >=100 main cards,
    -- singleton enforcement on pointed definitions, and quantity-weighted <=10 points.
    IF format_row.key = 'canadian-highlander' THEN
      IF NOT EXISTS (
        SELECT 1 FROM app.format_card_points p
        WHERE p.format_id = source_match.format_id
          AND p.legality_revision_id = effective_legality_revision_id
      ) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander points schedule unavailable'));
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section NOT IN ('main', 'considering')
      ) OR (has_custom AND EXISTS (
        SELECT 1 FROM app.deck_custom_entry ce WHERE ce.revision_id = revision.id AND ce.section NOT IN ('main', 'considering')
      )) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander allows main deck cards only'));
      END IF;
      SELECT coalesce((SELECT sum(e.quantity) FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section = 'main'), 0)
           + coalesce((SELECT sum(ce.quantity) FROM app.deck_custom_entry ce WHERE ce.revision_id = revision.id AND ce.section = 'main'), 0)
      INTO canlander_main_count;
      IF canlander_main_count < 100 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander requires at least 100 main deck cards'));
      END IF;
      IF EXISTS (
        SELECT 1
        FROM app.deck_entry e
        JOIN app.format_card_points p
          ON p.definition_id = e.definition_id
         AND p.format_id = source_match.format_id
         AND p.legality_revision_id = effective_legality_revision_id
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
       AND p.legality_revision_id = effective_legality_revision_id
      WHERE e.revision_id = revision.id AND e.section = 'main';
      IF canlander_points > 10 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'canadian highlander 10-point budget exceeded'));
      END IF;
    ELSIF format_row.key = 'duel' THEN
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section NOT IN ('commander', 'main', 'considering')
      ) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'duel commander allows commander and main deck cards only'));
      END IF;
      SELECT
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'commander'), 0),
        count(DISTINCT e.definition_id) FILTER (WHERE e.section = 'commander'),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'main'), 0)
      INTO cmd_count, cmd_distinct, main_count
      FROM app.deck_entry e
      WHERE e.revision_id = revision.id;
      IF cmd_count < 1 OR cmd_count > 2 OR cmd_distinct <> cmd_count OR (cmd_count + main_count) <> 100 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'duel commander requires 1-2 distinct commanders and 100 total cards'));
      END IF;
    ELSIF format_row.key = 'tlr' THEN
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e WHERE e.revision_id = revision.id AND e.section NOT IN ('commander', 'main', 'sideboard', 'considering')
      ) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'tiny leaders reborn allows commander, main, and sideboard sections only'));
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e
        JOIN app.card_definition cd ON cd.id = e.definition_id
        WHERE e.revision_id = revision.id
          AND e.section <> 'considering'
          AND (cd.mana_value IS NULL OR cd.mana_value > 3)
      ) THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'tiny leaders reborn allows mana value 3 or less only'));
      END IF;
      SELECT
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'commander'), 0),
        count(DISTINCT e.definition_id) FILTER (WHERE e.section = 'commander'),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'main'), 0),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'sideboard'), 0)
      INTO cmd_count, cmd_distinct, main_count, sb_count
      FROM app.deck_entry e
      WHERE e.revision_id = revision.id;
      IF cmd_count < 1 OR cmd_count > 2 OR cmd_distinct <> cmd_count OR (cmd_count + main_count) <> 50 OR sb_count > 10 THEN
        RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('deck', 'tiny leaders reborn requires 1-2 distinct commanders, 50 main+commander cards, and at most 10 sideboard cards'));
      END IF;
    END IF;
  END LOOP;

  IF (SELECT count(DISTINCT v->>'seatId') FROM jsonb_array_elements(p_inputs) v) <> required_count THEN
    RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('seat', 'duplicate input'));
  END IF;

  IF source_match.mode = 'collection' AND format_row.key IN ('draft', 'sealed', 'cube') THEN
    IF EXISTS (
      SELECT 1
      FROM jsonb_array_elements(p_inputs) input
      JOIN app.match_seat s ON s.id = (input->>'seatId')::uuid
      LEFT JOIN app.limited_match_seat_pool pool
        ON pool.room_id = source_match.room_id
       AND pool.account_id = s.account_id
       AND pool.format_id = source_match.format_id
       AND pool.release_id = p_release
      WHERE s.controller_kind = 'human'
        AND NOT (source_match.event_id IS NOT NULL AND EXISTS (SELECT 1 FROM app.event_participant ep WHERE ep.event_id = source_match.event_id AND ep.account_id = s.account_id AND ep.deck_revision_id = (input->>'revisionId')::uuid))
        AND (
          pool.room_id IS NULL
          OR EXISTS (
            SELECT 1 FROM app.deck_entry e
            WHERE e.revision_id = (input->>'revisionId')::uuid
              AND e.section NOT IN ('main', 'sideboard', 'considering')
          )
          OR COALESCE((
            SELECT sum(e.quantity) FROM app.deck_entry e
            WHERE e.revision_id = (input->>'revisionId')::uuid AND e.section = 'main'
          ), 0) < 40
          OR EXISTS (
            SELECT 1
            FROM app.deck_entry e
            WHERE e.revision_id = (input->>'revisionId')::uuid
              AND e.section <> 'considering'
              AND NOT EXISTS (
                SELECT 1
                FROM app.release_card_program program
                JOIN app.card_definition_revision body ON body.id = program.definition_revision_id
                WHERE program.release_id = p_release
                  AND body.definition_id = e.definition_id
                  AND program.unlimited_basic_land
              )
            GROUP BY e.printing_id
            HAVING e.printing_id IS NULL
               OR sum(e.quantity) > COALESCE((pool.printing_counts->>e.printing_id::text)::numeric, 0)
          )
        )
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('collection', 'limited pool proof required'));
    END IF;
  ELSIF source_match.mode = 'collection' THEN
    -- Only constructed, non-basic human cards consume inventory. Freeze
    -- demand before taking inventory locks, retaining missing rows as NULL.
    WITH demand AS MATERIALIZED (
      SELECT s.account_id, e.printing_id, sum(e.quantity) AS copies
      FROM jsonb_array_elements(p_inputs) input
      JOIN app.match_seat s ON s.id = (input->>'seatId')::uuid AND s.match_id = p_match
      JOIN app.deck_entry e ON e.revision_id = (input->>'revisionId')::uuid
      WHERE s.controller_kind = 'human'
        AND e.section <> 'considering'
        AND NOT (format_row.key = 'commander' AND e.section = 'sideboard')
        AND NOT EXISTS (
          SELECT FROM app.release_card_program program
          JOIN app.card_definition_revision body ON body.id = program.definition_revision_id
          WHERE program.release_id = p_release AND body.definition_id = e.definition_id
            AND program.unlimited_basic_land
        )
      GROUP BY s.account_id, e.printing_id
    )
    SELECT array_agg(i.id ORDER BY i.id), array_agg(q.copies ORDER BY i.id)
    INTO required_assets, required_quantities
    FROM demand q
    LEFT JOIN app.asset_owner o ON o.account_id = q.account_id AND o.state = 'active'
    LEFT JOIN app.asset_definition d ON d.printing_id = q.printing_id AND d.kind = 'card'
    LEFT JOIN app.inventory_asset i ON i.owner_id = o.id AND i.asset_definition_id = d.id;

    -- Keep the global inventory lock order. The next statement must take a
    -- fresh READ COMMITTED snapshot after waiting for a competing debit/hold.
    PERFORM id FROM app.inventory_asset WHERE id = ANY(required_assets)
    ORDER BY id FOR NO KEY UPDATE;
    IF EXISTS (
      SELECT FROM unnest(required_assets, required_quantities) q(id, copies)
      LEFT JOIN app.inventory_asset i ON i.id = q.id
      WHERE i.id IS NULL OR q.copies > i.owned_quantity - coalesce((
        SELECT sum(line.quantity) FROM app.hold_line line
        JOIN app.asset_hold h ON h.id = line.hold_id
        WHERE line.inventory_asset_id = i.id AND h.state = 'held'
      ), 0)
    ) THEN
      RETURN app.finish_account_command(receipt.id, false, jsonb_build_object('collection', 'not enough available copies'));
    END IF;
  END IF;

  accepted_at := clock_timestamp();
  FOR item IN SELECT v FROM jsonb_array_elements(p_inputs) v ORDER BY v->>'seatId' LOOP
    UPDATE app.match_seat SET source_revision_id = (item->>'revisionId')::uuid, deck_snapshot_ref = item->>'snapshotRef', deck_accepted_at = accepted_at WHERE id = (item->>'seatId')::uuid;
  END LOOP;
  UPDATE app.match m SET accepted_release_id = p_release, admission_qualification_ref = p_qualification, revision = m.revision + 1 WHERE m.id = p_match;
  RETURN app.finish_account_command(receipt.id, true, jsonb_build_object('resourceId', p_match, 'revision', (p_expected + 1)::text, 'releaseId', p_release, 'qualificationRef', p_qualification));
END $function$;

-- Acquire the write-conflicting lock last and bound both queuing and build time.
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
-- Both the pre-admission lock and final reservation search historical claims.
CREATE INDEX queue_entry_claimed_room ON app.queue_entry (claimed_room_id, id)
  WHERE claimed_room_id IS NOT NULL;

COMMIT;
