-- Phase 2: Preserve structured revealTree (slot order, 18 foil finishKinds,
-- and serialNumber) when reading pack opening receipts via read_pack_open.
CREATE OR REPLACE FUNCTION app.read_pack_open(p_actor uuid, p_open uuid) RETURNS jsonb
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = '' AS $$
DECLARE
  opened app.pack_open_receipt;
  payload jsonb;
  out_json jsonb;
BEGIN
  SELECT r.* INTO opened
  FROM app.pack_open_receipt r
  JOIN app.inventory_asset i ON i.id = r.inventory_asset_id
  JOIN app.asset_owner o ON o.id = i.owner_id
  JOIN app.account a ON a.id = o.account_id
  WHERE r.id = p_open
    AND a.id = p_actor
    AND a.state IN ('active', 'deletion_pending');
  IF NOT FOUND THEN
    RAISE EXCEPTION USING ERRCODE = '42501', MESSAGE = 'pack outcome unavailable';
  END IF;
  payload := opened.result_ref::jsonb;
  out_json := jsonb_build_object(
    'id', opened.id,
    'inventoryAssetId', opened.inventory_asset_id,
    'recipeId', opened.recipe_id,
    'operationId', opened.operation_id,
    'contents', payload->'contents'
  );
  IF payload ? 'revealTree' AND payload->'revealTree' IS NOT NULL AND payload->'revealTree' <> 'null'::jsonb THEN
    out_json := out_json || jsonb_build_object('revealTree', payload->'revealTree');
  END IF;
  RETURN out_json;
END $$;
