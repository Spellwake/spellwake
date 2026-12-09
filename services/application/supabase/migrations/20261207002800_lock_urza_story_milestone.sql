-- Lock Urza Character Story League Milestone (#45):
--   The Artificer's Legacy (urza-story-v1): 14d · 1,500 buy-in · 16 steps · 32,000 total coins.

BEGIN;

INSERT INTO app.milestone_definition (
  key, title, art_query, icon_key, buy_in_coins, duration_days, is_starter, active
) VALUES (
  'urza-story-v1',
  'The Artificer''s Legacy',
  '!"Urza, Planeswalker" game:paper',
  'gears',
  1500,
  14,
  false,
  true
)
ON CONFLICT (key) DO NOTHING;

WITH step_seed(def_key, step_index, objective_text, fact_kind, fact_subject, target, reward_coins, icon_key) AS (
  VALUES
    -- 45. The Artificer's Legacy (urza-story-v1): 14d · 1,500 buy-in · 16 steps · 32,000 total
    ('urza-story-v1',  0, 'Return 3+ artifacts with Tocasia, Dig Site Mentor''s graveyard ability while controlling Urza or Mishra',          'native:story:urza-tocasia-excavation',        NULL, 1,  600, 'gears'),
    ('urza-story-v1',  1, 'Kill Tocasia, Dig Site Mentor with The Mightstone and Weakstone (-5/-5) while controlling Caves of Koilos',      'native:story:urza-koilos-powerstone-split',   NULL, 1,  800, 'gem'),
    ('urza-story-v1',  2, 'Put 2+ artifacts into play with Queen Kayla bin-Kroog while controlling Urza, Prince of Kroog',                  'native:story:urza-kroog-kayla-artificer',     NULL, 1, 1000, 'crown'),
    ('urza-story-v1',  3, 'Tap Urza''s Mine, Power Plant, and Tower for 7+ mana in one turn and resolve Urza''s Saga Ch. III',              'native:story:urza-brothers-war-tron-saga',    NULL, 1, 1200, 'tower-observation'),
    ('urza-story-v1',  4, 'Destroy 6+ permanents with Urza''s Sylex and tutor a Teferi or Karn planeswalker with its exile trigger',        'native:story:urza-sylex-blast',               NULL, 1, 1400, 'meteor'),
    ('urza-story-v1',  5, 'Meld Urza, Lord Protector and The Mightstone and Weakstone into Urza, Planeswalker and activate him twice',      'native:story:urza-meld-planeswalker',         NULL, 1, 1600, 'sparkles'),
    ('urza-story-v1',  6, 'Give Xantcha, Sleeper Agent to an opponent and activate her {3} ability 3+ times in one game',                   'native:story:urza-xantcha-sleeper-agent',     NULL, 1, 1800, 'masks-theater'),
    ('urza-story-v1',  7, 'Create Serra the Benevolent''s -6 emblem while controlling a Powerstone or an Urza',                             'native:story:urza-serras-realm-collapse',     NULL, 1, 2000, 'feather'),
    ('urza-story-v1',  8, 'Tap artifacts for 5+ {U} with Urza, Lord High Artificer in a turn and cast 2+ cards exiled with his {5}',        'native:story:urza-lord-high-artificer',       NULL, 1, 2150, 'wand-sparkles'),
    ('urza-story-v1',  9, 'Animate a noncreature artifact with Karn, Silver Golem and deal 4+ combat damage with it',                       'native:story:urza-karn-silver-golem',         NULL, 1, 2300, 'shield'),
    ('urza-story-v1', 10, 'Untap 5+ lands with Time Spiral and cast 3+ more spells while controlling Urza, Karn, Barrin, Jhoira, or Teferi','native:story:urza-tolarian-time-disaster',   NULL, 1, 2450, 'hourglass'),
    ('urza-story-v1', 11, 'Crew Weatherlight with Gerrard, Sisay, Hanna, or Karn, hit an opponent, and draw a historic card with it',       'native:story:urza-skyship-weatherlight',      NULL, 1, 2600, 'compass'),
    ('urza-story-v1', 12, 'Recolor 3+ spells/permanents with Blind Seer in a game and counter, destroy, or exile one you recolored',        'native:story:urza-blind-seer',                NULL, 1, 2750, 'eye'),
    ('urza-story-v1', 13, 'Exile 5+ permanents with Urza''s Ruinous Blast controlling 2+ of Urza, Freyalise, Windgrace, Tevesh Szat, or Guff','native:story:urza-nine-titans-blast',       NULL, 1, 2950, 'bolt'),
    ('urza-story-v1', 14, 'With Phyrexian Arena out, kill an Urza with Vindicate, Yawgmoth''s -1/-1 ability, or Gerrard combat damage',     'native:story:urza-phyrexian-arena-duel',      NULL, 1, 3100, 'swords'),
    ('urza-story-v1', 15, 'Exile 2+ opponent permanents with Legacy Weapon ({W}{U}{B}{R}{G}) controlling Karn, Weatherlight, or Gerrard and win','native:story:urza-legacy-weapon-win',    NULL, 1, 3300, 'trophy-star')
)
INSERT INTO app.milestone_step_definition (
  milestone_definition_id,
  step_index,
  objective_text,
  fact_kind,
  fact_subject,
  target,
  reward_coins,
  icon_key
)
SELECT
  d.id,
  s.step_index,
  s.objective_text,
  s.fact_kind,
  s.fact_subject,
  s.target,
  s.reward_coins,
  s.icon_key
FROM step_seed s
JOIN app.milestone_definition d ON d.key = s.def_key
ON CONFLICT (milestone_definition_id, step_index) DO NOTHING;

COMMIT;
