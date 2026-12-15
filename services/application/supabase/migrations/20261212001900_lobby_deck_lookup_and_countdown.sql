BEGIN;

-- A new release adds ~34k programs under one previously unseen key. Until
-- auto-analyze catches up the planner estimates one row and can scan the
-- entire release per deck entry. Publish the distribution with the catalog.
DO $publish$
DECLARE
  src text := pg_get_functiondef('app.register_dynamic_commander_release(uuid,text,text,text,text,text)'::regprocedure);
  marker text := 'UPDATE app.dynamic_commander_input SET current_release=false';
BEGIN
  IF cardinality(string_to_array(src,marker)) <> 2 THEN
    RAISE EXCEPTION 'Unexpected Commander publication';
  END IF;
  EXECUTE replace(src,marker, E'ANALYZE app.release_card_program (release_id);\n  ' || marker);
END $publish$;
ANALYZE app.release_card_program (release_id);

-- Rank the small pool before validating cards. Filtering a random ordering
-- preserves the draw among eligible decks at each priority. Stop at the
-- first legal revision instead of checking every card in every deck, for
-- every seat. Keep the selector's existing tier, bracket and exclusion rules.
DO $draw$
DECLARE
  src text := replace(pg_get_functiondef('app.select_ai_pool_deck(jsonb)'::regprocedure), chr(13), '');
  first_col integer := position(E'  SELECT\n    pool.deck_id,' IN src);
BEGIN
  IF first_col = 0 OR position('AND pool.stage2_verified' IN src) < first_col
      OR position('AND req_legality IS NOT NULL THEN' IN substr(src,first_col)) = 0 THEN
    RAISE EXCEPTION 'Unexpected AI pool selection';
  END IF;
  -- Retain the shared input parser, tier policy and legality resolution.
  EXECUTE left(src,first_col-1) || $draw_body$
  FOR chosen IN
    SELECT
      pool.deck_id,
      r.id AS deck_revision_id,
      pool.format_key,
      pool.tier,
      power.bracket AS resolved_bracket,
      pool.commander_names,
      pool.color_identity,
      pool.includes_ub,
      pool.source_provider,
      pool.legality_revision_id
    FROM app.ai_system_pool_entry pool
    JOIN app.deck d ON d.id = pool.deck_id AND d.source_kind = 'system_pool'
    JOIN app.format f ON f.id = d.format_id AND f.key = pool.format_key
    JOIN app.deck_revision r ON r.id = d.current_revision_id AND r.sealed_at IS NOT NULL
    LEFT JOIN app.deck_bracket_assessment assessment ON assessment.deck_revision_id = r.id
    CROSS JOIN LATERAL (
      SELECT greatest(pool.commander_bracket, assessment.deterministic_floor, assessment.assessed_bracket) AS bracket
    ) power
    WHERE d.format_id = fmt_id
      AND d.mode = 'open'
      AND pool.active
      AND pool.stage2_verified
      AND (req_tier IS NULL OR pool.tier = req_tier)
      AND (NOT (play_mode = 'collection' AND welcome_active AND fmt_key = 'commander') OR coalesce(power.bracket, 2) <= 2)
      AND (allow_ub OR NOT pool.includes_ub)
      AND (req_archetype IS NULL OR req_archetype = ANY(pool.archetype_tags))
      AND (NOT has_color_filter OR (pool.color_identity <@ req_colors AND req_colors <@ pool.color_identity))
      -- Only enforce exact bracket on Commander where brackets 1..5 are defined.
      AND (NOT exact_bracket OR fmt_key <> 'commander' OR target_bracket IS NULL OR power.bracket = target_bracket)
    ORDER BY
      (
        pool.deck_id = ANY(exclude_deck_ids)
        OR r.id = ANY(exclude_rev_ids)
        OR EXISTS (
          SELECT 1 FROM app.deck_entry cmd
          WHERE cmd.revision_id = r.id
            AND cmd.section = 'commander'
            AND cmd.definition_id = ANY(exclude_cmd_defs)
        )
      ),
      CASE WHEN fmt_key = 'commander' AND target_bracket IS NOT NULL AND power.bracket IS NOT NULL
        THEN abs(power.bracket - target_bracket)
        ELSE 0
      END,
      random()
  LOOP
    IF fmt_key = 'commander' AND req_legality IS NOT NULL THEN
      CONTINUE WHEN NOT EXISTS (SELECT FROM app.deck_entry de WHERE de.revision_id = chosen.deck_revision_id AND de.section = 'commander')
      OR EXISTS (
        SELECT 1
        FROM app.deck_entry de
        LEFT JOIN app.card_legality cl
          ON cl.definition_id = de.definition_id
          AND cl.format_id = fmt_id AND cl.legality_revision_id = resolved_legality
        WHERE de.revision_id = chosen.deck_revision_id
        GROUP BY de.definition_id, cl.status
        HAVING bool_or(de.printing_id IS NULL)
          OR coalesce(cl.status, 'not_legal') NOT IN ('legal','restricted')
          OR (cl.status = 'restricted' AND
              (sum(de.quantity) > 1 OR bool_or(de.section <> 'commander')))
      );
    ELSE
      CONTINUE WHEN chosen.legality_revision_id IS DISTINCT FROM resolved_legality;
    END IF;
    CONTINUE WHEN EXISTS (
      SELECT 1 FROM app.deck_entry de
      JOIN app.card_definition c ON c.id = de.definition_id
      WHERE de.revision_id = chosen.deck_revision_id
        AND (
          c.stage2_playable IS FALSE
          OR (fmt_key <> 'commander' AND c.stage2_playable IS NOT TRUE)
          OR (
            fmt_key = 'commander' AND req_release IS NOT NULL AND NOT EXISTS (
              SELECT 1 FROM app.card_definition_revision cr
              JOIN app.release_card_program cp
                ON cp.definition_revision_id = cr.id AND cp.release_id = req_release
              WHERE cr.definition_id = de.definition_id
            )
          )
        )
    );

    RETURN jsonb_build_object(
      'found', true,
      'deckId', chosen.deck_id,
      'deckRevisionId', chosen.deck_revision_id,
      'formatKey', chosen.format_key,
      'tier', chosen.tier,
      'commanderBracket', chosen.resolved_bracket,
      'commanderNames', to_jsonb(chosen.commander_names),
      'colorIdentity', to_jsonb(chosen.color_identity),
      'includesUb', chosen.includes_ub,
      'sourceProvider', chosen.source_provider
    );
  END LOOP;
  RETURN jsonb_build_object('found', false, 'reason', 'empty_pool');
END $function$
$draw_body$;
END $draw$;

-- Distinguish client clock skew from a withdrawn Ready. The event row is
-- locked by start_event. Neither refusal consumes a reservation or starts a
-- match. All failure fields are strings per the application RPC contract.
DO $gate$
DECLARE
  src text := replace(pg_get_functiondef('app.start_event(uuid)'::regprocedure), chr(13), '');
  marker text := $old$IF ev.origin = 'player' AND (ev.countdown_ends_at IS NULL OR ev.countdown_ends_at > clock_timestamp()
    OR EXISTS (SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped
      AND controller_kind = 'human' AND NOT is_ready)) THEN
    RETURN jsonb_build_object('status','fail','data',jsonb_build_object('ready','Wait for the ready countdown.'));
  END IF;$old$;
BEGIN
  IF cardinality(string_to_array(src,marker)) <> 2 OR
     cardinality(string_to_array(src,'DECLARE problem text;')) <> 2 THEN
    RAISE EXCEPTION 'Unexpected player countdown gate';
  END IF;
  src := replace(src,marker,'');
  EXECUTE replace(src,'DECLARE problem text;',$new$IF ev.origin = 'player' THEN
    IF ev.countdown_ends_at IS NULL OR EXISTS (
      SELECT FROM app.event_participant WHERE event_id = ev.id AND NOT dropped
      AND controller_kind = 'human' AND NOT is_ready
    ) THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object('countdownCancelled','Waiting for players to be ready.'));
    END IF;
    IF ev.countdown_ends_at > clock_timestamp() THEN
      RETURN jsonb_build_object('status','fail','data',jsonb_build_object(
        'ready','Wait for the ready countdown.',
        'countdownEndsAt',ev.countdown_ends_at,
        'remainingMs',greatest(1,ceil(extract(epoch FROM ev.countdown_ends_at - clock_timestamp())*1000))::text));
    END IF;
  END IF;
  DECLARE problem text;$new$);
END $gate$;

COMMIT;
