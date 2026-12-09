export type LimitedColor = "W" | "U" | "B" | "R" | "G" | "M" | "C" | "L";
export type CardRarity = "common" | "uncommon" | "rare" | "mythic";

export interface EventCard {
  id: string;
  name: string;
  cost: readonly string[];
  manaValue: number;
  color: LimitedColor;
  typeLine: string;
  oracleText: string;
  rarity: CardRarity;
  powerToughness?: string;
  archetypeHint?: string;
  isLegendaryCreature?: boolean;
}

export interface BasicLandSpec {
  id: string;
  symbol: "W" | "U" | "B" | "R" | "G";
  name: string;
}

export const BASIC_LANDS: readonly BasicLandSpec[] = [
  { id: "basic-plains", symbol: "W", name: "Plains" },
  { id: "basic-island", symbol: "U", name: "Island" },
  { id: "basic-swamp", symbol: "B", name: "Swamp" },
  { id: "basic-mountain", symbol: "R", name: "Mountain" },
  { id: "basic-forest", symbol: "G", name: "Forest" },
];

export const DEMO_PACK_CARDS: readonly EventCard[] = [
  {
    id: "pk-01",
    name: "Maha, Its Feathers Night",
    cost: ["3", "B", "B"],
    manaValue: 5,
    color: "B",
    typeLine: "Legendary Creature — Elemental Bird",
    oracleText:
      "Flying, trample, ward—Discard a card. Creatures your opponents control have base toughness 1.",
    rarity: "mythic",
    powerToughness: "6/5",
    archetypeHint: "Black Control / Removal",
    isLegendaryCreature: true,
  },
  {
    id: "pk-02",
    name: "Kitsa, Otterball Elite",
    cost: ["1", "U"],
    manaValue: 2,
    color: "U",
    typeLine: "Legendary Creature — Otter Wizard",
    oracleText:
      "Vigilance, prowess. {T}: Draw a card, then discard a card. {2}, {T}: Copy target instant or sorcery spell you control if Kitsa's power is 3 or greater.",
    rarity: "mythic",
    powerToughness: "1/3",
    archetypeHint: "Izzet Spells",
    isLegendaryCreature: true,
  },
  {
    id: "pk-03",
    name: "Heartfire Hero",
    cost: ["R"],
    manaValue: 1,
    color: "R",
    typeLine: "Creature — Mouse Soldier",
    oracleText:
      "Valiant — Whenever Heartfire Hero becomes the target of a spell or ability you control for the first time each turn, put a +1/+1 counter on it. When it dies, it deals damage equal to its power to each opponent.",
    rarity: "uncommon",
    powerToughness: "1/1",
    archetypeHint: "Boros Mice",
  },
  {
    id: "pk-04",
    name: "Hunter's Talent",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Enchantment — Class",
    oracleText:
      "When Hunter's Talent enters, target creature you control deals damage equal to its power to target creature you don't control. Level 2: Attacking creatures get +1/+0 and trample.",
    rarity: "uncommon",
    archetypeHint: "Green Midrange",
  },
  {
    id: "pk-05",
    name: "Banishing Light",
    cost: ["2", "W"],
    manaValue: 3,
    color: "W",
    typeLine: "Enchantment",
    oracleText:
      "When Banishing Light enters, exile target nonland permanent an opponent controls until Banishing Light leaves the battlefield.",
    rarity: "uncommon",
    archetypeHint: "White Removal",
  },
  {
    id: "pk-06",
    name: "Savor",
    cost: ["1", "B"],
    manaValue: 2,
    color: "B",
    typeLine: "Instant",
    oracleText:
      "Target creature gets -2/-2 until end of turn. Create a Food token.",
    rarity: "common",
    archetypeHint: "Golgari Forage",
  },
  {
    id: "pk-07",
    name: "Pond Prophet",
    cost: ["G/U", "G/U"],
    manaValue: 2,
    color: "M",
    typeLine: "Creature — Frog Advisor",
    oracleText: "When Pond Prophet enters, draw a card.",
    rarity: "common",
    powerToughness: "1/1",
    archetypeHint: "Simic Frogs",
  },
  {
    id: "pk-08",
    name: "Take Out the Trash",
    cost: ["1", "R"],
    manaValue: 2,
    color: "R",
    typeLine: "Instant",
    oracleText:
      "Take Out the Trash deals 3 damage to target creature or planeswalker. If you control a Raccoon, you may discard a card. If you do, draw a card.",
    rarity: "common",
    archetypeHint: "Red Removal",
  },
  {
    id: "pk-09",
    name: "Carrot Cake",
    cost: ["1", "W"],
    manaValue: 2,
    color: "W",
    typeLine: "Artifact — Food",
    oracleText:
      "When Carrot Cake enters and when you sacrifice it, create a 1/1 white Rabbit creature token and scry 1. {2}, {T}, Sacrifice: Gain 3 life.",
    rarity: "common",
    archetypeHint: "Selesnya Tokens",
  },
  {
    id: "pk-10",
    name: "Bakersbane Duo",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Creature — Squirrel Raccoon",
    oracleText:
      "When Bakersbane Duo enters, create a Food token. Whenever you expend 4, Bakersbane Duo gets +1/+1 until end of turn.",
    rarity: "common",
    powerToughness: "2/2",
    archetypeHint: "Golgari Forage",
  },
  {
    id: "pk-11",
    name: "Pearl of Wisdom",
    cost: ["2", "U"],
    manaValue: 3,
    color: "U",
    typeLine: "Sorcery",
    oracleText:
      "This spell costs {1} less to cast if you control an Otter. Draw two cards.",
    rarity: "common",
    archetypeHint: "Izzet Spells",
  },
  {
    id: "pk-12",
    name: "Fabled Passage",
    cost: [],
    manaValue: 0,
    color: "L",
    typeLine: "Land",
    oracleText:
      "{T}, Sacrifice Fabled Passage: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle. If you control four or more lands, untap that land.",
    rarity: "rare",
    archetypeHint: "Mana Fixing",
  },
];

export const DEMO_DRAFTED_POOL: readonly EventCard[] = [
  {
    id: "pl-01",
    name: "Wick's Patrol",
    cost: ["4", "B", "B"],
    manaValue: 6,
    color: "B",
    typeLine: "Creature — Rat",
    oracleText:
      "When Wick's Patrol enters, mill three cards. Target creature an opponent controls gets -X/-X until end of turn, where X is the greatest mana value among cards milled this way.",
    rarity: "uncommon",
    powerToughness: "5/3",
  },
  {
    id: "pl-02",
    name: "Fell",
    cost: ["1", "B"],
    manaValue: 2,
    color: "B",
    typeLine: "Sorcery",
    oracleText: "Destroy target creature.",
    rarity: "uncommon",
  },
  {
    id: "pl-03",
    name: "Corpseberry Cultivator",
    cost: ["1", "B/G", "B/G"],
    manaValue: 3,
    color: "M",
    typeLine: "Creature — Squirrel Warlock",
    oracleText:
      "At the beginning of combat on your turn, you may forage. If you do, put a +1/+1 counter on Corpseberry Cultivator.",
    rarity: "common",
    powerToughness: "2/3",
  },
];

export const DEMO_LIMITED_MAINBOARD: readonly EventCard[] = [
  {
    id: "mb-01",
    name: "Maha, Its Feathers Night",
    cost: ["3", "B", "B"],
    manaValue: 5,
    color: "B",
    typeLine: "Legendary Creature — Elemental Bird",
    oracleText:
      "Flying, trample, ward—Discard a card. Creatures your opponents control have base toughness 1.",
    rarity: "mythic",
    powerToughness: "6/5",
    isLegendaryCreature: true,
  },
  {
    id: "mb-02",
    name: "Camellia, the Seedmiser",
    cost: ["1", "B", "G"],
    manaValue: 3,
    color: "M",
    typeLine: "Legendary Creature — Squirrel Warlock",
    oracleText:
      "Menace. Other Squirrels you control have menace. Whenever you sacrifice one or more Foods, create a 1/1 green Squirrel creature token.",
    rarity: "rare",
    powerToughness: "3/3",
    isLegendaryCreature: true,
  },
  {
    id: "mb-03",
    name: "Bonecache Overseer",
    cost: ["B"],
    manaValue: 1,
    color: "B",
    typeLine: "Creature — Squirrel Warlock",
    oracleText:
      "{T}, Pay 1 life: Draw a card. Activate only if three or more cards left your graveyard this turn or if you sacrificed a Food this turn.",
    rarity: "uncommon",
    powerToughness: "1/1",
  },
  {
    id: "mb-04",
    name: "Fell",
    cost: ["1", "B"],
    manaValue: 2,
    color: "B",
    typeLine: "Sorcery",
    oracleText: "Destroy target creature.",
    rarity: "uncommon",
  },
  {
    id: "mb-05",
    name: "Savor",
    cost: ["1", "B"],
    manaValue: 2,
    color: "B",
    typeLine: "Instant",
    oracleText:
      "Target creature gets -2/-2 until end of turn. Create a Food token.",
    rarity: "common",
  },
  {
    id: "mb-06",
    name: "Hunter's Talent",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Enchantment — Class",
    oracleText:
      "When Hunter's Talent enters, target creature you control deals damage equal to its power to target creature you don't control.",
    rarity: "uncommon",
  },
  {
    id: "mb-07",
    name: "Bakersbane Duo",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Creature — Squirrel Raccoon",
    oracleText: "When Bakersbane Duo enters, create a Food token.",
    rarity: "common",
    powerToughness: "2/2",
  },
  {
    id: "mb-08",
    name: "Bakersbane Duo",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Creature — Squirrel Raccoon",
    oracleText: "When Bakersbane Duo enters, create a Food token.",
    rarity: "common",
    powerToughness: "2/2",
  },
  {
    id: "mb-09",
    name: "Vinereap Mentor",
    cost: ["B", "G"],
    manaValue: 2,
    color: "M",
    typeLine: "Creature — Squirrel Druid",
    oracleText:
      "When Vinereap Mentor enters and when it dies, create a Food token.",
    rarity: "uncommon",
    powerToughness: "3/2",
  },
  {
    id: "mb-10",
    name: "Corpseberry Cultivator",
    cost: ["1", "B/G", "B/G"],
    manaValue: 3,
    color: "M",
    typeLine: "Creature — Squirrel Warlock",
    oracleText:
      "At the beginning of combat on your turn, you may forage. If you do, put a +1/+1 counter on Corpseberry Cultivator.",
    rarity: "common",
    powerToughness: "2/3",
  },
  {
    id: "mb-11",
    name: "Corpseberry Cultivator",
    cost: ["1", "B/G", "B/G"],
    manaValue: 3,
    color: "M",
    typeLine: "Creature — Squirrel Warlock",
    oracleText:
      "At the beginning of combat on your turn, you may forage. If you do, put a +1/+1 counter on Corpseberry Cultivator.",
    rarity: "common",
    powerToughness: "2/3",
  },
  {
    id: "mb-12",
    name: "Savor",
    cost: ["1", "B"],
    manaValue: 2,
    color: "B",
    typeLine: "Instant",
    oracleText:
      "Target creature gets -2/-2 until end of turn. Create a Food token.",
    rarity: "common",
  },
  {
    id: "mb-13",
    name: "Treetop Sentries",
    cost: ["3", "G"],
    manaValue: 4,
    color: "G",
    typeLine: "Creature — Squirrel Archer",
    oracleText:
      "Reach. When Treetop Sentries enters, you may forage. If you do, draw a card.",
    rarity: "common",
    powerToughness: "2/4",
  },
  {
    id: "mb-14",
    name: "Treetop Sentries",
    cost: ["3", "G"],
    manaValue: 4,
    color: "G",
    typeLine: "Creature — Squirrel Archer",
    oracleText:
      "Reach. When Treetop Sentries enters, you may forage. If you do, draw a card.",
    rarity: "common",
    powerToughness: "2/4",
  },
  {
    id: "mb-15",
    name: "Thornvault Forager",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Creature — Squirrel Ranger",
    oracleText:
      "{T}: Add {G}. {T}, Forage: Add two mana of any one color. {3}{G}, {T}: Search your library for a Squirrel card.",
    rarity: "rare",
    powerToughness: "2/2",
  },
  {
    id: "mb-16",
    name: "Nocturnal Hunger",
    cost: ["2", "B"],
    manaValue: 3,
    color: "B",
    typeLine: "Instant",
    oracleText:
      "Gift a Food. Destroy target creature. If the gift wasn't promised, you lose 2 life.",
    rarity: "common",
  },
  {
    id: "mb-17",
    name: "Cache Grab",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Instant",
    oracleText:
      "Mill four cards. You may put a permanent card from among the milled cards into your hand. If you control a Squirrel, create a Food token.",
    rarity: "common",
  },
  {
    id: "mb-18",
    name: "Honored Dreyleader",
    cost: ["2", "G"],
    manaValue: 3,
    color: "G",
    typeLine: "Creature — Squirrel Warrior",
    oracleText:
      "Trample. When Honored Dreyleader enters, put a +1/+1 counter on it for each other Squirrel and/or Food you control.",
    rarity: "uncommon",
    powerToughness: "1/1",
  },
  {
    id: "mb-19",
    name: "Wick's Patrol",
    cost: ["4", "B", "B"],
    manaValue: 6,
    color: "B",
    typeLine: "Creature — Rat",
    oracleText:
      "When Wick's Patrol enters, mill three cards. Target creature gets -X/-X until end of turn.",
    rarity: "uncommon",
    powerToughness: "5/3",
  },
  {
    id: "mb-20",
    name: "Curious Forager",
    cost: ["2", "G"],
    manaValue: 3,
    color: "G",
    typeLine: "Creature — Squirrel Druid",
    oracleText:
      "When Curious Forager enters, you may forage. If you do, return target permanent card from your graveyard to your hand.",
    rarity: "uncommon",
    powerToughness: "3/2",
  },
  {
    id: "mb-21",
    name: "Polliwallop",
    cost: ["3", "G"],
    manaValue: 4,
    color: "G",
    typeLine: "Instant",
    oracleText:
      "Target creature you control deals damage equal to twice its power to target creature you don't control.",
    rarity: "common",
  },
  {
    id: "mb-22",
    name: "Glidedive Duo",
    cost: ["4", "B"],
    manaValue: 5,
    color: "B",
    typeLine: "Creature — Bat Lizard",
    oracleText:
      "Flying. When Glidedive Duo enters, each opponent loses 2 life and you gain 2 life.",
    rarity: "common",
    powerToughness: "3/3",
  },
  {
    id: "mb-23",
    name: "Fabled Passage",
    cost: [],
    manaValue: 0,
    color: "L",
    typeLine: "Land",
    oracleText:
      "{T}, Sacrifice Fabled Passage: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
    rarity: "rare",
  },
];

export const DEMO_LIMITED_SIDEBOARD: readonly EventCard[] = [
  {
    id: "sb-01",
    name: "Scales of Shale",
    cost: ["2", "B"],
    manaValue: 3,
    color: "B",
    typeLine: "Instant",
    oracleText:
      "This spell costs {1} less to cast if you control a Lizard. Target creature gets +2/+0 and gains lifelink and indestructible until end of turn.",
    rarity: "common",
  },
  {
    id: "sb-02",
    name: "Pawpatch Formation",
    cost: ["1", "G"],
    manaValue: 2,
    color: "G",
    typeLine: "Instant",
    oracleText:
      "Choose one — Destroy target creature with flying; Destroy target enchantment; or Draw a card and create a Food token.",
    rarity: "uncommon",
  },
  {
    id: "sb-03",
    name: "Thought-Stalker Warlock",
    cost: ["2", "B"],
    manaValue: 3,
    color: "B",
    typeLine: "Creature — Lizard Warlock",
    oracleText:
      "Menace. When Thought-Stalker Warlock enters, choose target opponent. If they lost life this turn, they reveal their hand and you choose a nonland card to discard.",
    rarity: "uncommon",
    powerToughness: "2/2",
  },
  {
    id: "sb-04",
    name: "Heaped Harvest",
    cost: ["2", "G"],
    manaValue: 3,
    color: "G",
    typeLine: "Artifact — Food",
    oracleText:
      "When Heaped Harvest enters and when you sacrifice it, search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
    rarity: "common",
  },
  {
    id: "sb-05",
    name: "High Stride",
    cost: ["G"],
    manaValue: 1,
    color: "G",
    typeLine: "Instant",
    oracleText:
      "Target creature gets +1/+3 and gains reach until end of turn. Untap it.",
    rarity: "common",
  },
  {
    id: "sb-06",
    name: "Daggerfang Duo",
    cost: ["2", "B"],
    manaValue: 3,
    color: "B",
    typeLine: "Creature — Rat Squirrel",
    oracleText: "Deathtouch. When Daggerfang Duo enters, mill two cards.",
    rarity: "common",
    powerToughness: "3/2",
  },
  {
    id: "sb-07",
    name: "Kitsa, Otterball Elite",
    cost: ["1", "U"],
    manaValue: 2,
    color: "U",
    typeLine: "Legendary Creature — Otter Wizard",
    oracleText:
      "Vigilance, prowess. {T}: Draw a card, then discard a card.",
    rarity: "mythic",
    powerToughness: "1/3",
  },
  {
    id: "sb-08",
    name: "Banishing Light",
    cost: ["2", "W"],
    manaValue: 3,
    color: "W",
    typeLine: "Enchantment",
    oracleText:
      "When Banishing Light enters, exile target nonland permanent an opponent controls until Banishing Light leaves the battlefield.",
    rarity: "uncommon",
  },
];

export interface HubStandingRow {
  rank: number;
  playerName: string;
  isSelf?: boolean;
  isBot?: boolean;
  aiTier?: "normal" | "advanced";
  wins: number;
  losses: number;
  draws: number;
  matchPoints: number;
  omwPct: number;
  noShows: number;
  dropped?: boolean;
}

export const DEMO_SWISS_STANDINGS: readonly HubStandingRow[] = [
  { rank: 1, playerName: "Aaron", isSelf: true, wins: 1, losses: 0, draws: 0, matchPoints: 3, omwPct: 66.7, noShows: 0 },
  { rank: 2, playerName: "Archivist Bot", isBot: true, aiTier: "advanced", wins: 1, losses: 0, draws: 0, matchPoints: 3, omwPct: 61.2, noShows: 0 },
  { rank: 3, playerName: "Morgan", wins: 1, losses: 0, draws: 0, matchPoints: 3, omwPct: 55.6, noShows: 0 },
  { rank: 4, playerName: "Riley", wins: 1, losses: 0, draws: 0, matchPoints: 3, omwPct: 50.0, noShows: 0 },
  { rank: 5, playerName: "Sam", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 66.7, noShows: 0 },
  { rank: 6, playerName: "Alex", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 61.2, noShows: 1 },
  { rank: 7, playerName: "Jordan", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 55.6, noShows: 0 },
  { rank: 8, playerName: "Vanguard Bot", isBot: true, aiTier: "normal", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 50.0, noShows: 0 },
];

export const DEMO_COMMANDER_STANDINGS: readonly HubStandingRow[] = [
  { rank: 1, playerName: "Aaron", isSelf: true, wins: 1, losses: 0, draws: 0, matchPoints: 5, omwPct: 64.0, noShows: 0 },
  { rank: 2, playerName: "Archivist Bot", isBot: true, aiTier: "advanced", wins: 1, losses: 0, draws: 0, matchPoints: 5, omwPct: 58.3, noShows: 0 },
  { rank: 3, playerName: "Morgan", wins: 0, losses: 0, draws: 1, matchPoints: 1, omwPct: 62.5, noShows: 0 },
  { rank: 4, playerName: "Riley", wins: 0, losses: 0, draws: 1, matchPoints: 1, omwPct: 54.2, noShows: 0 },
  { rank: 5, playerName: "Sam", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 60.0, noShows: 0 },
  { rank: 6, playerName: "Alex", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 52.0, noShows: 0 },
  { rank: 7, playerName: "Jordan", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 48.0, noShows: 0 },
  { rank: 8, playerName: "Taylor", wins: 0, losses: 1, draws: 0, matchPoints: 0, omwPct: 45.0, noShows: 0 },
];

export interface HubPrizeSlot {
  rank: number;
  itemLabel: string;
  sourceLabel: string;
}

export const DEMO_HUB_PRIZES: readonly HubPrizeSlot[] = [
  { rank: 1, itemLabel: "6× Bloomburrow Play Booster", sourceLabel: "Supply Shop Escrow" },
  { rank: 2, itemLabel: "4× Bloomburrow Play Booster", sourceLabel: "Supply Shop Escrow" },
  { rank: 3, itemLabel: "2× Bloomburrow Play Booster", sourceLabel: "Supply Shop Escrow" },
];
