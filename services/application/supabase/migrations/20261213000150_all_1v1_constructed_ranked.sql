-- Phase 1: Full 1v1 Constructed Ranked support across all 13 1v1 Constructed formats
-- (standard, pioneer, modern, legacy, vintage, pauper, premodern, penny, oldschool,
-- pre-fire-modern, canadian-highlander, duel [Duel Commander], and tlr [Tiny Leaders Reborn]),
-- strict Collection/Ranked profile scoping in enqueue_matchmaking_command + enqueue_matchmaking_intent,
-- accept_match_decks parity, derived-format legality sync, and weekly Duel Commander scheduled events.

BEGIN;

-- 1. Expand app.native_room_policy_before_commander to all 13 1v1 Constructed formats + Limited,
-- enforcing Canadian Highlander (100+ singleton + <=10 points with fail-closed points table),
-- Duel Commander (1-2 distinct commanders with qty=1, 100 cards, banned-as-commander rejection),
-- and Tiny Leaders Reborn (1-2 distinct commanders with qty=1, 50 cards, <=10 sb, MV <= 3).
CREATE OR REPLACE FUNCTION app.native_room_policy_before_commander(
  p_terms jsonb,
  p_prepared jsonb,
  p_kind text
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  format_id_ uuid := (p_terms->'room'->>'formatId')::uuid;
  legality_id_ uuid := (p_prepared->>'legalityRevisionId')::uuid;
  selected uuid[];
  current_key text;
  proof text := p_prepared->>'qualificationRef';
  statuses jsonb;
  pool_rows jsonb;
  item jsonb;
  proof_row jsonb;
  has_custom_selected boolean;
  vintage_format_id uuid;
  rev_id uuid;
  cmd_count numeric;
  cmd_distinct bigint;
  main_count numeric;
  sb_count numeric;
  total_points numeric;
BEGIN
  SELECT f.key INTO current_key FROM app.format f WHERE f.id = format_id_ FOR SHARE;
  IF current_key IS NULL
     OR current_key NOT IN (
       'standard', 'pioneer', 'modern', 'legacy', 'vintage',
       'pauper', 'premodern', 'penny', 'oldschool', 'pre-fire-modern',
       'canadian-highlander', 'duel', 'tlr',
       'draft', 'sealed', 'cube'
     )
     OR split_part(proof, '/', 2) IS DISTINCT FROM current_key
     OR split_part(proof, '/', 1) IS DISTINCT FROM (
       CASE WHEN p_kind = 'ready' THEN 'native-constructed-ready-v1' ELSE 'native-constructed-ffa-candidate-v1' END
     ) THEN
    RETURN NULL;
  END IF;

  IF p_kind = 'ready' THEN
    selected := ARRAY[(p_prepared->>'selectedRevisionId')::uuid];
  ELSE
    SELECT array_agg(DISTINCT (s->>'selectedRevisionId')::uuid)
    INTO selected
    FROM jsonb_array_elements(p_terms->'slots') s;
  END IF;
  IF selected IS NULL OR array_position(selected, NULL) IS NOT NULL THEN
    RETURN NULL;
  END IF;

  has_custom_selected := EXISTS (
    SELECT 1 FROM unnest(selected) r(revision) WHERE app.deck_revision_has_custom_cards(r.revision)
  );
  IF has_custom_selected THEN
    IF current_key IN ('draft', 'sealed', 'cube', 'duel', 'tlr')
       OR COALESCE((p_terms->'room'->>'allowCustomCards')::boolean, false) IS NOT TRUE
       OR p_terms->'room'->>'mode' IS DISTINCT FROM 'open'
       OR COALESCE((p_terms->'room'->>'competitive')::boolean, true) IS TRUE
       OR EXISTS (
         SELECT 1 FROM app.deck_custom_entry ce
         JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
         WHERE ce.revision_id = ANY(selected) AND ce.section <> 'considering' AND NOT cr.stage2_playable
       ) THEN
      RETURN NULL;
    END IF;
  END IF;

  IF current_key IN ('draft', 'sealed', 'cube') THEN
    pool_rows := '[]'::jsonb;
    FOR item IN
      SELECT s FROM jsonb_array_elements(p_terms->'slots') s
      WHERE p_kind = 'countdown' OR (s->>'selectedRevisionId')::uuid = ANY(selected)
    LOOP
      IF item->>'controllerKind' IS DISTINCT FROM 'human' THEN
        RETURN NULL;
      END IF;
      proof_row := app.limited_match_seat_pool_proof(
        (p_terms->'room'->>'id')::uuid,
        (item->>'slotId')::uuid,
        (item->>'accountId')::uuid,
        format_id_,
        (p_prepared->>'releaseId')::uuid,
        (item->>'selectedRevisionId')::uuid
      );
      IF proof_row IS NULL THEN
        RETURN NULL;
      END IF;
      pool_rows := pool_rows || jsonb_build_array(proof_row);
    END LOOP;
    IF jsonb_array_length(pool_rows) = 0 THEN
      RETURN NULL;
    END IF;
  END IF;

  PERFORM id FROM app.legality_revision WHERE id = legality_id_ FOR SHARE;
  IF NOT FOUND THEN
    RETURN NULL;
  END IF;

  IF current_key = 'canadian-highlander' THEN
    SELECT id INTO vintage_format_id FROM app.format WHERE key = 'vintage';
  END IF;

  PERFORM l.id
  FROM app.card_legality l
  WHERE l.legality_revision_id = legality_id_
    AND (
      l.format_id = format_id_
      OR (current_key = 'canadian-highlander' AND vintage_format_id IS NOT NULL AND l.format_id = vintage_format_id)
    )
    AND l.definition_id IN (
      SELECT e.definition_id FROM app.deck_entry e
      WHERE e.revision_id = ANY(selected) AND e.section <> 'considering'
    )
  ORDER BY l.id FOR SHARE;

  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'revisionId', q.revision_id,
    'definitionId', q.definition_id,
    'quantity', q.copies::text,
    'status', q.status,
    'inCommander', q.in_commander
  ) ORDER BY q.revision_id, q.definition_id), '[]'::jsonb)
  INTO statuses
  FROM (
    SELECT
      e.revision_id,
      e.definition_id,
      sum(e.quantity) AS copies,
      bool_or(e.section = 'commander') AS in_commander,
      COALESCE(
        max(l_exact.status),
        CASE WHEN current_key = 'canadian-highlander' THEN max(l_vintage.status) ELSE NULL END
      ) AS status
    FROM app.deck_entry e
    LEFT JOIN app.card_legality l_exact
      ON l_exact.definition_id = e.definition_id
     AND l_exact.format_id = format_id_
     AND l_exact.legality_revision_id = legality_id_
    LEFT JOIN app.card_legality l_vintage
      ON current_key = 'canadian-highlander'
     AND vintage_format_id IS NOT NULL
     AND l_vintage.definition_id = e.definition_id
     AND l_vintage.format_id = vintage_format_id
     AND l_vintage.legality_revision_id = legality_id_
    WHERE e.revision_id = ANY(selected)
      AND e.section <> 'considering'
    GROUP BY e.revision_id, e.definition_id
  ) q;

  IF current_key NOT IN ('draft', 'sealed', 'cube') THEN
    IF (jsonb_array_length(statuses) = 0 AND NOT has_custom_selected)
       OR EXISTS (
         SELECT 1 FROM jsonb_array_elements(statuses) s
         WHERE COALESCE(s->>'status', '') NOT IN ('legal', 'restricted')
            OR (s->>'status' = 'restricted' AND (
                 current_key NOT IN ('vintage', 'oldschool', 'duel', 'tlr', 'canadian-highlander')
                 OR (s->>'quantity')::numeric > 1
                 OR (current_key IN ('duel', 'tlr') AND COALESCE((s->>'inCommander')::boolean, false))
               ))
       ) THEN
      RETURN NULL;
    END IF;
  END IF;

  -- Format-specific structural & points checks per selected revision.
  IF current_key = 'canadian-highlander' THEN
    IF NOT EXISTS (
      SELECT 1 FROM app.format_card_points p
      WHERE p.format_id = format_id_ AND p.legality_revision_id = legality_id_
    ) THEN
      RETURN NULL;
    END IF;
    FOREACH rev_id IN ARRAY selected LOOP
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e
        WHERE e.revision_id = rev_id AND e.section NOT IN ('main', 'considering')
      ) OR EXISTS (
        SELECT 1 FROM app.deck_custom_entry ce
        WHERE ce.revision_id = rev_id AND ce.section NOT IN ('main', 'considering')
      ) THEN
        RETURN NULL;
      END IF;
      SELECT COALESCE((SELECT sum(e.quantity) FROM app.deck_entry e WHERE e.revision_id = rev_id AND e.section = 'main'), 0)
           + COALESCE((SELECT sum(ce.quantity) FROM app.deck_custom_entry ce WHERE ce.revision_id = rev_id AND ce.section = 'main'), 0)
      INTO main_count;
      IF main_count < 100 THEN
        RETURN NULL;
      END IF;
      SELECT COALESCE(sum(e.quantity * p.points), 0) INTO total_points
      FROM app.deck_entry e
      JOIN app.format_card_points p
        ON p.definition_id = e.definition_id
       AND p.format_id = format_id_
       AND p.legality_revision_id = legality_id_
      WHERE e.revision_id = rev_id AND e.section = 'main';
      IF total_points > 10 THEN
        RETURN NULL;
      END IF;
    END LOOP;
  ELSIF current_key = 'duel' THEN
    FOREACH rev_id IN ARRAY selected LOOP
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e
        WHERE e.revision_id = rev_id AND e.section NOT IN ('commander', 'main', 'considering')
      ) THEN
        RETURN NULL;
      END IF;
      SELECT
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'commander'), 0),
        count(DISTINCT e.definition_id) FILTER (WHERE e.section = 'commander'),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'main'), 0)
      INTO cmd_count, cmd_distinct, main_count
      FROM app.deck_entry e
      WHERE e.revision_id = rev_id;
      IF cmd_count < 1 OR cmd_count > 2 OR cmd_distinct <> cmd_count OR (cmd_count + main_count) <> 100 THEN
        RETURN NULL;
      END IF;
    END LOOP;
  ELSIF current_key = 'tlr' THEN
    FOREACH rev_id IN ARRAY selected LOOP
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e
        WHERE e.revision_id = rev_id AND e.section NOT IN ('commander', 'main', 'sideboard', 'considering')
      ) THEN
        RETURN NULL;
      END IF;
      IF EXISTS (
        SELECT 1 FROM app.deck_entry e
        JOIN app.card_definition cd ON cd.id = e.definition_id
        WHERE e.revision_id = rev_id
          AND e.section <> 'considering'
          AND (cd.mana_value IS NULL OR cd.mana_value > 3)
      ) THEN
        RETURN NULL;
      END IF;
      SELECT
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'commander'), 0),
        count(DISTINCT e.definition_id) FILTER (WHERE e.section = 'commander'),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'main'), 0),
        COALESCE(sum(e.quantity) FILTER (WHERE e.section = 'sideboard'), 0)
      INTO cmd_count, cmd_distinct, main_count, sb_count
      FROM app.deck_entry e
      WHERE e.revision_id = rev_id;
      IF cmd_count < 1 OR cmd_count > 2 OR cmd_distinct <> cmd_count OR (cmd_count + main_count) <> 50 OR sb_count > 10 THEN
        RETURN NULL;
      END IF;
    END LOOP;
  END IF;

  RETURN jsonb_build_object(
    'formatId', format_id_,
    'formatKey', current_key,
    'legalityRevisionId', legality_id_,
    'cards', statuses
  ) || CASE WHEN pool_rows IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('seatPools', pool_rows) END;
END $$;

-- 2. Align app.accept_match_decks with native_room_policy_before_commander:
-- ignore 'considering' entries consistently (legality, CanLander section check, Collection ownership),
-- fix CanLander explicit-ban bypass via COALESCE(exact, vintage), fail closed when CanLander points
-- are absent on the legality revision, and enforce Duel Commander + Tiny Leaders Reborn rules.
CREATE OR REPLACE FUNCTION app.accept_match_decks(
  p_match uuid,
  p_expected numeric,
  p_release uuid,
  p_qualification text,
  p_inputs jsonb,
  p_request uuid
)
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
  cmd_count numeric;
  cmd_distinct bigint;
  main_count numeric;
  sb_count numeric;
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
       OR (has_custom AND (format_row.key IN ('draft', 'sealed', 'cube', 'duel', 'tlr') OR NOT source_match.allow_custom_cards OR source_match.mode <> 'open' OR source_match.competitive))
       OR (seat.controller_kind = 'human' AND (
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
         AND l_exact.legality_revision_id = source_match.legality_revision_id
        LEFT JOIN app.card_legality l_vintage
          ON format_row.key = 'canadian-highlander'
         AND vintage_format_id IS NOT NULL
         AND l_vintage.definition_id = e.definition_id
         AND l_vintage.format_id = vintage_format_id
         AND l_vintage.legality_revision_id = source_match.legality_revision_id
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
          AND p.legality_revision_id = source_match.legality_revision_id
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

  PERFORM i.id FROM app.inventory_asset i JOIN app.asset_owner o ON o.id = i.owner_id
  WHERE o.account_id = ANY(actors) ORDER BY i.id FOR NO KEY UPDATE OF i;

  IF source_match.mode = 'collection' AND EXISTS (
    SELECT 1 FROM jsonb_array_elements(p_inputs) input JOIN app.match_seat s ON s.id = (input->>'seatId')::uuid
    JOIN app.deck_entry e ON e.revision_id = (input->>'revisionId')::uuid
    WHERE s.controller_kind = 'human'
      AND e.section <> 'considering'
      AND NOT (format_row.key = 'commander' AND e.section = 'sideboard')
      AND NOT EXISTS (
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
END $function$;

-- 3. Enforce Collection + Competitive mode on Ranked-only matchmaking configuration keys in BOTH
-- app.enqueue_matchmaking_intent (authoritative core) and app.enqueue_matchmaking_command (safe
-- jsonb_typeof checks before traversing choices so malformed shapes never throw 22023).
DO $patch_enqueue_ranked_scope$
DECLARE
  intent_src text := replace(
    pg_get_functiondef('app.enqueue_matchmaking_intent(uuid,text,boolean,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
  intent_target text := 'OR (choice->>''maximumAiSeats'')::integer >= (configuration->>''seatCount'')::integer OR (p_competitive AND (choice->>''maximumAiSeats'') <> ''0'') THEN';
  cmd_src text := replace(
    pg_get_functiondef('app.enqueue_matchmaking_command(uuid,uuid,uuid,text,boolean,jsonb)'::regprocedure),
    chr(13),
    ''
  );
  old_cmd_block text := $o$  IF NOT is_replay AND (p_mode IS DISTINCT FROM 'collection' OR COALESCE(p_competitive, false) IS NOT TRUE)
     AND jsonb_typeof(p_alternatives) = 'array'
     AND EXISTS (
       SELECT 1
       FROM jsonb_array_elements(p_alternatives) alt,
            jsonb_array_elements(COALESCE(alt->'choices', '[]'::jsonb)) ch
       WHERE COALESCE(ch->>'configurationKey', '') ~ '-ranked-bo[13]$'
     ) THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('choice', 'Ranked queues require Collection mode.')
    );
  END IF;$o$;
  safe_cmd_block text := $s$  IF NOT is_replay AND (p_mode IS DISTINCT FROM 'collection' OR COALESCE(p_competitive, false) IS NOT TRUE)
     AND jsonb_typeof(p_alternatives) = 'array'
     AND EXISTS (
       SELECT 1
       FROM jsonb_array_elements(p_alternatives) alt
       CROSS JOIN LATERAL jsonb_array_elements(
         CASE WHEN jsonb_typeof(alt) = 'object' AND jsonb_typeof(alt->'choices') = 'array'
              THEN alt->'choices' ELSE '[]'::jsonb END
       ) ch
       WHERE jsonb_typeof(ch) = 'object'
         AND COALESCE(ch->>'configurationKey', '') ~ '-ranked-bo[13]$'
     ) THEN
    RETURN jsonb_build_object(
      'status', 'fail',
      'data', jsonb_build_object('choice', 'Ranked queues require Collection mode.')
    );
  END IF;$s$;
  cmd_target text := 'RETURN app.enqueue_matchmaking_intent(player.id, p_mode, p_competitive, p_alternatives, p_request);';
BEGIN
  -- Patch app.enqueue_matchmaking_intent so direct callers cannot bypass Ranked-only queue scoping.
  IF position('-ranked-bo[13]$' IN intent_src) = 0 THEN
    IF position(intent_target IN intent_src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice Ranked mode guard into app.enqueue_matchmaking_intent';
    END IF;
    intent_src := replace(
      intent_src,
      intent_target,
      intent_target || E'\n        -- Ranked-only configuration keys require Collection + competitive.\n'
    );
    intent_src := replace(
      intent_src,
      'OR (p_competitive AND (choice->>''maximumAiSeats'') <> ''0'') THEN',
      'OR (p_competitive AND (choice->>''maximumAiSeats'') <> ''0'') OR (COALESCE(choice->>''configurationKey'', '''') ~ ''-ranked-bo[13]$'' AND (p_mode IS DISTINCT FROM ''collection'' OR NOT p_competitive)) THEN'
    );
    EXECUTE intent_src;
  END IF;

  -- Patch or upgrade app.enqueue_matchmaking_command with malformed-JSON-safe guard.
  IF position(old_cmd_block IN cmd_src) > 0 THEN
    cmd_src := replace(cmd_src, old_cmd_block, safe_cmd_block);
    EXECUTE cmd_src;
  ELSIF position('Ranked queues require Collection mode' IN cmd_src) = 0 THEN
    IF position(cmd_target IN cmd_src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice Ranked mode guard into app.enqueue_matchmaking_command';
    END IF;
    cmd_src := replace(cmd_src, cmd_target, safe_cmd_block || E'\n\n  ' || cmd_target);
    EXECUTE cmd_src;
  END IF;
END $patch_enqueue_ranked_scope$;

-- 4. Ensure derived formats (canadian-highlander, pre-fire-modern) and CanLander points have rows
-- on the latest legality revision ONLY when that revision is not yet referenced by app.match
-- (respecting guard_reference_dictionary immutability).
DO $sync_derived_legality$
DECLARE
  v_latest_rev uuid;
  v_fmt record;
  v_source_rev uuid;
BEGIN
  SELECT id INTO v_latest_rev
  FROM app.legality_revision
  ORDER BY effective_at DESC, id DESC
  LIMIT 1;
  IF v_latest_rev IS NULL THEN
    RETURN;
  END IF;
  IF EXISTS (SELECT 1 FROM app.match WHERE legality_revision_id = v_latest_rev) THEN
    RETURN;
  END IF;

  FOR v_fmt IN
    SELECT id, key FROM app.format WHERE key IN ('canadian-highlander', 'pre-fire-modern')
  LOOP
    IF NOT EXISTS (
      SELECT 1 FROM app.card_legality
      WHERE format_id = v_fmt.id AND legality_revision_id = v_latest_rev
    ) THEN
      SELECT cl.legality_revision_id INTO v_source_rev
      FROM app.card_legality cl
      JOIN app.legality_revision lr ON lr.id = cl.legality_revision_id
      WHERE cl.format_id = v_fmt.id
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;

      IF v_source_rev IS NOT NULL THEN
        INSERT INTO app.card_legality (legality_revision_id, format_id, definition_id, status)
        SELECT v_latest_rev, cl.format_id, cl.definition_id, cl.status
        FROM app.card_legality cl
        WHERE cl.format_id = v_fmt.id AND cl.legality_revision_id = v_source_rev
        ON CONFLICT DO NOTHING;
      END IF;
    END IF;

    IF v_fmt.key = 'canadian-highlander' AND NOT EXISTS (
      SELECT 1 FROM app.format_card_points
      WHERE format_id = v_fmt.id AND legality_revision_id = v_latest_rev
    ) THEN
      SELECT p.legality_revision_id INTO v_source_rev
      FROM app.format_card_points p
      JOIN app.legality_revision lr ON lr.id = p.legality_revision_id
      WHERE p.format_id = v_fmt.id
      ORDER BY lr.effective_at DESC, lr.id DESC
      LIMIT 1;

      IF v_source_rev IS NOT NULL THEN
        INSERT INTO app.format_card_points (legality_revision_id, format_id, definition_id, points)
        SELECT v_latest_rev, p.format_id, p.definition_id, p.points
        FROM app.format_card_points p
        WHERE p.format_id = v_fmt.id AND p.legality_revision_id = v_source_rev
        ON CONFLICT DO NOTHING;
      END IF;
    END IF;
  END LOOP;
END $sync_derived_legality$;

-- 5. Schedule weekly Duel Commander Swiss events (0=Monday..6=Sunday convention matching wed-commander-b3-eu / wed-modern-na).
INSERT INTO app.collection_event_schedule (
  slot_key, weekday, utc_hour, flight_label, event_kind, title, format_key,
  entry_coins, burn_coins, house_bonus_coins, house_bonus_max_players,
  required_product_kind, required_product_qty, min_players, max_players,
  trophy_title, enabled, anchor_tz, anchor_weekday, anchor_hour
) VALUES
  (
    'wed-duel-commander-eu', 2, 18, 'Europe Prime', 'weekly_swiss',
    'Duel Commander', 'duel',
    500, 0, 150, 64, NULL, 0, 4, 64,
    'Duel Commander Champion', true, 'Europe/Berlin', 2, 19
  ),
  (
    'wed-duel-commander-na', 3, 1, 'Americas Prime', 'weekly_swiss',
    'Duel Commander', 'duel',
    500, 0, 150, 64, NULL, 0, 4, 64,
    'Duel Commander Champion', true, 'America/New_York', 2, 21
  )
ON CONFLICT (slot_key) DO UPDATE SET
  weekday = EXCLUDED.weekday,
  utc_hour = EXCLUDED.utc_hour,
  anchor_tz = EXCLUDED.anchor_tz,
  anchor_weekday = EXCLUDED.anchor_weekday,
  anchor_hour = EXCLUDED.anchor_hour;

NOTIFY pgrst, 'reload schema';
COMMIT;
