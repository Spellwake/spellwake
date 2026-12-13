-- Store the primary visible finish on the immutable revision. It is presentation
-- metadata only. Existing revisions still use the local printing if available.
ALTER TABLE app.custom_card_revision ADD COLUMN primary_printing jsonb
  CHECK (primary_printing IS NULL OR (
    jsonb_typeof(primary_printing) = 'object' AND primary_printing ?& ARRAY['finish','frameStyle']
    AND jsonb_typeof(primary_printing->'finish') = 'string'
    AND length(primary_printing->>'finish') BETWEEN 1 AND 48
    AND jsonb_typeof(primary_printing->'frameStyle') = 'string'
    AND primary_printing->>'frameStyle' IN ('modern','modern_2003','future_sight','textless',
      'borderless','extended','retro','showcase','full_art')
    AND primary_printing - 'finish' - 'frameStyle' = '{}'::jsonb
    AND (primary_printing->>'finish' <> 'Original Frame Foil'
      OR (primary_printing->>'frameStyle' = 'retro' AND layout IN ('normal','token','transform','modal_dfc')))
  ));

DO $migration$
DECLARE
  cmd regprocedure;
  src text;
BEGIN
  FOREACH cmd IN ARRAY ARRAY[
    'app.create_custom_card_command(uuid,uuid,uuid,jsonb)'::regprocedure,
    'app.save_custom_card_revision_command(uuid,uuid,uuid,uuid,uuid,jsonb)'::regprocedure
  ] LOOP
    src := pg_get_functiondef(cmd);
    src := replace(src,'visual_frame_accents_json, flavor_texts_json,','visual_frame_accents_json, primary_printing, flavor_texts_json,');
    src := replace(src,'v_faces, v_accents, v_flavors,',
      $sql$v_faces, v_accents, NULLIF(p_payload->'primaryPrinting','null'::jsonb), v_flavors,$sql$);
    IF strpos(src,'primary_printing') = 0 OR strpos(src,'primaryPrinting') = 0 THEN
      RAISE EXCEPTION 'Unexpected custom card insert in %', cmd;
    END IF;
    EXECUTE src;
  END LOOP;
  src := pg_get_functiondef('app.custom_card_revision_json(app.custom_card_revision)'::regprocedure);
  src := replace(src, $sql$'visualFrameAccents', p_rev.visual_frame_accents_json,$sql$,
    $sql$'visualFrameAccents', p_rev.visual_frame_accents_json,
    'primaryPrinting', p_rev.primary_printing,$sql$);
  IF strpos(src,'p_rev.primary_printing') = 0 THEN RAISE EXCEPTION 'Unexpected revision reader'; END IF;
  EXECUTE src;
END $migration$;
