-- Grant both a 60-card Standard Foundations (`FDN`) starter deck and a 60-card
-- Crucible Magic 2012 (`M12`) starter deck from the single Pick-2-of-5
-- onboarding color selection (`app.claim_starter_welcome_decks`).
BEGIN;

CREATE OR REPLACE FUNCTION app.claim_starter_welcome_decks(p_colors text[]) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  c1 text;
  c2 text;
  code1 text;
  code2 text;
  pair_code text;
  existing_claim app.starter_welcome_claim;
  owner uuid;
  prof app.profile;
  standard_format_id uuid;
  crucible_format_id uuid;
  operation uuid;
  deck_id uuid;
  rev_id uuid;
  deck_name text;
  crucible_deck_id uuid;
  crucible_rev_id uuid;
  crucible_deck_name text;
  cards_granted integer := 0;
  card_row record;
  chosen_printing uuid;
  chosen_def uuid;
  asset_def_id uuid;
  inv_id uuid;
  basic_name text;
  color_item text;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  IF p_colors IS NULL OR cardinality(p_colors) <> 2 THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('colors', 'select exactly two distinct colors'));
  END IF;

  c1 := lower(trim(p_colors[1]));
  c2 := lower(trim(p_colors[2]));

  IF c1 = c2
     OR NOT (c1 = ANY(ARRAY['white', 'blue', 'black', 'red', 'green']))
     OR NOT (c2 = ANY(ARRAY['white', 'blue', 'black', 'red', 'green'])) THEN
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('colors', 'invalid color selection'));
  END IF;

  PERFORM pg_advisory_xact_lock(hashtextextended('starter_welcome:' || actor::text, 0));

  SELECT * INTO existing_claim FROM app.starter_welcome_claim WHERE account_id = actor;
  IF existing_claim.account_id IS NOT NULL THEN
    SELECT d.id, d.name INTO deck_id, deck_name
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;

    SELECT d.id, d.name INTO crucible_deck_id, crucible_deck_name
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Crucible'
    ORDER BY d.id
    LIMIT 1;

    RETURN jsonb_build_object(
      'status', 'success',
      'data', jsonb_build_object(
        'alreadyClaimed', true,
        'deckCodes', to_jsonb(existing_claim.deck_codes),
        'deckId', deck_id,
        'deckName', deck_name,
        'crucibleDeckId', crucible_deck_id,
        'crucibleDeckName', crucible_deck_name,
        'cardsGranted', CASE WHEN crucible_deck_id IS NOT NULL THEN 68 ELSE 34 END
      )
    );
  END IF;

  code1 := 'fdn_welcome_' || c1;
  code2 := 'fdn_welcome_' || c2;
  pair_code := app.canonical_mtg_color_pair_code(c1, c2);
  deck_name := pair_code || ' Foundations';
  crucible_deck_name := pair_code || ' Crucible';

  SELECT id INTO STRICT owner FROM app.asset_owner WHERE account_id = actor AND state = 'active';
  SELECT * INTO STRICT prof FROM app.profile WHERE account_id = actor;

  PERFORM app.lock_asset_account_for_write(owner);

  INSERT INTO app.ledger_operation(kind, source_ref, source_scope, actor_account_id, created_at, state)
  VALUES ('starter_welcome', actor::text, 'starter_welcome_v1', actor, clock_timestamp(), 'pending')
  RETURNING id INTO operation;

  -- Resolve Standard format (fallback to any seeded format if Standard isn't present in a test DB).
  SELECT id INTO standard_format_id FROM app.format WHERE key = 'standard' LIMIT 1;
  IF standard_format_id IS NULL THEN
    SELECT id INTO standard_format_id FROM app.format ORDER BY key LIMIT 1;
  END IF;

  -- Resolve Crucible format when seeded.
  SELECT id INTO crucible_format_id FROM app.format WHERE key = 'crucible' LIMIT 1;

  IF standard_format_id IS NOT NULL THEN
    INSERT INTO app.deck(
      account_id, source_kind, mode, format_id, name,
      back_id, sleeve_id, dice_id, playmat_id
    )
    VALUES (
      actor, 'account', 'collection', standard_format_id, deck_name,
      prof.default_back_id, prof.default_sleeve_id, prof.default_dice_id, prof.default_playmat_id
    )
    RETURNING id INTO deck_id;

    INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
    VALUES (deck_id, 1, clock_timestamp())
    RETURNING id INTO rev_id;
  END IF;

  IF crucible_format_id IS NOT NULL THEN
    INSERT INTO app.deck(
      account_id, source_kind, mode, format_id, name,
      back_id, sleeve_id, dice_id, playmat_id
    )
    VALUES (
      actor, 'account', 'collection', crucible_format_id, crucible_deck_name,
      prof.default_back_id, prof.default_sleeve_id, prof.default_dice_id, prof.default_playmat_id
    )
    RETURNING id INTO crucible_deck_id;

    INSERT INTO app.deck_revision(deck_id, revision_number, created_at)
    VALUES (crucible_deck_id, 1, clock_timestamp())
    RETURNING id INTO crucible_rev_id;
  END IF;

  -- 1. Canonical 17 non-land Foundations (FDN) cards per chosen half-deck.
  FOR card_row IN
    WITH half_cards(color, card_name, qty) AS (
      VALUES
        -- White
        ('white', 'Savannah Lions', 2),
        ('white', 'Healer''s Hawk', 2),
        ('white', 'Leonin Vanguard', 2),
        ('white', 'Ajani''s Pridemate', 2),
        ('white', 'Dazzling Angel', 2),
        ('white', 'Serra Angel', 2),
        ('white', 'Banishing Light', 2),
        ('white', 'Moment of Triumph', 2),
        ('white', 'Valkyrie''s Call', 1),
        -- Blue
        ('blue', 'Opt', 2),
        ('blue', 'Unsummon', 2),
        ('blue', 'Spectral Sailor', 2),
        ('blue', 'Brineborn Cutthroat', 2),
        ('blue', 'Essence Scatter', 2),
        ('blue', 'Refute', 2),
        ('blue', 'Aetherize', 2),
        ('blue', 'Air Elemental', 2),
        ('blue', 'Sphinx of Forgotten Lore', 1),
        -- Black
        ('black', 'Typhoid Rats', 2),
        ('black', 'Infestation Sage', 2),
        ('black', 'Vampire Nighthawk', 2),
        ('black', 'Burglar Rat', 2),
        ('black', 'Eaten Alive', 2),
        ('black', 'Hero''s Downfall', 2),
        ('black', 'Phyrexian Rager', 2),
        ('black', 'Sanguine Syphoner', 2),
        ('black', 'Bloodthirsty Conqueror', 1),
        -- Red
        ('red', 'Burst Lightning', 2),
        ('red', 'Fanatical Firebrand', 2),
        ('red', 'Goblin Boarders', 2),
        ('red', 'Viashino Pyromancer', 2),
        ('red', 'Searslicer Goblin', 2),
        ('red', 'Volcanic Geyser', 2),
        ('red', 'Involuntary Employment', 2),
        ('red', 'Shivan Dragon', 2),
        ('red', 'Drakuseth, Maw of Flames', 1),
        -- Green
        ('green', 'Llanowar Elves', 2),
        ('green', 'Giant Growth', 2),
        ('green', 'Elvish Regrower', 2),
        ('green', 'Reclamation Sage', 2),
        ('green', 'Garruk''s Uprising', 2),
        ('green', 'Bite Down', 2),
        ('green', 'Nessian Hornbeetle', 2),
        ('green', 'Gnarlid Colony', 2),
        ('green', 'Ghalta, Primal Hunger', 1)
    )
    SELECT hc.card_name, hc.qty
    FROM half_cards hc
    WHERE hc.color IN (c1, c2)
  LOOP
    chosen_printing := NULL;
    chosen_def := NULL;

    -- Prefer Foundations (fdn) nonfoil printing, falling back to any non-token printing by exact name.
    SELECT p.id, p.definition_id INTO chosen_printing, chosen_def
    FROM app.card_definition cd
    JOIN app.printing p ON p.definition_id = cd.id
    LEFT JOIN app.card_set cs ON cs.id = p.set_id
    WHERE lower(cd.name) = lower(card_row.card_name)
      AND coalesce(cd.type_line, '') NOT LIKE 'Token %'
    ORDER BY
      (CASE WHEN lower(coalesce(cs.code, '')) = 'fdn' THEN 0 ELSE 1 END),
      (CASE WHEN p.finish = 'nonfoil' THEN 0 ELSE 1 END),
      p.id
    LIMIT 1;

    IF chosen_printing IS NOT NULL THEN
      INSERT INTO app.asset_definition(kind, printing_id)
      VALUES ('card', chosen_printing)
      ON CONFLICT (printing_id) DO NOTHING;

      SELECT id INTO STRICT asset_def_id
      FROM app.asset_definition
      WHERE printing_id = chosen_printing;

      inv_id := app.ensure_inventory(owner, asset_def_id);

      INSERT INTO app.ledger_posting(
        operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref
      )
      VALUES (
        operation, inv_id, 'credit', card_row.qty, 'starter_welcome_v1', actor::text
      );

      cards_granted := cards_granted + card_row.qty;

      IF rev_id IS NOT NULL THEN
        INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
        VALUES (rev_id, chosen_def, chosen_printing, 'main', card_row.qty);
      END IF;
    END IF;
  END LOOP;

  -- 2. Canonical 17 non-land Magic 2012 (M12) cards per chosen Crucible half-deck
  --    (mirrors services/application/src/onboarding.rs::crucible_m12_welcome_half_deck).
  IF crucible_rev_id IS NOT NULL THEN
    FOR card_row IN
      WITH m12_half_cards(color, card_name, qty) AS (
        VALUES
          -- White
          ('white', 'Gideon''s Lawkeeper', 2),
          ('white', 'Elite Vanguard', 2),
          ('white', 'Stormfront Pegasus', 2),
          ('white', 'Alabaster Mage', 2),
          ('white', 'Griffin Sentinel', 2),
          ('white', 'Serra Angel', 2),
          ('white', 'Pacifism', 2),
          ('white', 'Oblivion Ring', 2),
          ('white', 'Aegis Angel', 1),
          -- Blue
          ('blue', 'Unsummon', 2),
          ('blue', 'Phantasmal Bear', 2),
          ('blue', 'Merfolk Looter', 2),
          ('blue', 'Negate', 2),
          ('blue', 'Aether Adept', 2),
          ('blue', 'Skywinder Drake', 2),
          ('blue', 'Frost Breath', 2),
          ('blue', 'Aven Fleetwing', 2),
          ('blue', 'Sphinx of Uthuun', 1),
          -- Black
          ('black', 'Tormented Soul', 2),
          ('black', 'Child of Night', 2),
          ('black', 'Reassembling Skeleton', 2),
          ('black', 'Doom Blade', 2),
          ('black', 'Sorin''s Thirst', 2),
          ('black', 'Bloodrage Vampire', 2),
          ('black', 'Gravedigger', 2),
          ('black', 'Sengir Vampire', 2),
          ('black', 'Rune-Scarred Demon', 1),
          -- Red
          ('red', 'Shock', 2),
          ('red', 'Goblin Arsonist', 2),
          ('red', 'Incinerate', 2),
          ('red', 'Stormblood Berserker', 2),
          ('red', 'Crimson Mage', 2),
          ('red', 'Blood Ogre', 2),
          ('red', 'Chandra''s Outrage', 2),
          ('red', 'Volcanic Dragon', 2),
          ('red', 'Flameblast Dragon', 1),
          -- Green
          ('green', 'Llanowar Elves', 2),
          ('green', 'Garruk''s Companion', 2),
          ('green', 'Rampant Growth', 2),
          ('green', 'Titanic Growth', 2),
          ('green', 'Sacred Wolf', 2),
          ('green', 'Giant Spider', 2),
          ('green', 'Acidic Slime', 2),
          ('green', 'Stampeding Rhino', 2),
          ('green', 'Garruk''s Horde', 1)
      )
      SELECT hc.card_name, hc.qty
      FROM m12_half_cards hc
      WHERE hc.color IN (c1, c2)
    LOOP
      chosen_printing := NULL;
      chosen_def := NULL;

      -- Prefer Magic 2012 (m12) nonfoil printing, falling back to any non-token printing by exact name.
      SELECT p.id, p.definition_id INTO chosen_printing, chosen_def
      FROM app.card_definition cd
      JOIN app.printing p ON p.definition_id = cd.id
      LEFT JOIN app.card_set cs ON cs.id = p.set_id
      WHERE lower(cd.name) = lower(card_row.card_name)
        AND coalesce(cd.type_line, '') NOT LIKE 'Token %'
      ORDER BY
        (CASE WHEN lower(coalesce(cs.code, '')) = 'm12' THEN 0 ELSE 1 END),
        (CASE WHEN p.finish = 'nonfoil' THEN 0 ELSE 1 END),
        p.id
      LIMIT 1;

      IF chosen_printing IS NOT NULL THEN
        INSERT INTO app.asset_definition(kind, printing_id)
        VALUES ('card', chosen_printing)
        ON CONFLICT (printing_id) DO NOTHING;

        SELECT id INTO STRICT asset_def_id
        FROM app.asset_definition
        WHERE printing_id = chosen_printing;

        inv_id := app.ensure_inventory(owner, asset_def_id);

        INSERT INTO app.ledger_posting(
          operation_id, inventory_asset_id, direction, quantity, source_kind, source_ref
        )
        VALUES (
          operation, inv_id, 'credit', card_row.qty, 'starter_welcome_v1', actor::text
        );

        cards_granted := cards_granted + card_row.qty;

        INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
        VALUES (crucible_rev_id, chosen_def, chosen_printing, 'main', card_row.qty);
      END IF;
    END LOOP;
  END IF;

  -- 3. Add 13 canonical unlimited basic lands per chosen color (26 total) to each 60-card deck.
  IF rev_id IS NOT NULL OR crucible_rev_id IS NOT NULL THEN
    FOREACH color_item IN ARRAY ARRAY[c1, c2] LOOP
      basic_name := CASE color_item
        WHEN 'white' THEN 'Plains'
        WHEN 'blue' THEN 'Island'
        WHEN 'black' THEN 'Swamp'
        WHEN 'red' THEN 'Mountain'
        WHEN 'green' THEN 'Forest'
      END;

      chosen_printing := NULL;
      chosen_def := NULL;
      SELECT p.id, p.definition_id INTO chosen_printing, chosen_def
      FROM app.card_definition cd
      JOIN app.printing p ON p.definition_id = cd.id
      LEFT JOIN app.card_set cs ON cs.id = p.set_id
      WHERE lower(cd.name) = lower(basic_name)
        AND coalesce(cd.type_line, '') NOT LIKE 'Token %'
      ORDER BY
        (CASE WHEN lower(coalesce(cs.code, '')) = 'fdn'
                   AND p.finish = 'nonfoil'
                   AND p.collector_number = (CASE basic_name
                     WHEN 'Plains' THEN '273'
                     WHEN 'Island' THEN '274'
                     WHEN 'Swamp' THEN '276'
                     WHEN 'Mountain' THEN '278'
                     WHEN 'Forest' THEN '281'
                   END)
              THEN 0 ELSE 1 END),
        (CASE WHEN lower(coalesce(cs.code, '')) = 'fdn' THEN 0 ELSE 1 END),
        (CASE WHEN p.finish = 'nonfoil' THEN 0 ELSE 1 END),
        p.id
      LIMIT 1;

      IF chosen_def IS NOT NULL THEN
        IF rev_id IS NOT NULL THEN
          INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
          VALUES (rev_id, chosen_def, chosen_printing, 'main', 13);
        END IF;
        IF crucible_rev_id IS NOT NULL THEN
          INSERT INTO app.deck_entry(revision_id, definition_id, printing_id, section, quantity)
          VALUES (crucible_rev_id, chosen_def, chosen_printing, 'main', 13);
        END IF;
      END IF;
    END LOOP;

    IF rev_id IS NOT NULL THEN
      UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = rev_id;
      UPDATE app.deck SET current_revision_id = rev_id WHERE id = deck_id;
    END IF;

    IF crucible_rev_id IS NOT NULL THEN
      UPDATE app.deck_revision SET sealed_at = clock_timestamp() WHERE id = crucible_rev_id;
      UPDATE app.deck SET current_revision_id = crucible_rev_id WHERE id = crucible_deck_id;
    END IF;
  END IF;

  UPDATE app.ledger_operation SET state = 'committed' WHERE id = operation;

  INSERT INTO app.starter_welcome_claim(account_id, deck_codes, origin, grant_operation_id)
  VALUES (actor, ARRAY[code1, code2], 'starter_welcome', operation);

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'alreadyClaimed', false,
      'deckCodes', jsonb_build_array(code1, code2),
      'deckId', deck_id,
      'deckName', deck_name,
      'crucibleDeckId', crucible_deck_id,
      'crucibleDeckName', CASE WHEN crucible_deck_id IS NOT NULL THEN crucible_deck_name ELSE NULL END,
      'cardsGranted', cards_granted
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.claim_starter_welcome_decks(text[])
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.claim_starter_welcome_decks(text[])
  TO authenticated, service_role;

CREATE OR REPLACE FUNCTION app.read_my_onboarding() RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  actor uuid := app.current_account_id();
  authority jsonb;
  claim_row app.starter_welcome_claim;
  ob_row app.account_onboarding;
  deck_id uuid := NULL;
  crucible_deck_id uuid := NULL;
BEGIN
  IF actor IS NULL THEN
    authority := app.read_current_session();
    IF authority->>'status' = 'fail' THEN
      RETURN authority;
    END IF;
    RETURN jsonb_build_object('status', 'fail', 'data', jsonb_build_object('account', 'unavailable'));
  END IF;

  PERFORM app.ensure_account_quests(actor);
  PERFORM app.drain_actor_quest_activity(actor);
  PERFORM app.ensure_account_milestones(actor);
  PERFORM app.drain_actor_milestone_activity(actor);

  SELECT * INTO claim_row FROM app.starter_welcome_claim WHERE account_id = actor;
  SELECT * INTO ob_row FROM app.account_onboarding WHERE account_id = actor;

  IF claim_row.account_id IS NOT NULL THEN
    SELECT d.id INTO deck_id
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Foundations'
    ORDER BY d.id
    LIMIT 1;

    SELECT d.id INTO crucible_deck_id
    FROM app.deck d
    WHERE d.account_id = actor AND d.mode = 'collection' AND d.name LIKE '%Crucible'
    ORDER BY d.id
    LIMIT 1;
  END IF;

  RETURN jsonb_build_object(
    'status', 'success',
    'data', jsonb_build_object(
      'completed', (ob_row.completed_at IS NOT NULL),
      'starterDeckClaim', CASE
        WHEN claim_row.account_id IS NOT NULL THEN jsonb_build_object(
          'deckCodes', to_jsonb(claim_row.deck_codes),
          'deckId', deck_id,
          'crucibleDeckId', crucible_deck_id,
          'claimedAt', claim_row.claimed_at
        )
        ELSE NULL
      END,
      'howHeard', ob_row.how_heard,
      'howHeardDetail', ob_row.how_heard_detail
    )
  );
END $$;

REVOKE ALL ON FUNCTION app.read_my_onboarding()
  FROM PUBLIC, anon, authenticated, service_role, supabase_auth_admin;
GRANT EXECUTE ON FUNCTION app.read_my_onboarding()
  TO authenticated, service_role;

COMMIT;
