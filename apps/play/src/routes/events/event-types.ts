import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";

export type LimitedColor = "W" | "U" | "B" | "R" | "G" | "M" | "C" | "L";
export type CardRarity = "common" | "uncommon" | "rare" | "mythic";

export interface EventCard {
  id: string;
  name: string;
  backName?: string | null;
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
  finish?: string | null;
  setCode?: string | null;
  collectorNumber?: string | null;
  layout?: string | null;
  promoTypes?: readonly string[] | null;
  frameEffects?: readonly string[] | null;
  borderColor?: CardBorderColor | null;
  fullArt?: boolean;
  squareCorners?: boolean;
  serialNumber?: string | null;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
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
