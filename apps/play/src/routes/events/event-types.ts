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
  flavorName?: string | null;
  layout?: string | null;
  faceUrl?: string | null;
  backUrl?: string | null;
  artUrl?: string | null;
}

export interface BasicLandSpec {
  id: string;
  symbol: "W" | "U" | "B" | "R" | "G";
  name: string;
}

export interface HubStandingRow {
  participantId: string;
  accountId: string | null;
  rank: number | null;
  playerName: string;
  isSelf?: boolean;
  isBot?: boolean;
  aiTier?: "normal" | "advanced";
  wins: number | null;
  losses: number | null;
  draws: number | null;
  matchPoints: number | null;
  omwPct: number | null;
  noShows: number | null;
  dropped?: boolean;
}
