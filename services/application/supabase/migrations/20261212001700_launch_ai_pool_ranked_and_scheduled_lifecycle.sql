-- Complete database support for:
-- 1. Dynamic catalog card_definition_revision backfill & ongoing sync (fixes 1,061 cEDH/Bracket 5 staples)
-- 2. Latest Commander legality discovery for dynamic release refresh
-- 3. Browserless scheduled event lifecycle sweeping with Commander release/legality pinning
-- 4. Durable matchmaking/room countdown, reserved opening, and match/rank handoff discovery
-- 5. Opening roll visibility for non-event matchmaking matches
BEGIN;

-- 1. Backfill missing card_definition_revision rows for dynamically synced cards
-- (e.g., Reserved List / pre-2003 cEDH staples added after initial seed).
INSERT INTO app.card_definition_revision (definition_id, revision_ref, rules_text_ref)
SELECT
  cd.id,
  'oracle:v1',
  COALESCE(NULLIF(btrim(cd.type_line), ''), cd.name)
FROM app.card_definition cd
WHERE NOT EXISTS (
  SELECT 1 FROM app.card_definition_revision r WHERE r.definition_id = cd.id
)
ON CONFLICT (definition_id, revision_ref) DO NOTHING;

-- Keep future dynamic Scryfall catalog syncs from creating orphan card_definitions
-- without a card_definition_revision row.
DO $patch_upsert$
DECLARE
  src text := replace(pg_get_functiondef('app.upsert_dynamic_catalogue_cards(jsonb,jsonb)'::regprocedure), chr(13), '');
  marker text := '      RETURNING id, mana_cost';
BEGIN
  IF position(marker IN src) = 0 THEN
    RAISE EXCEPTION 'Unexpected upsert_dynamic_catalogue_cards signature';
  END IF;
  src := replace(
    src,
    marker || E'\n    ),\n    updated_faces AS (',
    E'      RETURNING id, mana_cost, type_line, name\n' ||
    E'    ),\n' ||
    E'    ensured_revisions AS (\n' ||
    E'      INSERT INTO app.card_definition_revision (definition_id, revision_ref, rules_text_ref)\n' ||
    E'      SELECT u.id, ''oracle:v1'', COALESCE(NULLIF(btrim(u.type_line), ''''), u.name)\n' ||
    E'      FROM upserted u\n' ||
    E'      WHERE NOT EXISTS (\n' ||
    E'        SELECT 1 FROM app.card_definition_revision r WHERE r.definition_id = u.id\n' ||
    E'      )\n' ||
    E'      ON CONFLICT (definition_id, revision_ref) DO NOTHING\n' ||
    E'      RETURNING id\n' ||
    E'    ),\n' ||
    E'    updated_faces AS ('
  );
  EXECUTE src;
END $patch_upsert$;

-- 2. Resolve the latest effective Commander legality revision for dynamic release refresh.
CREATE OR REPLACE FUNCTION app.latest_commander_legality_revision()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT lr.id
  FROM app.legality_revision lr
  JOIN app.format f ON f.key = 'commander'
  WHERE lr.effective_at <= statement_timestamp()
    AND EXISTS (
      SELECT 1 FROM app.card_legality cl
      WHERE cl.legality_revision_id = lr.id
        AND cl.format_id = f.id
    )
  ORDER BY lr.effective_at DESC, lr.id DESC
  LIMIT 1;
$$;
REVOKE ALL ON FUNCTION app.latest_commander_legality_revision()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.latest_commander_legality_revision() TO service_role;

-- 3. Pass Commander release/legality pins into scheduled event AI backfill strictly for
-- Commander-format events, and expose a service-role wrapper so the Rust supervisor runs
-- scheduled deadlines reliably without pg_cron or an active browser.
DO $patch_backfill$
DECLARE
  src text := replace(pg_get_functiondef(
    'app.backfill_system_event_advanced_ai(uuid,uuid,uuid,integer,boolean)'::regprocedure), chr(13), '');
  target text := $t$'excludeRevisionIds', to_jsonb(picks)
      ));$t$;
BEGIN
  IF position('app.commander_release_pin' IN src) = 0 THEN
    IF position(target IN src) = 0 THEN
      RAISE EXCEPTION 'Unexpected backfill_system_event_advanced_ai body';
    END IF;
    src := replace(src, target, $r$'excludeRevisionIds', to_jsonb(picks)
      ) || CASE
        WHEN EXISTS (SELECT 1 FROM app.format f WHERE f.id = v_format_id AND f.key = 'commander')
          AND nullif(current_setting('app.commander_release_pin', true), '') IS NOT NULL
          AND nullif(current_setting('app.commander_legality_pin', true), '') IS NOT NULL
        THEN jsonb_build_object(
          'releaseId', current_setting('app.commander_release_pin', true),
          'legalityRevisionId', current_setting('app.commander_legality_pin', true)
        )
        ELSE '{}'::jsonb
      END);$r$);
    EXECUTE src;
  ELSIF position('f.key = ''commander''' IN src) = 0 THEN
    src := replace(
      src,
      $t$WHEN nullif(current_setting('app.commander_release_pin', true), '') IS NOT NULL$t$,
      $r$WHEN EXISTS (SELECT 1 FROM app.format f WHERE f.id = v_format_id AND f.key = 'commander')
          AND nullif(current_setting('app.commander_release_pin', true), '') IS NOT NULL$r$
    );
    EXECUTE src;
  END IF;
END $patch_backfill$;

CREATE OR REPLACE FUNCTION app.sweep_scheduled_events_service(
  p_commander_release uuid DEFAULT NULL,
  p_commander_legality uuid DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_calendar jsonb := '{}'::jsonb;
  v_collection jsonb := '{}'::jsonb;
  v_unified jsonb := '{}'::jsonb;
BEGIN
  IF p_commander_release IS NOT NULL AND p_commander_legality IS NOT NULL THEN
    PERFORM set_config('app.commander_release_pin', p_commander_release::text, true);
    PERFORM set_config('app.commander_legality_pin', p_commander_legality::text, true);
  ELSE
    PERFORM set_config('app.commander_release_pin', '', true);
    PERFORM set_config('app.commander_legality_pin', '', true);
  END IF;

  v_calendar := app.materialize_collection_calendar_horizon(14);
  v_collection := app.sweep_collection_event_lifecycle(0);
  v_unified := app.sweep_unified_event_lifecycle();

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'calendar', v_calendar,
      'collection', v_collection,
      'unified', v_unified
    )
  );
END $$;
REVOKE ALL ON FUNCTION app.sweep_scheduled_events_service(uuid, uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.sweep_scheduled_events_service(uuid, uuid) TO service_role;

-- 4. Discover due validated room countdowns (matchmaking & direct rooms) for start_validated_countdown,
-- matching the exact current room revision and returning the matched countdown receipt ID for
-- idempotent start_validated_countdown deduplication.
CREATE OR REPLACE FUNCTION app.read_due_validated_countdowns(p_limit integer DEFAULT 32)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  WITH clamped AS (
    SELECT least(greatest(coalesce(p_limit, 32), 1), 64) AS lim
  ),
  due AS (
    SELECT r.id AS room_id, r.revision, matched.receipt_id
    FROM app.room r
    CROSS JOIN clamped
    JOIN LATERAL (
      SELECT cr.id AS receipt_id
      FROM app.command_receipt cr
      WHERE cr.scope IN ('qualified_ready_intent_v1', 'qualified_countdown_intent_v1')
        AND cr.state = 'accepted'
        AND cr.target_ref = r.id::text
        AND (cr.normalized_source->>'targetId')::uuid = r.id
        AND cr.response_payload #>> '{data,revision}' = r.revision::text
        AND (
          cr.scope = 'qualified_countdown_intent_v1'
          OR cr.normalized_source ? 'roomStartPolicy'
        )
      ORDER BY cr.id DESC
      LIMIT 1
    ) matched ON true
    WHERE r.state = 'countdown'
      AND r.countdown_at IS NOT NULL
      AND r.countdown_at <= clock_timestamp()
    ORDER BY r.countdown_at ASC, r.id ASC
    LIMIT (SELECT lim FROM clamped)
  )
  SELECT jsonb_build_object(
    'items',
    COALESCE(
      (
        SELECT jsonb_agg(jsonb_build_object(
          'roomId', d.room_id,
          'revision', d.revision::text,
          'receiptId', d.receipt_id
        ))
        FROM due d
      ),
      '[]'::jsonb
    )
  );
$$;
REVOKE ALL ON FUNCTION app.read_due_validated_countdowns(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_due_validated_countdowns(integer) TO service_role;

-- 5. Discover reserved games ready to open across ALL formats (Commander + Constructed/Ranked/Limited),
-- prioritizing actionable openings (unrolled, AI chooser, decided, or expired choice) so waiting human
-- play/draw choices never head-of-line starve ready games.
CREATE OR REPLACE FUNCTION app.read_pending_native_openings(p_limit integer DEFAULT 32)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
  v_lim integer := least(greatest(coalesce(p_limit, 32), 1), 64);
  rec record;
  sel app.native_opening_selection;
  v_items jsonb := '[]'::jsonb;
BEGIN
  FOR rec IN
    SELECT g.id AS game_id, f.key AS format_key
    FROM app.game g
    JOIN app.match m ON m.id = g.match_id
    JOIN app.format f ON f.id = m.format_id
    LEFT JOIN app.native_opening_selection nos ON nos.game_id = g.id
    LEFT JOIN app.match_seat chooser ON chooser.id = nos.chooser_id
    WHERE g.state = 'reserved'
      AND m.state = 'ready'
      AND m.availability = 'available'
      AND m.reserved_game_id = g.id
      AND (
        nos.game_id IS NULL
        OR nos.first_id IS NOT NULL
        OR chooser.controller_kind = 'ai'
        OR (nos.choice_expires_at IS NOT NULL AND nos.choice_expires_at <= clock_timestamp())
      )
    ORDER BY
      CASE
        WHEN nos.first_id IS NOT NULL THEN 0
        WHEN chooser.controller_kind = 'ai' THEN 1
        WHEN nos.game_id IS NULL THEN 2
        ELSE 3
      END,
      g.id DESC
    LIMIT v_lim
  LOOP
    sel := app.ensure_native_opening_selection(rec.game_id);
    IF sel.game_id IS NOT NULL AND sel.first_id IS NULL AND EXISTS (
      SELECT 1 FROM app.match_seat ms
      WHERE ms.id = sel.chooser_id AND ms.controller_kind = 'ai'
    ) THEN
      PERFORM app.native_opening_seat_choice(sel.chooser_id, rec.game_id, true, NULL, NULL);
      SELECT * INTO sel FROM app.native_opening_selection WHERE game_id = rec.game_id;
    END IF;
    IF sel.game_id IS NOT NULL AND sel.first_id IS NOT NULL THEN
      v_items := v_items || jsonb_build_array(jsonb_build_object(
        'gameId', rec.game_id,
        'formatKey', rec.format_key
      ));
    END IF;
  END LOOP;
  RETURN jsonb_build_object('items', v_items);
END $$;
REVOKE ALL ON FUNCTION app.read_pending_native_openings(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_pending_native_openings(integer) TO service_role;

-- 6. Discover pending durable_handoff rows across ALL formats for deliver_native_match_handoff
-- so terminal games settle into match_result, Elo/rank updates, and competitive win rewards
-- without head-of-line starvation or unsafe UUID casts on composite source_ref values.
CREATE OR REPLACE FUNCTION app.read_pending_native_handoffs(p_limit integer DEFAULT 32)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  WITH clamped AS (
    SELECT least(greatest(coalesce(p_limit, 32), 1), 64) AS lim
  ),
  pending AS (
    SELECT h.id
    FROM app.durable_handoff h
    LEFT JOIN app.match_result mr
      ON h.destination = 'match_settlement'
     AND h.kind = 'match_outcome'
     AND mr.id::text = h.source_ref,
    clamped
    WHERE h.state = 'pending'
      AND (
        (h.destination = 'match_lifecycle' AND h.kind IN ('game_outcome', 'between_deadline'))
        OR (h.destination = 'match_settlement' AND h.kind = 'match_outcome')
        OR (
          h.destination = 'game_host'
          AND h.kind IN ('ready_match', 'reserved_game')
          AND EXISTS (
            SELECT 1
            FROM app.game g
            JOIN app.command_receipt cr
              ON cr.scope = 'native_opening_v1'
             AND cr.state = 'accepted'
             AND cr.target_ref = g.id::text
            WHERE g.match_id = h.match_id
          )
        )
      )
    ORDER BY
      CASE h.destination
        WHEN 'match_lifecycle' THEN 0
        WHEN 'match_settlement' THEN 1
        ELSE 2
      END,
      mr.rank_sequence ASC NULLS LAST,
      h.id ASC
    LIMIT (SELECT lim FROM clamped)
  )
  SELECT jsonb_build_object(
    'items',
    COALESCE((SELECT jsonb_agg(p.id) FROM pending p), '[]'::jsonb)
  );
$$;
REVOKE ALL ON FUNCTION app.read_pending_native_handoffs(integer)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_pending_native_handoffs(integer) TO service_role;

-- 7. Surface opening roll state in read_my_active_session for non-event matchmaking matches too.
DO $patch_active_session$
DECLARE
  src text := replace(pg_get_functiondef('app.read_my_active_session()'::regprocedure), chr(13), '');
  target text := 'WHERE m.id = (v_match->>''matchId'')::uuid AND m.event_id IS NOT NULL';
BEGIN
  IF position(target IN src) > 0 THEN
    src := replace(src, target, 'WHERE m.id = (v_match->>''matchId'')::uuid');
    EXECUTE src;
  END IF;
END $patch_active_session$;

-- 8. Queue-claimed matchmaking rooms (both players already auto-readied) use a snappy
-- 2-second countdown instead of a 10-second dead wait.
DO $patch_room_countdown$
DECLARE
  src text := replace(pg_get_functiondef('app.refresh_room_countdown(uuid,boolean)'::regprocedure), chr(13), '');
  target text := 'countdown_at = clock_timestamp() + interval ''10 seconds''';
BEGIN
  IF position(target IN src) > 0 THEN
    src := replace(
      src,
      target,
      'countdown_at = clock_timestamp() + CASE WHEN queue_claim_receipt_id IS NOT NULL THEN interval ''2 seconds'' ELSE interval ''10 seconds'' END'
    );
    EXECUTE src;
  END IF;
END $patch_room_countdown$;

-- 9. Project event lent decks with deck names for authorized event participants without
-- weakening app.deck row-level security.
CREATE OR REPLACE FUNCTION app.read_event_lent_decks_for_event(p_event_id uuid)
RETURNS jsonb
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
  SELECT jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'items', COALESCE(
        (
          SELECT jsonb_agg(jsonb_build_object(
            'id', eld.id,
            'participant_id', eld.participant_id,
            'deck_id', eld.deck_id,
            'deck_revision_id', eld.deck_revision_id,
            'deck', jsonb_build_object('name', COALESCE(d.name, ''))
          ) ORDER BY eld.id ASC)
          FROM app.event_lent_deck eld
          JOIN app.event ev ON ev.id = eld.event_id
          LEFT JOIN app.deck d ON d.id = eld.deck_id
          WHERE eld.event_id = p_event_id
            AND app.current_account_id() IS NOT NULL
            AND (
              ev.host_account_id = app.current_account_id()
              OR EXISTS (
                SELECT 1 FROM app.event_participant ep
                WHERE ep.event_id = p_event_id
                  AND ep.account_id = app.current_account_id()
                  AND NOT ep.dropped
              )
            )
            AND (
              ev.host_account_id = app.current_account_id()
              OR EXISTS (
                SELECT 1 FROM app.event_participant borrower
                WHERE borrower.id = eld.participant_id
                  AND borrower.account_id = app.current_account_id()
              )
            )
        ),
        '[]'::jsonb
      )
    )
  );
$$;
REVOKE ALL ON FUNCTION app.read_event_lent_decks_for_event(uuid)
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_event_lent_decks_for_event(uuid) TO authenticated;

NOTIFY pgrst, 'reload schema';
COMMIT;
