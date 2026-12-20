-- Complete server-side table admission across all Commander multiplayer variants
-- (including 3HG and 5-6p FFA), all command-zone Constructed formats (PreDH,
-- Pauper Commander, Oathbreaker, Duel Commander, Tiny Leaders Reborn), and
-- team tournament pairing profile selection (2HG / 3HG).

CREATE OR REPLACE FUNCTION app.seed_commander_teams() RETURNS void
LANGUAGE sql SET search_path = '' AS $$
  INSERT INTO app.table_profile_revision (
    id, key, revision_ref, rules_ref, minimum_seats, seat_capacity,
    admission_qualification_ref, entry_unit, sides_per_match,
    min_seats_per_match, max_seats_per_match, is_asymmetric_roles, allows_multi_round,
    supports_planechase, supports_roi, engine_supported
  )
  SELECT variant.id, variant.key, variant.revision, base.rules_ref,
    variant.min_seats, variant.max_seats, base.admission_qualification_ref,
    variant.entry_unit, variant.sides, variant.min_seats, variant.max_seats,
    false, variant.multi_round, true, variant.supports_roi, true
  FROM (
    SELECT rules_ref, admission_qualification_ref FROM app.table_profile_revision
    WHERE key = 'commander_ffa' AND revision_ref <> 'commander-ranked-bo1-v1'
      AND admission_qualification_ref ~ '^sha256:[0-9a-f]{64}$'
    ORDER BY (id = '22222222-2222-4222-8222-222222222201') DESC, id LIMIT 1
  ) base CROSS JOIN (VALUES
    ('22222222-2222-4222-8222-222222222206'::uuid, 'teams', 'commander-teams-v1', 2, 6, 'solo', NULL::integer, false, false),
    ('22222222-2222-4222-8222-222222222207'::uuid, 'alternating_teams', 'commander-alternating-teams-v1', 2, 6, 'solo', NULL::integer, false, false),
    ('22222222-2222-4222-8222-222222222208'::uuid, 'three_headed_giant', 'commander-3hg-v1', 6, 6, 'team_3', 2, true, false),
    ('22222222-2222-4222-8222-222222222209'::uuid, 'free_for_all', 'commander-ffa-6p-v1', 2, 6, 'solo', NULL::integer, false, true)
  ) variant(id, key, revision, min_seats, max_seats, entry_unit, sides, multi_round, supports_roi)
  ON CONFLICT (id) DO NOTHING;
$$;
SELECT app.seed_commander_teams();

DO $migration$
DECLARE
  src text;
  needle text;
BEGIN
  -- Allow team_ref on Commander 2HG and 3HG slots alongside Emperor/Archenemy/Teams.
  src := pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure);
  needle := $old$NOT IN ('emperor','archenemy','teams','alternating_teams')$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected Commander team policy in app.native_constructed_room_policy';
  END IF;
  EXECUTE replace(
    src,
    needle,
    $new$NOT IN ('emperor','archenemy','teams','alternating_teams','two_headed_giant','three_headed_giant')$new$
  );

  -- Extend non-Commander constructed room policy for PreDH, Pauper Commander, and Oathbreaker.
  src := pg_get_functiondef('app.native_room_policy_before_commander(jsonb,jsonb,text)'::regprocedure);

  needle := $old$'canadian-highlander', 'duel', 'tlr',$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected format list in app.native_room_policy_before_commander';
  END IF;
  src := replace(
    src,
    needle,
    $new$'canadian-highlander', 'duel', 'tlr', 'predh', 'paupercommander', 'oathbreaker',$new$
  );

  needle := $old$IF current_key IN ('draft', 'sealed', 'cube', 'duel', 'tlr')$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected custom-card guard in app.native_room_policy_before_commander';
  END IF;
  src := replace(
    src,
    needle,
    $new$IF current_key IN ('draft', 'sealed', 'cube', 'duel', 'tlr', 'predh', 'paupercommander', 'oathbreaker')$new$
  );

  needle := $old$current_key NOT IN ('vintage', 'oldschool', 'duel', 'tlr', 'canadian-highlander')$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected restricted guard in app.native_room_policy_before_commander';
  END IF;
  src := replace(
    src,
    needle,
    $new$current_key NOT IN ('vintage', 'oldschool', 'duel', 'tlr', 'canadian-highlander', 'paupercommander')$new$
  );

  needle := $old$OR (current_key IN ('duel', 'tlr') AND COALESCE((s->>'inCommander')::boolean, false))$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected commander restricted guard in app.native_room_policy_before_commander';
  END IF;
  src := replace(
    src,
    needle,
    $new$OR (current_key IN ('duel', 'tlr') AND COALESCE((s->>'inCommander')::boolean, false))
                  OR (current_key = 'paupercommander' AND NOT COALESCE((s->>'inCommander')::boolean, false))$new$
  );

  needle := $old$ELSIF current_key = 'duel' THEN$old$;
  IF strpos(src, needle) = 0 THEN
    RAISE EXCEPTION 'Unexpected duel branch in app.native_room_policy_before_commander';
  END IF;
  src := replace(
    src,
    needle,
    $new$ELSIF current_key = 'oathbreaker' THEN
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
       IF cmd_count <> 2 OR cmd_distinct <> 2 OR (cmd_count + main_count) <> 60 THEN
         RETURN NULL;
       END IF;
     END LOOP;
   ELSIF current_key IN ('duel', 'predh', 'paupercommander') THEN$new$
  );

  EXECUTE src;
END $migration$;

CREATE OR REPLACE FUNCTION app.read_pending_event_pairings_to_launch(p_limit integer DEFAULT 32)
RETURNS jsonb
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
  WITH clamped AS (
    SELECT least(greatest(coalesce(p_limit, 32), 1), 64) AS lim
  ),
  pairings AS (
    SELECT
      ep.event_id,
      ep.id AS pairing_id,
      NULL::smallint AS pod_number,
      ep.round_number,
      coalesce(
        f.key,
        CASE e.card_source
          WHEN 'booster_draft' THEN 'draft'
          WHEN 'cube_draft' THEN 'draft'
          WHEN 'sealed_deck' THEN 'sealed'
          WHEN 'cube_sealed' THEN 'sealed'
          ELSE ''
        END
      ) AS format_key,
      e.play_mode,
      e.origin,
      e.is_ranked,
      (pa.controller_kind <> 'human' OR pb.controller_kind <> 'human') AS has_ai,
      tpr.key AS profile_key,
      ep.created_at,
      ep.id AS sort_id
    FROM app.event_pairing ep
    JOIN app.event e ON e.id = ep.event_id
    LEFT JOIN app.format f ON f.id = e.format_id
    LEFT JOIN app.table_profile_revision tpr ON tpr.id = e.table_profile_revision_id
    JOIN app.event_participant pa ON pa.id = ep.participant_a_id
    JOIN app.event_participant pb ON pb.id = ep.participant_b_id
    WHERE e.state = 'running'
      AND e.tournament_structure <> 'single_match'
      AND ep.round_number = e.current_round
      AND NOT ep.is_bye
      AND ep.match_id IS NULL
      AND ep.state IN ('pending', 'checkin')
      AND NOT pa.dropped
      AND NOT pb.dropped
      AND (pa.controller_kind = 'human' OR pb.controller_kind = 'human')
  ),
  pods AS (
    SELECT
      ps.event_id,
      NULL::uuid AS pairing_id,
      ps.pod_number,
      ps.round_number,
      coalesce(
        f.key,
        CASE e.card_source
          WHEN 'booster_draft' THEN 'draft'
          WHEN 'cube_draft' THEN 'draft'
          WHEN 'sealed_deck' THEN 'sealed'
          WHEN 'cube_sealed' THEN 'sealed'
          ELSE ''
        END
      ) AS format_key,
      e.play_mode,
      e.origin,
      e.is_ranked,
      bool_or(p.controller_kind <> 'human') AS has_ai,
      tpr.key AS profile_key,
      min(ps.created_at) AS created_at,
      min(ps.id::text)::uuid AS sort_id
    FROM app.event_pod_seat ps
    JOIN app.event e ON e.id = ps.event_id
    LEFT JOIN app.format f ON f.id = e.format_id
    LEFT JOIN app.table_profile_revision tpr ON tpr.id = e.table_profile_revision_id
    JOIN app.event_participant p ON p.id = ps.participant_id
    WHERE e.state = 'running'
      AND e.tournament_structure = 'multiplayer_pods'
      AND ps.round_number = e.current_round
      AND ps.match_id IS NULL
      AND ps.state IN ('pending', 'checkin')
      AND NOT p.dropped
    GROUP BY ps.event_id, ps.pod_number, ps.round_number, f.key, e.card_source, e.play_mode, e.origin, e.is_ranked, tpr.key
    HAVING count(*) >= 2
       AND bool_or(p.controller_kind = 'human')
  ),
  combined AS (
    SELECT * FROM pairings
    UNION ALL
    SELECT * FROM pods
  )
  SELECT jsonb_build_object(
    'items',
    coalesce(
      (
        SELECT jsonb_agg(jsonb_build_object(
          'eventId', c.event_id,
          'pairingId', c.pairing_id,
          'podNumber', c.pod_number,
          'roundNumber', c.round_number,
          'formatKey', c.format_key,
          'playMode', c.play_mode,
          'origin', c.origin,
          'isRanked', c.is_ranked,
          'hasAi', c.has_ai,
          'profileKey', c.profile_key
        ) ORDER BY c.created_at ASC, c.sort_id ASC)
        FROM (
          SELECT * FROM combined
          ORDER BY created_at ASC, sort_id ASC
          LIMIT (SELECT lim FROM clamped)
        ) c
      ),
      '[]'::jsonb
    )
  );
$function$;
