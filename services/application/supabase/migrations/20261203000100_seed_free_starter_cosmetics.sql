-- Seed the 4 canonical Free Default Sleeves and proper display names for starter
-- cosmetics, and grant all active free cosmetics to existing accounts.

-- Ensure the 3 env-var starter cosmetics have proper human-readable names.
update app.cosmetic
set
  name = 'Spellwake Midnight Back',
  display_name = 'Spellwake Midnight Back'
where id = '00000000-0000-4000-8000-000000000001'
  and (name is null or btrim(name) = '');

update app.cosmetic
set
  name = 'Spellwake Midnight Matte',
  display_name = 'Spellwake Midnight Matte'
where id = '00000000-0000-4000-8000-000000000002'
  and (name is null or btrim(name) = '');

update app.cosmetic
set
  name = 'Spellwake Obsidian Die',
  display_name = 'Spellwake Obsidian Die'
where id = '00000000-0000-4000-8000-000000000003'
  and (name is null or btrim(name) = '');

-- Seed the remaining 3 Free Default Sleeves from the locked 3D sleeve catalog.
insert into app.cosmetic (id, kind, asset_ref, state, is_free, display_name, name, description)
values
  (
    '00000000-0000-4000-8000-000000000012',
    'sleeve',
    'default-sleeve-midnight-gloss',
    'active',
    true,
    'Spellwake Midnight Gloss',
    'Spellwake Midnight Gloss',
    'Smooth high-gloss clearcoat version of the Spellwake Midnight sleeve with the official Spellwake emblem and pinched welded edges.'
  ),
  (
    '00000000-0000-4000-8000-000000000013',
    'sleeve',
    'default-sleeve-midnight-solid-matte',
    'active',
    true,
    'Obsidian Charcoal Matte',
    'Obsidian Charcoal Matte',
    'Solid obsidian-charcoal everyday tournament matte sleeve with fine pebbled micro-grain and pinched welded edges.'
  ),
  (
    '00000000-0000-4000-8000-000000000014',
    'sleeve',
    'default-sleeve-charcoal-gloss',
    'active',
    true,
    'Obsidian Charcoal Gloss',
    'Obsidian Charcoal Gloss',
    'Smooth high-gloss clearcoat solid obsidian-charcoal everyday tournament sleeve with pinched welded edges.'
  )
on conflict (id) do nothing;

-- Grant every active free cosmetic to every existing non-deleted account.
insert into app.cosmetic_grant (account_id, cosmetic_id, source_kind, state)
select a.id, c.id, 'free', 'active'
from app.account a
cross join app.cosmetic c
where a.state <> 'deleted'
  and c.is_free = true
  and c.state = 'active'
on conflict do nothing;
