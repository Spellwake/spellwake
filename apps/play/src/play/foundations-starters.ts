import type {
  FoundationsHalfColor,
  OnboardingReferralSource,
} from "@spellwake/application-contracts";

export type FoundationsHalfInfo = {
  readonly color: FoundationsHalfColor;
  readonly keyHint: "1" | "2" | "3" | "4" | "5";
  readonly label: string;
  readonly manaSymbol: "W" | "U" | "B" | "R" | "G";
  readonly archetype: string;
  readonly basicLand: string;
  readonly signatureCards: readonly [string, string, string];
  readonly accentRgb: string;
};

/**
 * Five monocolor 30-card Foundations (FDN) Welcome Half-Decks.
 * Matches `services/application/src/onboarding.rs` and the SQL claim RPC.
 * Choosing any 2 creates a 60-card Standard-legal Collection Play deck
 * (34 non-land FDN cards + 26 unlimited basic lands).
 */
export const FOUNDATIONS_HALVES: readonly FoundationsHalfInfo[] = [
  {
    color: "white",
    keyHint: "1",
    label: "White",
    manaSymbol: "W",
    archetype: "Lifegain & Angels",
    basicLand: "Plains",
    signatureCards: ["Serra Angel", "Ajani's Pridemate", "Valkyrie's Call"],
    accentRgb: "242, 230, 198",
  },
  {
    color: "blue",
    keyHint: "2",
    label: "Blue",
    manaSymbol: "U",
    archetype: "Skies & Tempo",
    basicLand: "Island",
    signatureCards: ["Icewind Elemental", "Brineborn Cutthroat", "Sphinx of Forgotten Lore"],
    accentRgb: "116, 184, 240",
  },
  {
    color: "black",
    keyHint: "3",
    label: "Black",
    manaSymbol: "B",
    archetype: "Drain & Removal",
    basicLand: "Swamp",
    signatureCards: ["Vampire Nighthawk", "Hero's Downfall", "Bloodthirsty Conqueror"],
    accentRgb: "178, 138, 214",
  },
  {
    color: "red",
    keyHint: "4",
    label: "Red",
    manaSymbol: "R",
    archetype: "Burn & Dragons",
    basicLand: "Mountain",
    signatureCards: ["Burst Lightning", "Shivan Dragon", "Drakuseth, Maw of Flames"],
    accentRgb: "238, 124, 96",
  },
  {
    color: "green",
    keyHint: "5",
    label: "Green",
    manaSymbol: "G",
    archetype: "Ramp & Beasts",
    basicLand: "Forest",
    signatureCards: ["Llanowar Elves", "Garruk's Uprising", "Ghalta, Primal Hunger"],
    accentRgb: "112, 198, 136",
  },
] as const;

export type ReferralOption = {
  readonly id: OnboardingReferralSource;
  readonly keyHint: "1" | "2" | "3" | "4" | "5" | "6" | "7";
  readonly label: string;
};

export const REFERRAL_OPTIONS: readonly ReferralOption[] = [
  { id: "friend", keyHint: "1", label: "Friend or playgroup" },
  { id: "reddit", keyHint: "2", label: "Reddit" },
  { id: "youtube", keyHint: "3", label: "YouTube" },
  { id: "discord", keyHint: "4", label: "Discord" },
  { id: "twitch", keyHint: "5", label: "Twitch or stream" },
  { id: "search", keyHint: "6", label: "Web search" },
  { id: "other", keyHint: "7", label: "Other" },
] as const;
