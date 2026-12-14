-- Keep print IDs independent of the existing sleeve, dice and playmat sequences.
INSERT INTO app.cosmetic (
  id, kind, asset_ref, state, is_free, display_name, name, description, price_cents, rarity
) VALUES
  ('e0000008-0001-4000-8000-000000000001', 'back', 'store-back-locksmith', 'active', false,
   'Locksmith', 'Locksmith', 'Opposing trefoil keys turn around a red escutcheon.', 149, 'uncommon'),
  ('e0000008-0001-4000-8000-000000000002', 'back', 'store-back-the-bellows', 'active', false,
   'The Bellows', 'The Bellows', 'Alternating folds of scarlet and apricot meet at a bone pin.', 149, 'uncommon'),
  ('e0000008-0001-4000-8000-000000000003', 'back', 'store-back-folded-peaks', 'active', false,
   'Folded Peaks', 'Folded Peaks', 'A ribbon of pale sky separates two angular mountain ranges.', 149, 'uncommon'),
  ('e0000008-0001-4000-8000-000000000004', 'back', 'store-back-porcelain-garden', 'active', false,
   'Porcelain Garden', 'Porcelain Garden', 'Cobalt vines curl around three ceramic rosettes.', 199, 'rare'),
  ('e0000008-0001-4000-8000-000000000005', 'back', 'store-back-the-rookery', 'active', false,
   'The Rookery', 'The Rookery', 'Twin stairways cross under a vermilion sky.', 199, 'rare'),
  ('e0000008-0001-4000-8000-000000000006', 'back', 'store-back-two-harbors', 'active', false,
   'Two Harbors', 'Two Harbors', 'A beam sweeps across the headland to the opposite shore.', 199, 'rare'),
  ('e0000008-0001-4000-8000-000000000007', 'back', 'store-back-briar-hare', 'active', false,
   'Briar Hare', 'Briar Hare', 'Two running hares cross a hedge of rose hips.', 199, 'rare'),
  ('e0000008-0001-4000-8000-000000000008', 'back', 'store-back-moon-gate', 'active', false,
   'Moon Gate', 'Moon Gate', 'A crescent hangs between pines above the arch of a bridge.', 249, 'mythic'),
  ('e0000008-0001-4000-8000-000000000009', 'back', 'store-back-deep-sound', 'active', false,
   'Deep Sound', 'Deep Sound', 'Coral squid trail looping tentacles across a midnight sea.', 249, 'mythic'),
  ('e0000008-0001-4000-8000-000000000010', 'back', 'store-back-night-orchard', 'active', false,
   'Night Orchard', 'Night Orchard', 'Split pomegranates set between mirrored olive branches.', 249, 'mythic');
