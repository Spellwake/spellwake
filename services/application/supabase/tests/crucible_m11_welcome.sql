-- Local Supabase only, with a populated catalog and inaugural legality.
-- Create real session and auth receipts as in tests/bootstrap.sql, using the
-- complete set of required local Supabase auth columns. No fixture survives.
BEGIN;
DO $welcome$
DECLARE
  colors text[] := ARRAY['white', 'blue', 'black', 'red', 'green'];
  subject uuid;
  actor uuid;
  session_key uuid;
  principal text;
  binding_id uuid;
  grant_id uuid;
  answer jsonb;
  result record;
  checked integer := 0;
  latest uuid;
BEGIN
  SELECT lr.id INTO STRICT latest
  FROM app.legality_revision lr
  WHERE EXISTS (SELECT 1 FROM app.card_legality cl WHERE cl.legality_revision_id = lr.id)
  ORDER BY lr.effective_at DESC, lr.imported_at DESC, lr.id DESC LIMIT 1;

  FOR i IN 1..4 LOOP
    FOR j IN i+1..5 LOOP
      subject := gen_random_uuid();
      actor := gen_random_uuid();
      INSERT INTO auth.users(id) VALUES (subject);
      session_key := gen_random_uuid();
      principal := 'auth:' || app.auth_uuid_hash(subject);
      INSERT INTO auth.sessions(id, user_id, refresh_token_hmac_key, refresh_token_counter)
      VALUES (session_key, subject, 'fixture-only-key', 0);
      INSERT INTO auth.mfa_amr_claims(id, session_id, authentication_method, created_at, updated_at)
      VALUES (gen_random_uuid(), session_key, 'otp', now(), now());
      INSERT INTO app.command_receipt(principal_key, scope, request_ref, target_ref, payload_hash, state, result_ref)
      VALUES (principal, 'auth_binding_v1', 'primary', 'primary', app.auth_json_hash(jsonb_build_object(
        'version', 1, 'scope', 'auth_binding_v1', 'subjectHash', app.auth_uuid_hash(subject))),
        'pending', '') RETURNING id INTO binding_id;
      PERFORM app.accept_auth_receipt(binding_id, jsonb_build_object(
        'version', 1, 'method', 'email_code', 'proofHash', repeat('a',64)));
      INSERT INTO app.command_receipt(principal_key, scope, request_ref, target_ref, payload_hash, state, result_ref)
      VALUES (principal, 'auth_session_v1', app.auth_uuid_hash(session_key), binding_id::text,
        app.auth_json_hash(jsonb_build_object('version', 1, 'scope', 'auth_session_v1',
          'subjectHash', app.auth_uuid_hash(subject), 'sessionHash', app.auth_uuid_hash(session_key),
          'bindingId', binding_id::text)), 'pending', '') RETURNING id INTO grant_id;
      PERFORM app.accept_auth_receipt(grant_id, jsonb_build_object(
        'version', 1, 'method', 'email_code', 'initialClass', 'otp', 'bindingId', binding_id::text,
        'proofHash', repeat('a',64)));
      INSERT INTO app.account(id, auth_subject, username, sign_in_method, created_at, state)
      VALUES (actor, subject, 'Welcome' || left(md5(subject::text), 10), 'email_code', now(), 'active');
      INSERT INTO app.asset_owner(account_id, state) VALUES (actor, 'active');
      INSERT INTO app.profile(account_id, default_back_id, default_sleeve_id, default_dice_id)
      VALUES (actor,
        (SELECT id FROM app.cosmetic WHERE kind = 'back' AND is_free AND state = 'active' LIMIT 1),
        (SELECT id FROM app.cosmetic WHERE kind = 'sleeve' AND is_free AND state = 'active' LIMIT 1),
        (SELECT id FROM app.cosmetic WHERE kind = 'dice' AND is_free AND state = 'active' LIMIT 1));
      PERFORM set_config('request.jwt.claims', jsonb_build_object(
        'sub', subject, 'session_id', session_key, 'role', 'authenticated', 'aud', 'authenticated',
        'exp', extract(epoch FROM now() + interval '1 day')::bigint,
        'spellwake_auth', jsonb_build_object('version', 1, 'method', 'email_code',
          'bindingId', binding_id, 'sessionGrantId', grant_id))::text, true);
      answer := app.claim_starter_welcome_decks(ARRAY[colors[i], colors[j]]);
      IF answer #>> '{data,cardsGranted}' IS DISTINCT FROM '68'
         OR answer #>> '{data,alreadyClaimed}' IS DISTINCT FROM 'false' THEN
        RAISE EXCEPTION 'Welcome grant failed for % and %: %', colors[i], colors[j], answer;
      END IF;

      FOR result IN
        SELECT f.key AS format_key, sum(e.quantity) AS total,
          sum(e.quantity) FILTER (WHERE cd.type_line LIKE 'Basic Land%' AND cs.code = 'FDN') AS basics,
          sum(e.quantity) FILTER (WHERE cd.type_line NOT LIKE 'Basic Land%' AND
            cs.code = CASE f.key WHEN 'crucible' THEN 'M11' ELSE 'FDN' END) AS owned,
          coalesce(sum(e.quantity) FILTER (WHERE cd.name = 'Yavimaya Wurm'), 0) AS wurms,
          count(*) FILTER (WHERE p.finish <> 'nonfoil' OR cd.stage2_playable IS NOT TRUE
            OR cl.status IS DISTINCT FROM 'legal') AS rejected
        FROM app.deck d
        JOIN app.format f ON f.id = d.format_id
        JOIN app.deck_entry e ON e.revision_id = d.current_revision_id
        JOIN app.printing p ON p.id = e.printing_id
        JOIN app.card_set cs ON cs.id = p.set_id
        JOIN app.card_definition cd ON cd.id = e.definition_id
        LEFT JOIN app.card_legality cl ON cl.definition_id = e.definition_id
          AND cl.format_id = f.id AND cl.legality_revision_id = latest
        WHERE d.account_id = actor AND f.key IN ('standard', 'crucible')
        GROUP BY f.key
      LOOP
        IF result.format_key = 'crucible' AND result.wurms <>
           (CASE WHEN 'green' IN (colors[i], colors[j]) THEN 2 ELSE 0 END) THEN
          RAISE EXCEPTION 'Unexpected green welcome cards for % and %', colors[i], colors[j];
        END IF;
        IF result.total <> 60 OR result.basics IS DISTINCT FROM 26
           OR result.owned IS DISTINCT FROM 34 OR result.rejected <> 0 THEN
          RAISE EXCEPTION 'Welcome deck failed for % and %: %', colors[i], colors[j], result;
        END IF;
        checked := checked + 1;
      END LOOP;
      answer := app.claim_starter_welcome_decks(ARRAY[colors[j], colors[i]]);
      IF answer #>> '{data,alreadyClaimed}' IS DISTINCT FROM 'true'
         OR (SELECT count(*) FROM app.deck WHERE account_id = actor) <> 2 THEN
        RAISE EXCEPTION 'Repeated welcome claim failed for % and %', colors[i], colors[j];
      END IF;
    END LOOP;
  END LOOP;
  IF checked <> 20 THEN RAISE EXCEPTION 'Expected 20 decks, got %', checked; END IF;
  RAISE NOTICE 'Verified 10 color pairs and 20 welcome decks';
END
$welcome$;
ROLLBACK;
