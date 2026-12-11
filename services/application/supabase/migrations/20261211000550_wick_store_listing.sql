BEGIN;

INSERT INTO app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity)
VALUES ('e0000007-0001-4000-8000-000000000001', 'pet', 'store-pet-wick', 'active', false,
        'Wick', 'Wick', 'A little green flame that flares up when tapped.', 499, 'mythic')
ON CONFLICT (id) DO NOTHING;

-- The catalogue contract requires a boolean even if some optional slots are empty.
DO $listing$
DECLARE
  original text := pg_get_functiondef('app.read_cosmetic_catalogue_rich'::regproc);
  needle text := $sql$'equipped', c.id IN (prof.default_back_id, prof.default_sleeve_id, prof.default_dice_id, prof.default_playmat_id, prof.default_pet_id)$sql$;
  replacement text := $sql$'equipped', COALESCE(c.id IN (prof.default_back_id, prof.default_sleeve_id, prof.default_dice_id, prof.default_playmat_id, prof.default_pet_id), false)$sql$;
BEGIN
  IF strpos(original, needle) > 0 THEN
    EXECUTE replace(original, needle, replacement);
  ELSIF strpos(original, replacement) = 0 THEN
    RAISE EXCEPTION 'Unexpected definition of app.read_cosmetic_catalogue_rich';
  END IF;
END $listing$;

COMMIT;
