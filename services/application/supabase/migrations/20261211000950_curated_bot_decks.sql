-- The sync worker supplies deck lists, never card IDs, playability or legality.
-- A missing card, printing, program or legality record rejects the whole list.
BEGIN;

-- Same manifest and Game Changer flags used by Spellwake's bracket classifier.
-- With no published manifest the worker uses its embedded rules.
CREATE OR REPLACE FUNCTION app.ai_pool_bracket_rules() RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = '' AS $$
  SELECT jsonb_build_object(
    'gameChangers', coalesce((SELECT jsonb_agg(lower(name) ORDER BY name)
      FROM app.card_definition WHERE is_game_changer), '[]'::jsonb),
    'manifest', (SELECT jsonb_build_object(
      'sourceDigest',source_digest,'mldCardNames',mld_card_names,'extraTurnCardNames',extra_turn_card_names,
      'nonlandTutorCardNames',nonland_tutor_card_names,'twoCardCombos',two_card_combos
    ) FROM app.commander_bracket_manifest ORDER BY published_at DESC, id DESC LIMIT 1)
  )
$$;
REVOKE ALL ON FUNCTION app.ai_pool_bracket_rules() FROM PUBLIC,anon,authenticated;
GRANT EXECUTE ON FUNCTION app.ai_pool_bracket_rules() TO service_role;

CREATE OR REPLACE FUNCTION app.import_ai_pool_deck(
  p_candidate jsonb, p_release uuid, p_commander_legality uuid
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  fmt text := p_candidate->>'formatKey';
  provider text := p_candidate->>'sourceProvider';
  ref text := p_candidate->>'sourceDeckRef';
  title text := btrim(p_candidate->>'name');
  bracket int := (p_candidate->>'commanderBracket')::int;
  commander text := p_candidate->>'commanderName';
  format_id_ uuid;
  legality uuid;
  resolved jsonb;
  digest text;
  library uuid;
  revision uuid;
  cm_qty int;
  main_qty int;
  side_qty int;
BEGIN
  IF fmt IS NULL OR provider IS NULL OR coalesce(length(title),0) NOT BETWEEN 1 AND 120
     OR coalesce(length(ref),0) NOT BETWEEN 1 AND 256
     OR jsonb_typeof(p_candidate->'cards') IS DISTINCT FROM 'array' THEN RETURN false; END IF;
  IF jsonb_array_length(p_candidate->'cards') NOT BETWEEN 1 AND 250 THEN RETURN false; END IF;
  IF fmt = 'commander' THEN
    IF provider <> 'edhrec_bracket' OR bracket IS NULL OR bracket NOT BETWEEN 1 AND 5
       OR commander IS NULL THEN RETURN false; END IF;
    legality := p_commander_legality;
  ELSIF fmt NOT IN ('modern','standard','legacy','pauper','pioneer','vintage','premodern')
     OR provider NOT IN ('mtggoldfish','mtgtop8') OR bracket IS NOT NULL OR commander IS NOT NULL THEN
    RETURN false;
  END IF;
  SELECT id INTO format_id_ FROM app.format WHERE key = fmt;
  IF format_id_ IS NULL THEN RETURN false; END IF;
  IF legality IS NULL THEN
    SELECT id INTO legality FROM app.legality_revision lr
    WHERE effective_at <= statement_timestamp() AND EXISTS (
      SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id AND cl.format_id = format_id_
    ) ORDER BY effective_at DESC, id DESC LIMIT 1;
  END IF;
  IF legality IS NULL THEN RETURN false; END IF;

  -- Resolve exact names first. Some sources abbreviate double-faced cards to
  -- the front face. Never resolve an ambiguous front face to an arbitrary card.
  WITH lines AS (
    SELECT c.name, c.quantity, c.section FROM jsonb_to_recordset(p_candidate->'cards')
      AS c(name text, quantity integer, section text)
  ), matched AS (
    SELECT c.*, def.id, def.type_line, def.stage2_playable, def.color_identity, pr.printing, cl.status
    FROM lines c
    JOIN LATERAL (
      SELECT d.*, count(*) OVER () AS matches FROM app.card_definition d
      WHERE d.type_line IS DISTINCT FROM 'Card // Card' AND (lower(d.name) = lower(c.name)
        OR (lower(d.name) LIKE lower(c.name) || ' // %'
           AND lower(split_part(d.name,' // ',1)) = lower(c.name)))
    ) def ON def.matches = 1
    JOIN LATERAL (
      SELECT id AS printing FROM app.printing WHERE definition_id = def.id
      ORDER BY (language = 'en') DESC, id LIMIT 1
    ) pr ON true
    JOIN app.card_legality cl ON cl.definition_id = def.id AND cl.format_id = format_id_
      AND cl.legality_revision_id = legality
    WHERE c.section IN ('main','sideboard','commander') AND c.quantity BETWEEN 1 AND 100
      AND (c.section <> 'commander' OR c.name = commander)
      AND cl.status IN ('legal','restricted') AND def.stage2_playable IS DISTINCT FROM false
      AND ((p_release IS NULL AND def.stage2_playable IS TRUE) OR EXISTS (
        SELECT 1 FROM app.card_definition_revision cr
        JOIN app.release_card_program cp ON cp.definition_revision_id = cr.id
        WHERE cr.definition_id = def.id AND cp.release_id = p_release
      ))
  ), checked AS (
    SELECT m.*, sum(quantity) OVER (PARTITION BY id) AS copies FROM matched m
  )
  SELECT jsonb_agg(jsonb_build_object('id', id, 'printing', printing, 'section', section, 'quantity', quantity)
                  ORDER BY id, section),
         coalesce(sum(quantity) FILTER (WHERE section='commander'),0),
         coalesce(sum(quantity) FILTER (WHERE section='main'),0),
         coalesce(sum(quantity) FILTER (WHERE section='sideboard'),0)
    INTO resolved,cm_qty,main_qty,side_qty
    FROM checked
    WHERE (status <> 'restricted' OR copies = 1)
      AND (copies <= CASE WHEN fmt='commander' THEN 1 ELSE 4 END OR type_line LIKE 'Basic %')
      AND (fmt <> 'commander' OR color_identity <@ (
        SELECT color_identity FROM matched WHERE section='commander' LIMIT 1
      ));
  IF jsonb_array_length(resolved) IS DISTINCT FROM jsonb_array_length(p_candidate->'cards')
     OR (fmt='commander' AND (cm_qty<>1 OR main_qty<>99 OR side_qty<>0))
     OR (fmt<>'commander' AND (cm_qty<>0 OR main_qty<60 OR side_qty>15)) THEN
    RETURN false;
  END IF;

  digest := 'sha256:' || encode(sha256(convert_to(resolved::text,'UTF8')),'hex');
  PERFORM pg_advisory_xact_lock(hashtextextended(provider || ':' || fmt || ':' || ref,0));
  SELECT d.id INTO library FROM app.ai_system_pool_entry pool JOIN app.deck d ON d.id=pool.deck_id
  WHERE pool.source_provider=provider AND pool.format_key=fmt AND pool.source_deck_ref=ref
    AND d.source_kind='system_pool' AND d.mode='open' AND d.format_id=format_id_
    AND d.source_manifest_ref=digest;

  -- Never repurpose a collection-mode or account-owned deck.
  IF EXISTS (
    SELECT 1 FROM app.ai_system_pool_entry p JOIN app.deck d ON p.deck_id = d.id
    WHERE p.source_provider=provider AND p.format_key=fmt AND p.source_deck_ref=ref
      AND (d.mode <> 'open' OR d.format_id <> format_id_ OR d.source_kind <> 'system_pool')
  ) THEN RETURN false; END IF;
  IF library IS NULL THEN
    INSERT INTO app.deck(source_kind,system_pool_ref,source_manifest_ref,mode,format_id,name,back_id,sleeve_id,dice_id)
    VALUES ('system_pool',ref,digest,'open',format_id_,title,
      (SELECT id FROM app.cosmetic WHERE kind='back' AND is_free AND state='active' ORDER BY id LIMIT 1),
      (SELECT id FROM app.cosmetic WHERE kind='sleeve' AND is_free AND state='active' ORDER BY id LIMIT 1),
      (SELECT id FROM app.cosmetic WHERE kind='dice' AND is_free AND state='active' ORDER BY id LIMIT 1))
    RETURNING id INTO library;
    INSERT INTO app.deck_revision(deck_id,revision_number,created_at)
      VALUES (library,1,now()) RETURNING id INTO revision;
    INSERT INTO app.deck_entry(revision_id,definition_id,printing_id,section,quantity)
    SELECT revision, c.id, c.printing, c.section, sum(c.quantity)
    FROM jsonb_to_recordset(resolved) AS c(id uuid,printing uuid,section text,quantity integer)
    GROUP BY c.id,c.printing,c.section;
    UPDATE app.deck_revision SET sealed_at = now() WHERE id = revision;
    UPDATE app.deck SET current_revision_id = revision WHERE id = library;
  ELSE
    UPDATE app.deck SET name=title WHERE id=library AND name IS DISTINCT FROM title;
  END IF;

  INSERT INTO app.ai_system_pool_entry(deck_id,format_key,source_provider,source_deck_ref,tier,
    commander_bracket,commander_name,stage2_verified,active,legality_revision_id)
  VALUES(library,fmt,provider,ref,CASE WHEN bracket<=2 THEN 'starter' ELSE 'competitive' END,
    bracket,commander,true,true,legality)
  ON CONFLICT(source_provider,format_key,source_deck_ref) DO UPDATE SET
    deck_id=excluded.deck_id, tier=excluded.tier, commander_bracket=excluded.commander_bracket,
    commander_name=excluded.commander_name, stage2_verified=true, active=true, deactivation_reason=NULL,
    legality_revision_id=excluded.legality_revision_id, synced_at=clock_timestamp(), updated_at=clock_timestamp();
  RETURN true;
END $$;

REVOKE ALL ON FUNCTION app.import_ai_pool_deck(jsonb,uuid,uuid) FROM PUBLIC,anon,authenticated;
GRANT EXECUTE ON FUNCTION app.import_ai_pool_deck(jsonb,uuid,uuid) TO service_role;
NOTIFY pgrst, 'reload schema';
COMMIT;
