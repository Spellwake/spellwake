-- Phase 2: 4-player cEDH (Commander) Competitive Ranked support.
-- 1) Expands app.native_constructed_room_policy so Commander accepts either casual Open Play (2-6p)
--    or 4-player Collection Competitive Ranked cEDH (exact 4 distinct human accounts, zero AI,
--    zero custom cards, no teams, non-pilot release).
-- 2) Expands countdownQualificationRef format regex in qualify_native_room_before_commander and
--    qualify_native_room_command to cover all 19 League Ranking formats (+ cube).
-- 3) Seeds immutable 4-seat cEDH Ranked table_profile_revision (commander-ranked-bo1) whenever the
--    qualified Commander profile and Commander format are present.

BEGIN;

-- 1. Update app.native_constructed_room_policy to permit 4-player Collection Competitive cEDH
-- alongside casual Open Play Commander, while strictly rejecting AI seats, teams, custom cards,
-- or non-4-player pods in competitive Commander.
CREATE OR REPLACE FUNCTION app.native_constructed_room_policy(
  p_terms jsonb,
  p_prepared jsonb,
  p_kind text
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  format_id_ uuid := (p_terms->'room'->>'formatId')::uuid;
  legality_id_ uuid := (p_prepared->>'legalityRevisionId')::uuid;
  selected uuid[];
  current_key text;
  proof text := p_prepared->>'qualificationRef';
  statuses jsonb;
  has_custom_selected boolean;
  is_pilot_release boolean;
  is_ranked_cedh boolean := false;
BEGIN
  IF EXISTS (
    SELECT 1 FROM app.room lobby JOIN app.private_pilot_profile private_format
      ON private_format.format_id = lobby.format_id AND private_format.hide_format
    WHERE lobby.id = (p_terms->'room'->>'id')::uuid AND NOT EXISTS (
      SELECT 1 FROM app.private_pilot_profile profile
      WHERE profile.profile_id = lobby.profile_id AND profile.format_id = lobby.format_id
    )
  ) THEN RETURN NULL; END IF;
  IF EXISTS (
    SELECT 1 FROM app.room lobby JOIN app.private_pilot_profile profile ON profile.profile_id = lobby.profile_id
    WHERE lobby.id = (p_terms->'room'->>'id')::uuid AND (
      profile.format_id <> lobby.format_id OR profile.release_id IS DISTINCT FROM (p_prepared->>'releaseId')::uuid
      OR lobby.visibility <> 'private' OR lobby.mode <> 'open' OR lobby.structure <> 'bo1' OR lobby.competitive
      OR EXISTS (
        SELECT 1 FROM (
          SELECT slot->>'controllerKind' AS controller, (slot->>'accountId')::uuid AS account
          FROM jsonb_array_elements(p_terms->'slots') slot ORDER BY slot->>'accountId'
        ) member
        WHERE member.controller IS DISTINCT FROM 'human'
          OR (member.account IS NOT NULL AND NOT app.lock_private_pilot_grant(profile.release_id, member.account, profile.commander))
      )
    )
  ) THEN RETURN NULL; END IF;

  SELECT f.key INTO current_key FROM app.format f WHERE f.id = format_id_ FOR SHARE;
  IF current_key IS DISTINCT FROM 'commander' THEN
    RETURN app.native_room_policy_before_commander(p_terms, p_prepared, p_kind);
  END IF;
  IF split_part(proof, '/', 2) IS DISTINCT FROM current_key
     OR split_part(proof, '/', 1) IS DISTINCT FROM (CASE WHEN p_kind = 'ready' THEN 'native-constructed-ready-v1' ELSE 'native-constructed-ffa-candidate-v1' END) THEN
    RETURN NULL;
  END IF;

  IF p_kind = 'ready' THEN
    selected := ARRAY[(p_prepared->>'selectedRevisionId')::uuid];
  ELSE
    SELECT array_agg(DISTINCT (s->>'selectedRevisionId')::uuid) INTO selected FROM jsonb_array_elements(p_terms->'slots') s;
  END IF;
  IF selected IS NULL OR array_position(selected, NULL) IS NOT NULL THEN RETURN NULL; END IF;

  has_custom_selected := EXISTS (
    SELECT 1 FROM unnest(selected) r(revision) WHERE app.deck_revision_has_custom_cards(r.revision)
  );
  IF has_custom_selected AND (
    COALESCE((p_terms->'room'->>'allowCustomCards')::boolean, false) IS NOT TRUE
    OR p_terms->'room'->>'mode' IS DISTINCT FROM 'open'
    OR COALESCE((p_terms->'room'->>'competitive')::boolean, true) IS TRUE
    OR EXISTS (
      SELECT 1 FROM app.deck_custom_entry ce
      JOIN app.custom_card_revision cr ON cr.id = ce.custom_card_revision_id
      WHERE ce.revision_id = ANY(selected) AND ce.section <> 'considering' AND NOT cr.stage2_playable
    )
  ) THEN
    RETURN NULL;
  END IF;

  IF current_key = 'commander' THEN
    IF split_part(proof, '/', 3) IS DISTINCT FROM ('sha256:' || encode(sha256(convert_to(p_prepared->>'sourceHash', 'UTF8')), 'hex')) THEN
      RETURN NULL;
    END IF;
    is_pilot_release := EXISTS (
      SELECT 1 FROM app.private_pilot_profile ppp
      WHERE ppp.release_id = (p_prepared->>'releaseId')::uuid
    ) OR EXISTS (
      SELECT 1 FROM app.commander_pilot_member cpm
      WHERE cpm.release_id = (p_prepared->>'releaseId')::uuid
    );
    is_ranked_cedh := EXISTS (
      SELECT 1 FROM app.room room
      JOIN app.table_profile_revision tpr ON tpr.id = room.profile_id
      WHERE room.id = (p_terms->'room'->>'id')::uuid
        AND room.visibility = 'private'
        AND room.mode = 'collection'
        AND room.structure = 'bo1'
        AND room.competitive
        AND room.queue_claim_receipt_id IS NOT NULL
        AND NOT room.allow_custom_cards
        AND tpr.key = 'commander_ffa'
        AND tpr.revision_ref = 'commander-ranked-bo1-v1'
        AND tpr.minimum_seats = 4
        AND tpr.seat_capacity = 4
    );
    IF is_ranked_cedh THEN
      IF is_pilot_release
         OR jsonb_array_length(p_terms->'slots') <> 4
         OR EXISTS (
           SELECT 1 FROM jsonb_array_elements(p_terms->'slots') s
           WHERE s->>'teamRef' IS NOT NULL
              OR s->>'controllerKind' IS DISTINCT FROM 'human'
              OR s->>'accountId' IS NULL
         )
         OR (
           SELECT count(DISTINCT s->>'accountId')
           FROM jsonb_array_elements(p_terms->'slots') s
         ) <> 4 THEN
        RETURN NULL;
      END IF;
    ELSIF NOT EXISTS (
      SELECT 1 FROM app.room room
      JOIN app.table_profile_revision tpr ON tpr.id = room.profile_id
      WHERE room.id = (p_terms->'room'->>'id')::uuid
        AND room.visibility = 'private'
        AND room.mode = 'open'
        AND room.structure = 'bo1'
        AND NOT room.competitive
        AND tpr.revision_ref IS DISTINCT FROM 'commander-ranked-bo1-v1'
    )
       OR jsonb_array_length(p_terms->'slots') > 6
       OR (is_pilot_release AND EXISTS (SELECT 1 FROM jsonb_array_elements(p_terms->'slots') s
         WHERE NOT EXISTS (SELECT 1 FROM app.commander_pilot_member member
           WHERE member.release_id = (p_prepared->>'releaseId')::uuid AND member.account_id = (s->>'accountId')::uuid)))
       OR EXISTS (SELECT 1 FROM jsonb_array_elements(p_terms->'slots') s
         WHERE s->>'teamRef' IS NOT NULL OR (
           s->>'controllerKind' IS DISTINCT FROM 'human' AND NOT EXISTS (
             SELECT 1 FROM app.room room JOIN app.room_slot slot ON slot.room_id = room.id
             WHERE room.id = (p_terms->'room'->>'id')::uuid AND room.launch_event_id IS NOT NULL
               AND NOT is_pilot_release AND p_kind <> 'ready'
               AND s->>'controllerKind' = 'ai' AND slot.controller_kind = 'ai'
               AND slot.id = (s->>'slotId')::uuid AND slot.sponsor_id = room.host_id
               AND slot.deck_revision_id = (s->>'selectedRevisionId')::uuid
               AND app.ai_slot_ready(slot.id)
           )
         )) THEN
      RETURN NULL;
    END IF;

    IF EXISTS (
      SELECT 1 FROM unnest(selected) r(revision)
      CROSS JOIN LATERAL (
        SELECT
          COALESCE((SELECT sum(e.quantity) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section NOT IN ('considering', 'sideboard')), 0)
            + COALESCE((SELECT sum(ce.quantity) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section NOT IN ('considering', 'sideboard')), 0) AS cards,
          (SELECT count(*) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section = 'commander' AND e.quantity = 1)
            + (SELECT count(*) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section = 'commander' AND ce.quantity = 1) AS commanders,
          (SELECT count(*) FROM app.deck_entry e WHERE e.revision_id = r.revision AND e.section NOT IN ('main', 'considering', 'sideboard') AND (e.section <> 'commander' OR e.quantity <> 1))
            + (SELECT count(*) FROM app.deck_custom_entry ce WHERE ce.revision_id = r.revision AND ce.section NOT IN ('main', 'considering', 'sideboard') AND (ce.section <> 'commander' OR ce.quantity <> 1)) AS invalid
      ) sizes
      WHERE sizes.cards <> 100 OR sizes.commanders NOT BETWEEN 1 AND 2 OR sizes.invalid <> 0
    ) THEN
      RETURN NULL;
    END IF;
  END IF;

  PERFORM id FROM app.legality_revision WHERE id = legality_id_ AND (current_key <> 'commander' OR effective_at <= statement_timestamp()) FOR SHARE;
  IF NOT FOUND THEN RETURN NULL; END IF;
  PERFORM l.id FROM app.card_legality l WHERE l.format_id = format_id_ AND l.legality_revision_id = legality_id_
    AND l.definition_id IN (SELECT e.definition_id FROM app.deck_entry e WHERE e.revision_id = ANY(selected) AND e.section NOT IN ('considering', 'sideboard'))
    ORDER BY l.id FOR SHARE;
  SELECT COALESCE(jsonb_agg(jsonb_build_object(
    'revisionId', q.revision_id, 'definitionId', q.definition_id, 'quantity', q.copies::text, 'status', l.status
  ) ORDER BY q.revision_id, q.definition_id), '[]'::jsonb)
  INTO statuses
  FROM (SELECT e.revision_id, e.definition_id, sum(e.quantity) copies FROM app.deck_entry e
        WHERE e.revision_id = ANY(selected) AND e.section NOT IN ('considering', 'sideboard')
        GROUP BY e.revision_id, e.definition_id) q
  LEFT JOIN app.card_legality l ON l.definition_id = q.definition_id AND l.format_id = format_id_ AND l.legality_revision_id = legality_id_;
  IF (jsonb_array_length(statuses) = 0 AND NOT has_custom_selected)
     OR EXISTS (SELECT 1 FROM jsonb_array_elements(statuses) s WHERE COALESCE(s->>'status', '') NOT IN ('legal', 'restricted')
       OR (s->>'status' = 'restricted' AND (current_key = 'commander' OR (s->>'quantity')::numeric > 1))) THEN
    RETURN NULL;
  END IF;
  RETURN jsonb_build_object('formatId', format_id_, 'formatKey', current_key, 'legalityRevisionId', legality_id_, 'cards', statuses);
END $function$;

-- 2. Expand countdownQualificationRef format regex in both qualify_native_room_before_commander
-- and qualify_native_room_command so all 19 League Ranking formats (+ cube) can auto-start countdown
-- when the final player clicks Ready.
DO $patch_countdown_format_regex$
DECLARE
  fn_before text := replace(
    pg_get_functiondef('app.qualify_native_room_before_commander(uuid,uuid,uuid,jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  fn_cmd text := replace(
    pg_get_functiondef('app.qualify_native_room_command(uuid,uuid,uuid,jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  old_before text := '^native-constructed-ffa-candidate-v1/(standard|pioneer|modern|legacy|vintage|draft|cube)/sha256:[0-9a-f]{64}$';
  old_cmd text := '^native-constructed-ffa-candidate-v1/(standard|pioneer|modern|legacy|vintage|draft|cube|commander)/sha256:[0-9a-f]{64}$';
  expanded text := '^native-constructed-ffa-candidate-v1/(standard|pioneer|modern|legacy|vintage|pauper|premodern|penny|oldschool|pre-fire-modern|canadian-highlander|duel|tlr|draft|sealed|cube|commander|predh|oathbreaker|paupercommander)/sha256:[0-9a-f]{64}$';
BEGIN
  IF position(old_before IN fn_before) > 0 THEN
    fn_before := replace(fn_before, old_before, expanded);
    EXECUTE fn_before;
  END IF;
  IF position(old_cmd IN fn_cmd) > 0 THEN
    fn_cmd := replace(fn_cmd, old_cmd, expanded);
    EXECUTE fn_cmd;
  END IF;
END $patch_countdown_format_regex$;

-- 3. Fix app.read_commander_clock_page to sweep 3-to-6 player Commander games (not only = 3)
-- so 4-player cEDH Ranked and casual 4p Commander pods enforce AFK opening-response deadlines.
DO $patch_commander_clock_page$
DECLARE
  clock_src text := replace(
    pg_get_functiondef('app.read_commander_clock_page(uuid,text,uuid,integer)'::regprocedure),
    chr(13),
    ''
  );
  old_seat_check text := 'AND (SELECT count(*) FROM app.match_seat WHERE match_id=m.id)=3';
  new_seat_check text := 'AND (SELECT count(*) FROM app.match_seat WHERE match_id=m.id) BETWEEN 3 AND 6';
BEGIN
  IF position(old_seat_check IN clock_src) > 0 THEN
    clock_src := replace(clock_src, old_seat_check, new_seat_check);
    EXECUTE clock_src;
  END IF;
END $patch_commander_clock_page$;

-- 4. Seed dedicated immutable 4-seat cEDH Ranked table_profile_revision whenever a qualified
-- Commander profile with a sha256 admission_qualification_ref and commander format exist.
DO $seed_cedh_ranked_profile$
DECLARE
  v_base app.table_profile_revision;
  v_cmd_format_id uuid;
BEGIN
  SELECT * INTO v_base
  FROM app.table_profile_revision
  WHERE key = 'commander_ffa'
    AND revision_ref <> 'commander-ranked-bo1-v1'
    AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
  ORDER BY (id = '22222222-2222-4222-8222-222222222201'::uuid) DESC, id ASC
  LIMIT 1;
  SELECT id INTO v_cmd_format_id FROM app.format WHERE key = 'commander';

  IF v_base.id IS NOT NULL
     AND v_cmd_format_id IS NOT NULL THEN
    INSERT INTO app.table_profile_revision (
      id,
      key,
      revision_ref,
      rules_ref,
      planar_pool_ref,
      minimum_seats,
      seat_capacity,
      admission_qualification_ref,
      matchmaking_config,
      entry_unit,
      sides_per_match,
      min_seats_per_match,
      max_seats_per_match,
      is_asymmetric_roles,
      allows_multi_round,
      requires_scheme_pool,
      supports_planechase,
      supports_roi,
      engine_supported
    ) VALUES (
      '22222222-2222-4222-8222-222222222204'::uuid,
      'commander_ffa',
      'commander-ranked-bo1-v1',
      v_base.rules_ref,
      NULL,
      4,
      4,
      v_base.admission_qualification_ref,
      jsonb_build_object(
        'version', 'matchmaking-profile-v1',
        'influence', 'none',
        'planechase', false,
        'qualificationRef', v_base.admission_qualification_ref,
        'configurations', jsonb_build_array(
          jsonb_build_object(
            'key', 'commander-ranked-bo1',
            'formatId', v_cmd_format_id::text,
            'seatCount', '4',
            'structure', 'bo1',
            'teams', jsonb_build_array(NULL, NULL, NULL, NULL)
          )
        )
      ),
      'solo',
      NULL,
      4,
      4,
      false,
      true,
      false,
      false,
      false,
      true
    )
    ON CONFLICT DO NOTHING;
  END IF;
END $seed_cedh_ranked_profile$;

NOTIFY pgrst, 'reload schema';
COMMIT;
