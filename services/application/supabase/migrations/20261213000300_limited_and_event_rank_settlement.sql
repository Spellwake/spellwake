-- Phase 3: Limited (Draft / Sealed) and system-scheduled Collection tournament rank settlement.
-- 1) Adds immutable app.room.scheduled_event_id (ON DELETE RESTRICT) and freezes scheduled-event
--    room terms in app.guard_room_claim_identity so a seated player acting as host_id cannot
--    tamper with format_id, profile_id, mode, visibility, competitive, structure, or planechase.
-- 2) Updates app.guard_private_room_competitive to permit competitive = true ONLY for
--    matchmaking-claimed rooms or official system-scheduled Collection Ranked events whose
--    format_id matches room.format_id (still strictly blocking private friend rooms / Open Play).
-- 3) Updates app.seal_limited_match_seat_pool, app.limited_match_seat_pool_proof,
--    app.guard_limited_accepted_match, app.native_room_policy_before_commander, and
--    app.accept_match_decks so system-scheduled Collection Draft & Sealed (bo1/bo3, ranked or
--    unranked, human-only or AI-backfilled non-competitive) seal and verify seat pools cleanly
--    without requiring personal inventory_asset ownership for phantom Limited pools.
-- 4) Updates app.native_constructed_room_policy so 4-player cEDH pods AND non-competitive
--    AI-backfilled/small pods inside system-scheduled Collection events qualify cleanly.
-- 5) Updates app.start_room_match to propagate event_id, treat scheduled_event_id as a system
--    event for AI quota exemption, and fail closed if an AI seat is present in a competitive room.
-- 6) Adds service-only app.provision_scheduled_event_match_room (with optional p_profile_id for
--    distinct AdmissionManifest v2 profile bindings).

BEGIN;

-- 1. Multi-room linkage for system-scheduled events on app.room (ON DELETE RESTRICT, immutable).
ALTER TABLE app.room
  ADD COLUMN IF NOT EXISTS scheduled_event_id uuid;

DO $ensure_scheduled_event_fk$
DECLARE
  fk_name text;
BEGIN
  FOR fk_name IN
    SELECT c.conname
    FROM pg_constraint c
    JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
    WHERE c.conrelid = 'app.room'::regclass
      AND c.contype = 'f'
      AND a.attname = 'scheduled_event_id'
      AND c.confdeltype <> 'r'
  LOOP
    EXECUTE format('ALTER TABLE app.room DROP CONSTRAINT %I', fk_name);
  END LOOP;

  IF NOT EXISTS (
    SELECT 1
    FROM pg_constraint c
    JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
    WHERE c.conrelid = 'app.room'::regclass
      AND c.contype = 'f'
      AND a.attname = 'scheduled_event_id'
  ) THEN
    ALTER TABLE app.room
      ADD CONSTRAINT room_scheduled_event_id_fkey
      FOREIGN KEY (scheduled_event_id) REFERENCES app.event(id) ON DELETE RESTRICT;
  END IF;
END $ensure_scheduled_event_fk$;

CREATE INDEX IF NOT EXISTS room_scheduled_event_idx
  ON app.room (scheduled_event_id)
  WHERE scheduled_event_id IS NOT NULL;

CREATE OR REPLACE FUNCTION app.guard_room_claim_identity()
RETURNS trigger
LANGUAGE plpgsql
SET search_path TO ''
AS $function$
BEGIN
  IF (NEW.queue_claim_receipt_id, NEW.target_seat_count, NEW.scheduled_event_id)
     IS DISTINCT FROM
     (OLD.queue_claim_receipt_id, OLD.target_seat_count, OLD.scheduled_event_id) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'room claim and selected seat count are immutable';
  END IF;
  IF OLD.scheduled_event_id IS NOT NULL AND (
    (NEW.format_id, NEW.profile_id, NEW.mode, NEW.visibility, NEW.competitive, NEW.structure,
     NEW.allow_custom_cards, NEW.share_host_decks, NEW.planechase_enabled, NEW.range_of_influence)
    IS DISTINCT FROM
    (OLD.format_id, OLD.profile_id, OLD.mode, OLD.visibility, OLD.competitive, OLD.structure,
     OLD.allow_custom_cards, OLD.share_host_decks, OLD.planechase_enabled, OLD.range_of_influence)
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'scheduled event room terms are immutable';
  END IF;
  RETURN NEW;
END $function$;

-- 2. Allow competitive rooms ONLY for matchmaking claims or official system-scheduled
-- Collection Ranked events whose format matches room.format_id (never private friend rooms / Open Play).
CREATE OR REPLACE FUNCTION app.guard_private_room_competitive()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
BEGIN
  IF NEW.competitive THEN
    IF NEW.mode IS DISTINCT FROM 'collection' THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'competitive rooms require collection mode';
    END IF;
    IF NEW.queue_claim_receipt_id IS NULL THEN
      IF NEW.scheduled_event_id IS NULL OR NOT EXISTS (
        SELECT 1
        FROM app.event ev
        WHERE ev.id = NEW.scheduled_event_id
          AND ev.origin = 'system_scheduled'
          AND ev.play_mode = 'collection'
          AND ev.is_ranked
          AND ev.format_id = NEW.format_id
      ) THEN
        RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'private rooms cannot enable competitive rewards or ranking';
      END IF;
    END IF;
  END IF;
  RETURN NEW;
END $function$;

DROP TRIGGER IF EXISTS private_room_no_competitive ON app.room;
CREATE TRIGGER private_room_no_competitive
  BEFORE INSERT OR UPDATE OF competitive, mode, format_id, queue_claim_receipt_id, scheduled_event_id
  ON app.room
  FOR EACH ROW
  EXECUTE FUNCTION app.guard_private_room_competitive();

-- 3. Update app.seal_limited_match_seat_pool so service_role can seal Draft, Sealed, and Cube
-- seat pools for system-scheduled Collection events (bo1/bo3, ranked or unranked, 2HG or solo)
-- alongside existing Open Play Limited pilot rooms.
CREATE OR REPLACE FUNCTION app.seal_limited_match_seat_pool(
  p_room uuid,
  p_slot uuid,
  p_source_revision uuid,
  p_release uuid,
  p_printing_counts jsonb
)
RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  lobby app.room;
  slot app.room_slot;
  saved app.limited_match_seat_pool;
  owner uuid;
  is_open_pilot boolean := false;
  is_scheduled_collection boolean := false;
BEGIN
  IF p_source_revision IS NULL OR p_source_revision = '00000000-0000-0000-0000-000000000000'::uuid
     OR p_release IS NULL OR jsonb_typeof(p_printing_counts) IS DISTINCT FROM 'object'
     OR p_printing_counts = '{}'::jsonb OR octet_length(p_printing_counts::text) > 65536 THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid limited pool envelope';
  END IF;
  SELECT s.account_id INTO owner FROM app.room_slot s
   WHERE s.id = p_slot AND s.room_id = p_room AND s.retired_at IS NULL;
  PERFORM id FROM app.account WHERE id = owner AND state = 'active' FOR NO KEY UPDATE;
  IF NOT FOUND THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'limited pool account unavailable';
  END IF;
  SELECT * INTO lobby FROM app.room WHERE id = p_room FOR NO KEY UPDATE;
  SELECT * INTO slot FROM app.room_slot WHERE id = p_slot AND room_id = p_room AND retired_at IS NULL;

  IF lobby.id IS NOT NULL THEN
    is_open_pilot := lobby.mode = 'open'
      AND lobby.structure = 'bo1'
      AND NOT lobby.competitive
      AND lobby.visibility = 'private'
      AND slot.team_ref IS NULL
      AND EXISTS (SELECT 1 FROM app.format WHERE id = lobby.format_id AND key IN ('draft', 'cube'))
      AND EXISTS (
        SELECT 1 FROM app.limited_pilot_member member
        WHERE member.release_id = p_release AND member.account_id = owner
      );
    is_scheduled_collection := lobby.mode = 'collection'
      AND lobby.structure IN ('bo1', 'bo3')
      AND lobby.visibility = 'private'
      AND lobby.scheduled_event_id IS NOT NULL
      AND EXISTS (SELECT 1 FROM app.format WHERE id = lobby.format_id AND key IN ('draft', 'sealed', 'cube'))
      AND EXISTS (
        SELECT 1 FROM app.event ev
        WHERE ev.id = lobby.scheduled_event_id
          AND ev.origin = 'system_scheduled'
          AND ev.play_mode = 'collection'
          AND ev.format_id = lobby.format_id
          AND (NOT lobby.competitive OR ev.is_ranked)
          AND (slot.team_ref IS NULL OR ev.is_two_headed_giant)
      );
  END IF;

  IF lobby.id IS NULL OR slot.account_id IS DISTINCT FROM owner OR slot.controller_kind <> 'human'
     OR (NOT is_open_pilot AND NOT is_scheduled_collection) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'limited pool seat unavailable';
  END IF;

  SELECT * INTO saved FROM app.limited_match_seat_pool WHERE room_id = p_room AND account_id = slot.account_id;
  IF FOUND THEN
    IF (saved.room_id, saved.account_id, saved.format_id, saved.source_revision_id, saved.release_id, saved.printing_counts)
       IS DISTINCT FROM (p_room, slot.account_id, lobby.format_id, p_source_revision, p_release, p_printing_counts) THEN
      RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'limited seat pool terms conflict';
    END IF;
    RETURN p_slot;
  END IF;
  IF EXISTS (
    SELECT 1 FROM app.limited_match_seat_pool pool WHERE pool.room_id = p_room
     AND (pool.format_id, pool.source_revision_id, pool.release_id)
         IS DISTINCT FROM (lobby.format_id, p_source_revision, p_release)
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'limited room pool source conflict';
  END IF;
  IF lobby.state <> 'lobby' OR NOT EXISTS (SELECT 1 FROM app.qualified_release WHERE id = p_release) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'limited pool release or lobby unavailable';
  END IF;
  IF EXISTS (
    SELECT 1 FROM jsonb_each(p_printing_counts) item
     WHERE item.key !~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'
        OR jsonb_typeof(item.value) IS DISTINCT FROM 'string'
        OR item.value#>>'{}' !~ '^[1-9][0-9]{0,2}$'
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '22023', MESSAGE = 'invalid limited printing count';
  END IF;
  IF EXISTS (
    SELECT 1 FROM jsonb_each(p_printing_counts) item WHERE NOT EXISTS (
      SELECT 1 FROM app.printing p
      JOIN app.card_definition_revision body ON body.definition_id = p.definition_id
      JOIN app.release_card_program program ON program.definition_revision_id = body.id
      WHERE p.id = item.key::uuid AND program.release_id = p_release
    )
  ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'limited pool printing lacks a release program';
  END IF;
  INSERT INTO app.limited_match_seat_pool
  VALUES (p_slot, p_room, slot.account_id, lobby.format_id, p_source_revision, p_release, p_printing_counts);
  RETURN p_slot;
END $function$;

-- 4. Expand app.limited_match_seat_pool_proof to support system-scheduled Collection Limited
-- (bo1/bo3, ranked or unranked, 2HG or solo, ignoring 'considering') alongside Open Play pilot.
CREATE OR REPLACE FUNCTION app.limited_match_seat_pool_proof(
  p_room uuid,
  p_slot uuid,
  p_account uuid,
  p_format uuid,
  p_release uuid,
  p_revision uuid
)
RETURNS jsonb
LANGUAGE sql
STABLE SECURITY DEFINER
SET search_path TO ''
AS $function$
  SELECT jsonb_build_object(
    'slotId', s.id,
    'sourceRevisionId', pool.source_revision_id,
    'poolHash', app.auth_json_hash(pool.printing_counts)
  )
  FROM app.limited_match_seat_pool pool
  JOIN app.room r ON r.id = pool.room_id
  JOIN app.room_slot s ON s.id = p_slot AND s.room_id = r.id
  WHERE pool.room_id = p_room
    AND pool.account_id = p_account
    AND pool.format_id = p_format
    AND pool.release_id = p_release
    AND r.format_id = p_format
    AND r.visibility = 'private'
    AND NOT r.allow_custom_cards
    AND NOT app.deck_revision_has_custom_cards(p_revision)
    AND (
      (
        r.mode = 'open'
        AND r.structure = 'bo1'
        AND NOT r.competitive
        AND s.team_ref IS NULL
        AND EXISTS (
          SELECT 1 FROM app.limited_pilot_member member
          WHERE member.release_id = p_release AND member.account_id = p_account
        )
      )
      OR (
        r.mode = 'collection'
        AND r.structure IN ('bo1', 'bo3')
        AND r.scheduled_event_id IS NOT NULL
        AND EXISTS (
          SELECT 1 FROM app.event ev
          WHERE ev.id = r.scheduled_event_id
            AND ev.origin = 'system_scheduled'
            AND ev.play_mode = 'collection'
            AND ev.format_id = p_format
            AND (NOT r.competitive OR ev.is_ranked)
            AND (s.team_ref IS NULL OR ev.is_two_headed_giant)
        )
      )
    )
    AND s.account_id = p_account
    AND s.retired_at IS NULL
    AND s.controller_kind = 'human'
    AND s.deck_revision_id = p_revision
    AND NOT EXISTS (
      SELECT 1 FROM app.deck_entry e
      WHERE e.revision_id = p_revision AND e.section NOT IN ('main', 'sideboard', 'considering')
    )
    AND COALESCE((
      SELECT sum(e.quantity) FROM app.deck_entry e
      WHERE e.revision_id = p_revision AND e.section = 'main'
    ), 0) >= 40
    AND NOT EXISTS (
      SELECT 1 FROM app.deck_entry e
      WHERE e.revision_id = p_revision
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
$function$;

-- 5. Update app.guard_limited_accepted_match to cover draft, sealed, and cube for BOTH Open Play
-- pilot and system-scheduled Collection Limited (including non-competitive AI-backfilled rounds).
CREATE OR REPLACE FUNCTION app.guard_limited_accepted_match()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  matched app.match;
  fmt_key text;
  is_open_pilot boolean := false;
  is_scheduled_collection boolean := false;
BEGIN
  SELECT m.* INTO STRICT matched FROM app.match m WHERE m.id = NEW.target_ref::uuid;
  SELECT f.key INTO fmt_key FROM app.format f WHERE f.id = matched.format_id;
  IF fmt_key NOT IN ('draft', 'sealed', 'cube') THEN
    RETURN NEW;
  END IF;

  is_open_pilot := fmt_key IN ('draft', 'cube')
    AND matched.mode = 'open'
    AND matched.structure = 'bo1'
    AND NOT matched.competitive;

  is_scheduled_collection := matched.mode = 'collection'
    AND matched.structure IN ('bo1', 'bo3')
    AND EXISTS (
      SELECT 1
      FROM app.room r
      JOIN app.event ev ON ev.id = r.scheduled_event_id
      WHERE r.id = matched.room_id
        AND ev.origin = 'system_scheduled'
        AND ev.play_mode = 'collection'
        AND ev.format_id = matched.format_id
        AND (NOT matched.competitive OR ev.is_ranked)
    );

  IF (NOT is_open_pilot AND NOT is_scheduled_collection)
     OR EXISTS (
       SELECT 1
       FROM app.match_seat seat
       WHERE seat.match_id = matched.id
         AND (
           (seat.controller_kind <> 'human' AND (NOT is_scheduled_collection OR matched.competitive))
           OR (seat.controller_kind = 'human' AND NOT EXISTS (
             SELECT 1
             FROM app.room_slot s
             WHERE s.room_id = matched.room_id
               AND s.account_id = seat.account_id
               AND s.retired_at IS NULL
               AND app.limited_match_seat_pool_proof(
                 matched.room_id,
                 s.id,
                 seat.account_id,
                 matched.format_id,
                 matched.accepted_release_id,
                 seat.source_revision_id
               ) IS NOT NULL
           ))
         )
     ) THEN
    RAISE EXCEPTION USING ERRCODE = '23514', MESSAGE = 'match deck lacks a sealed limited seat pool';
  END IF;
  RETURN NEW;
END $function$;

-- 6. Allow AI backfill seats on non-competitive system-scheduled Collection Limited rounds inside
-- app.native_room_policy_before_commander (while keeping human seats strictly pool-verified).
DO $patch_limited_room_policy_ai$
DECLARE
  src text := replace(
    pg_get_functiondef('app.native_room_policy_before_commander(jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  old_block text := $o$    FOR item IN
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
    END LOOP;$o$;
  new_block text := $n$    FOR item IN
      SELECT s FROM jsonb_array_elements(p_terms->'slots') s
      WHERE p_kind = 'countdown' OR (s->>'selectedRevisionId')::uuid = ANY(selected)
    LOOP
      IF item->>'controllerKind' IS DISTINCT FROM 'human' THEN
        IF p_kind = 'ready'
           OR COALESCE((p_terms->'room'->>'competitive')::boolean, true) IS TRUE
           OR NOT EXISTS (
             SELECT 1
             FROM app.room rm
             JOIN app.event ev ON ev.id = rm.scheduled_event_id
             JOIN app.room_slot rs ON rs.room_id = rm.id AND rs.id = (item->>'slotId')::uuid
             WHERE rm.id = (p_terms->'room'->>'id')::uuid
               AND ev.origin = 'system_scheduled'
               AND ev.play_mode = 'collection'
               AND item->>'controllerKind' = 'ai'
               AND rs.controller_kind = 'ai'
               AND rs.retired_at IS NULL
               AND app.ai_slot_ready(rs.id)
           ) THEN
          RETURN NULL;
        END IF;
        CONTINUE;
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
    END LOOP;$n$;
BEGIN
  IF position('ev.id = rm.scheduled_event_id' IN src) = 0 THEN
    IF position(old_block IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice scheduled Limited AI backfill branch into app.native_room_policy_before_commander';
    END IF;
    src := replace(src, old_block, new_block);
    EXECUTE src;
  END IF;
END $patch_limited_room_policy_ai$;

-- 7. Update app.accept_match_decks so Collection Limited matches (draft, sealed, cube) verify
-- >=40 main cards, section allowlist ('main', 'sideboard', 'considering'), and app.limited_match_seat_pool
-- for every human seat (supporting phantom Collection Draft/Sealed while failing closed on missing
-- pool, over-allocation, <40 main cards, or illegal sections).
DO $patch_accept_match_decks_limited$
DECLARE
  src text := replace(
    pg_get_functiondef('app.accept_match_decks(uuid,numeric,uuid,text,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
  old_block_v1 text := $o1$  IF source_match.mode = 'collection' AND EXISTS (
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
  END IF;$o1$;
  old_block_v2 text := $o2$  IF source_match.mode = 'collection' AND format_row.key IN ('draft', 'sealed', 'cube') THEN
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
        AND (
          pool.room_id IS NULL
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
  ELSIF source_match.mode = 'collection' AND EXISTS ($o2$;
  new_block_prefix text := $n$  IF source_match.mode = 'collection' AND format_row.key IN ('draft', 'sealed', 'cube') THEN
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
  ELSIF source_match.mode = 'collection' AND EXISTS ($n$;
BEGIN
  IF position('e.section NOT IN (''main'', ''sideboard'', ''considering'')' IN src) = 0 THEN
    IF position(old_block_v2 IN src) > 0 THEN
      src := replace(src, old_block_v2, new_block_prefix);
      EXECUTE src;
    ELSIF position(old_block_v1 IN src) > 0 THEN
      src := replace(
        src,
        old_block_v1,
        new_block_prefix || substr(old_block_v1, length('  IF source_match.mode = ''collection'' AND EXISTS (') + 1)
      );
      EXECUTE src;
    ELSE
      RAISE EXCEPTION 'Unable to splice Limited pool & >=40-card check into app.accept_match_decks';
    END IF;
  END IF;
END $patch_accept_match_decks_limited$;

-- 8. Update app.native_constructed_room_policy so system-scheduled Collection Commander pods
-- work for BOTH 4-player Ranked cEDH (requiring ev.format_id = room.format_id) AND non-competitive
-- AI-backfilled / <4p scheduled Collection Commander pods.
DO $patch_cedh_scheduled_policy$
DECLARE
  src text := replace(
    pg_get_functiondef('app.native_constructed_room_policy(jsonb,jsonb,text)'::regprocedure),
    chr(13),
    ''
  );
  old_ranked_v1 text := 'AND room.queue_claim_receipt_id IS NOT NULL';
  old_ranked_v2 text := $v2$              WHERE ev.id = room.scheduled_event_id
                AND ev.origin = 'system_scheduled'
                AND ev.play_mode = 'collection'
                AND ev.is_ranked$v2$;
  new_ranked_v2 text := $n2$              WHERE ev.id = room.scheduled_event_id
                AND ev.origin = 'system_scheduled'
                AND ev.play_mode = 'collection'
                AND ev.is_ranked
                AND ev.format_id = room.format_id$n2$;
  new_ranked_full text := $nf$AND (
          room.queue_claim_receipt_id IS NOT NULL
          OR (
            room.scheduled_event_id IS NOT NULL
            AND EXISTS (
              SELECT 1 FROM app.event ev
              WHERE ev.id = room.scheduled_event_id
                AND ev.origin = 'system_scheduled'
                AND ev.play_mode = 'collection'
                AND ev.is_ranked
                AND ev.format_id = room.format_id
            )
          )
        )$nf$;
  old_casual_mode text := 'AND room.mode = ''open''';
  new_casual_mode text := $cm$AND (
          room.mode = 'open'
          OR (
            room.mode = 'collection'
            AND room.scheduled_event_id IS NOT NULL
            AND NOT room.allow_custom_cards
            AND EXISTS (
              SELECT 1 FROM app.event ev
              WHERE ev.id = room.scheduled_event_id
                AND ev.origin = 'system_scheduled'
                AND ev.play_mode = 'collection'
                AND ev.format_id = room.format_id
            )
          )
        )$cm$;
  old_ai_launch text := 'WHERE room.id = (p_terms->''room''->>''id'')::uuid AND room.launch_event_id IS NOT NULL';
  new_ai_launch text := 'WHERE room.id = (p_terms->''room''->>''id'')::uuid AND COALESCE(room.launch_event_id, room.scheduled_event_id) IS NOT NULL';
BEGIN
  IF position('AND ev.format_id = room.format_id' IN src) = 0 THEN
    IF position(old_ranked_v2 IN src) > 0 THEN
      src := replace(src, old_ranked_v2, new_ranked_v2);
    ELSIF position(old_ranked_v1 IN src) > 0 THEN
      src := replace(src, old_ranked_v1, new_ranked_full);
    ELSE
      RAISE EXCEPTION 'Unable to splice scheduled_event_id format check into app.native_constructed_room_policy';
    END IF;
  END IF;

  IF position('room.mode = ''collection''' || E'\n' || '            AND room.scheduled_event_id IS NOT NULL' IN src) = 0 THEN
    IF position(old_casual_mode IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice scheduled Collection Commander fallback into app.native_constructed_room_policy';
    END IF;
    src := replace(src, old_casual_mode, new_casual_mode);
  END IF;

  IF position(old_ai_launch IN src) > 0 THEN
    src := replace(src, old_ai_launch, new_ai_launch);
  END IF;

  EXECUTE src;
END $patch_cedh_scheduled_policy$;

-- 9. Update app.start_room_match to:
--  a) recognize scheduled_event_id in is_system_event so system-scheduled AI backfill never debits
--     the seated human host's personal daily AI quota;
--  b) propagate event_id = COALESCE(lobby.launch_event_id, lobby.scheduled_event_id) into app.match;
--  c) fail closed if any AI seat is present in a competitive room.
DO $patch_start_room_match$
DECLARE
  src text := replace(
    pg_get_functiondef('app.start_room_match(uuid,numeric,uuid,uuid,text,jsonb,uuid)'::regprocedure),
    chr(13),
    ''
  );
  old_sys text := 'WHERE e.id = lobby.launch_event_id AND e.origin <> ''player''';
  new_sys text := 'WHERE e.id = COALESCE(lobby.launch_event_id, lobby.scheduled_event_id) AND e.origin <> ''player''';
  old_insert text := $o$      INSERT INTO app.match(
        room_id, format_id, profile_id, legality_revision_id, mode, competitive, structure,
        state, revision, allow_custom_cards, share_host_decks, host_id
      ) VALUES (
        p_room, lobby.format_id, lobby.profile_id, p_legality, lobby.mode, lobby.competitive, lobby.structure,
        'admitting', 0, lobby.allow_custom_cards, lobby.share_host_decks, lobby.host_id
      ) RETURNING id INTO reserved_match;$o$;
  new_insert text := $n$      IF lobby.competitive AND EXISTS (
        SELECT 1 FROM app.room_slot s
        WHERE s.retired_at IS NULL AND s.room_id = p_room AND s.controller_kind <> 'human'
      ) THEN
        failure := jsonb_build_object('competitive', 'human seats required for competitive match');
        RAISE EXCEPTION USING ERRCODE = 'SW001', MESSAGE = 'room admission rejected';
      END IF;
      INSERT INTO app.match(
        room_id, event_id, format_id, profile_id, legality_revision_id, mode, competitive, structure,
        state, revision, allow_custom_cards, share_host_decks, host_id
      ) VALUES (
        p_room, COALESCE(lobby.launch_event_id, lobby.scheduled_event_id), lobby.format_id, lobby.profile_id, p_legality, lobby.mode, lobby.competitive, lobby.structure,
        'admitting', 0, lobby.allow_custom_cards, lobby.share_host_decks, lobby.host_id
      ) RETURNING id INTO reserved_match;$n$;
BEGIN
  IF position(old_sys IN src) > 0 THEN
    src := replace(src, old_sys, new_sys);
  END IF;
  IF position('COALESCE(lobby.launch_event_id, lobby.scheduled_event_id), lobby.format_id' IN src) = 0 THEN
    IF position(old_insert IN src) = 0 THEN
      RAISE EXCEPTION 'Unable to splice event_id & competitive AI guard into app.start_room_match';
    END IF;
    src := replace(src, old_insert, new_insert);
  END IF;
  EXECUTE src;
END $patch_start_room_match$;

-- 10. Service-only RPC to provision a round/pod backing room for a system-scheduled Collection event.
-- Accepts optional p_profile_id so callers can bind distinct AdmissionManifest v2 profiles per
-- (format_id, structure, competitive, controllers) tuple while validating qualification and bounds.
DROP FUNCTION IF EXISTS app.provision_scheduled_event_match_room(uuid, uuid[], text);

CREATE OR REPLACE FUNCTION app.provision_scheduled_event_match_room(
  p_event_id uuid,
  p_seat_participant_ids uuid[],
  p_structure text DEFAULT 'bo1',
  p_profile_id uuid DEFAULT NULL
)
RETURNS jsonb
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path TO ''
AS $function$
DECLARE
  ev app.event;
  v_format_key text;
  v_seat_count integer;
  v_found_count integer;
  v_ai_count integer;
  v_distinct_humans integer;
  v_has_teams boolean;
  v_all_human boolean;
  v_host_id uuid;
  v_profile app.table_profile_revision;
  v_profile_id uuid;
  v_competitive boolean;
  v_room_id uuid;
  v_pid uuid;
  v_ep app.event_participant;
  v_idx integer := 0;
BEGIN
  IF p_event_id IS NULL
     OR p_seat_participant_ids IS NULL
     OR p_structure IS NULL
     OR p_structure NOT IN ('bo1', 'bo3') THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('request', 'invalid'));
  END IF;

  v_seat_count := cardinality(p_seat_participant_ids);
  IF v_seat_count < 2 OR v_seat_count > 6
     OR (SELECT count(DISTINCT id) FROM unnest(p_seat_participant_ids) id) <> v_seat_count
     OR (p_structure = 'bo3' AND v_seat_count <> 2) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'distinct bounded seats required'));
  END IF;

  SELECT * INTO ev FROM app.event WHERE id = p_event_id FOR SHARE;
  IF NOT FOUND OR ev.origin <> 'system_scheduled' OR ev.play_mode <> 'collection'
     OR ev.state NOT IN ('running', 'deckbuilding') OR ev.format_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('event', 'unavailable'));
  END IF;

  SELECT f.key INTO v_format_key FROM app.format f WHERE f.id = ev.format_id;

  SELECT
    count(*)::integer,
    count(*) FILTER (WHERE ep.controller_kind <> 'human')::integer,
    count(DISTINCT ep.account_id) FILTER (WHERE ep.controller_kind = 'human' AND ep.account_id IS NOT NULL)::integer,
    bool_or(ep.team_ref IS NOT NULL)
  INTO v_found_count, v_ai_count, v_distinct_humans, v_has_teams
  FROM app.event_participant ep
  WHERE ep.event_id = ev.id
    AND ep.id = ANY(p_seat_participant_ids)
    AND NOT ep.dropped;

  IF v_found_count <> v_seat_count THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'active event participants required'));
  END IF;

  SELECT ep.account_id INTO v_host_id
  FROM unnest(p_seat_participant_ids) WITH ORDINALITY AS u(pid, ord)
  JOIN app.event_participant ep ON ep.id = u.pid
  WHERE ep.controller_kind = 'human' AND ep.account_id IS NOT NULL
  ORDER BY u.ord ASC
  LIMIT 1;

  IF v_host_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('seats', 'at least one human participant required'));
  END IF;

  v_all_human := (v_ai_count = 0 AND v_distinct_humans = v_seat_count);

  v_profile_id := COALESCE(p_profile_id, ev.table_profile_revision_id);
  IF p_profile_id IS NULL AND v_format_key = 'commander' THEN
    IF v_all_human AND v_seat_count = 4 AND ev.is_ranked AND NOT COALESCE(v_has_teams, false) THEN
      SELECT tpr.id INTO v_profile_id
      FROM app.table_profile_revision tpr
      WHERE tpr.key = 'commander_ffa'
        AND tpr.revision_ref = 'commander-ranked-bo1-v1'
        AND tpr.minimum_seats = 4
        AND tpr.seat_capacity = 4
      LIMIT 1;
      v_profile_id := COALESCE(v_profile_id, ev.table_profile_revision_id);
    ELSE
      -- Non-ranked / AI-backfilled / <4p Commander pod must never use commander-ranked-bo1-v1.
      SELECT tpr.id INTO v_profile_id
      FROM app.table_profile_revision tpr
      WHERE tpr.key = 'commander_ffa'
        AND tpr.revision_ref <> 'commander-ranked-bo1-v1'
        AND tpr.admission_qualification_ref IS NOT NULL
        AND v_seat_count BETWEEN tpr.minimum_seats AND tpr.seat_capacity
      ORDER BY (tpr.id = ev.table_profile_revision_id) DESC, tpr.id ASC
      LIMIT 1;
    END IF;
  END IF;

  IF v_profile_id IS NULL THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'unavailable'));
  END IF;

  SELECT * INTO v_profile FROM app.table_profile_revision WHERE id = v_profile_id;
  IF NOT FOUND
     OR v_profile.admission_qualification_ref IS NULL
     OR v_seat_count < v_profile.minimum_seats
     OR v_seat_count > v_profile.seat_capacity
     OR (p_structure = 'bo3' AND v_profile.seat_capacity <> 2) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'qualified capacity mismatch'));
  END IF;

  v_competitive := ev.is_ranked
    AND ev.play_mode = 'collection'
    AND v_all_human
    AND (
      v_format_key <> 'commander'
      OR (
        v_seat_count = 4
        AND NOT COALESCE(v_has_teams, false)
        AND v_profile.revision_ref = 'commander-ranked-bo1-v1'
      )
    );

  IF v_format_key = 'commander'
     AND NOT v_competitive
     AND v_profile.revision_ref = 'commander-ranked-bo1-v1' THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('profile', 'ranked commander profile requires 4-player human competitive pod'));
  END IF;

  INSERT INTO app.room (
    scheduled_event_id,
    host_id,
    format_id,
    profile_id,
    mode,
    visibility,
    competitive,
    structure,
    state,
    revision,
    target_seat_count,
    allow_custom_cards,
    share_host_decks
  ) VALUES (
    ev.id,
    v_host_id,
    ev.format_id,
    v_profile.id,
    'collection',
    'private',
    v_competitive,
    p_structure,
    'lobby',
    0,
    v_seat_count,
    false,
    false
  )
  RETURNING id INTO v_room_id;

  FOREACH v_pid IN ARRAY p_seat_participant_ids LOOP
    SELECT * INTO STRICT v_ep FROM app.event_participant WHERE id = v_pid;
    INSERT INTO app.room_slot (
      room_id,
      seat_index,
      account_id,
      sponsor_id,
      controller_kind,
      ai_tier,
      team_ref,
      deck_revision_id,
      ready
    ) VALUES (
      v_room_id,
      v_idx,
      CASE WHEN v_ep.controller_kind = 'human' THEN v_ep.account_id ELSE NULL END,
      CASE WHEN v_ep.controller_kind = 'ai' THEN coalesce(v_ep.sponsor_account_id, v_host_id) ELSE NULL END,
      v_ep.controller_kind,
      CASE WHEN v_ep.controller_kind = 'ai' THEN coalesce(v_ep.ai_tier, 'advanced') ELSE 'normal' END,
      v_ep.team_ref,
      v_ep.deck_revision_id,
      false
    );
    v_idx := v_idx + 1;
  END LOOP;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'roomId', v_room_id,
      'profileId', v_profile.id,
      'competitive', v_competitive,
      'allHuman', v_all_human,
      'seatCount', v_seat_count
    )
  );
END $function$;

REVOKE ALL ON FUNCTION app.provision_scheduled_event_match_room(uuid, uuid[], text, uuid) FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.provision_scheduled_event_match_room(uuid, uuid[], text, uuid) TO service_role;

NOTIFY pgrst, 'reload schema';
COMMIT;
