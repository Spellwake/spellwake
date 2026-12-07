/**
 * Offline demo-preview Milestone catalog (`?preview=demo` only).
 * Live League Milestones are 100% server-authoritative in Postgres
 * (`app.milestone_definition`, `app.milestone_step_definition`, and
 * `/v1/league/milestones`).
 */

export type MilestoneIconKey =
  | "ankh"
  | "ban"
  | "bolt"
  | "bolt-lightning"
  | "bomb"
  | "book-skull"
  | "book-sparkles"
  | "box-open"
  | "burst"
  | "cards"
  | "cards-blank"
  | "claw-marks"
  | "crown"
  | "crystal-ball"
  | "cubes"
  | "dice-d20"
  | "dove"
  | "dragon"
  | "droplet"
  | "explosion"
  | "fire"
  | "fire-flame-curved"
  | "flag-checkered"
  | "gear"
  | "gears"
  | "gem"
  | "ghost"
  | "hammer"
  | "hammer-war"
  | "hand-sparkles"
  | "hat-wizard"
  | "heart"
  | "heart-crack"
  | "heart-pulse"
  | "hourglass"
  | "hourglass-half"
  | "layers"
  | "medal"
  | "meteor"
  | "moon"
  | "mountain"
  | "paw"
  | "ring"
  | "scroll"
  | "seedling"
  | "shield"
  | "shield-halved"
  | "skull"
  | "skull-crossbones"
  | "sparkles"
  | "staff"
  | "sun"
  | "sword"
  | "swords"
  | "tombstone"
  | "tornado"
  | "tree"
  | "trees"
  | "trophy"
  | "trophy-star"
  | "wand"
  | "wand-magic-sparkles"
  | "wind";

export interface MilestoneStepSpec {
  readonly id: string;
  readonly objective: string;
  readonly target: number;
  readonly rewardCoins: number;
  readonly icon: MilestoneIconKey;
}

export interface MilestoneDefinition {
  readonly id: string;
  readonly title: string;
  readonly durationDays: number;
  readonly buyInCoins: number;
  readonly icon: MilestoneIconKey;
  readonly artQuery: string;
  readonly steps: readonly MilestoneStepSpec[];
}

export const DEMO_WELCOME_MILESTONE: MilestoneDefinition = {
  id: "welcome",
  title: "Welcome",
  durationDays: 14,
  buyInCoins: 0,
  icon: "trophy-star",
  artQuery: "e:fdn t:angel",
  steps: [
    { id: "w0", objective: "Play your first match", target: 1, rewardCoins: 1000, icon: "swords" },
    { id: "w1", objective: "Play 3 matches", target: 3, rewardCoins: 1500, icon: "cards" },
    { id: "w2", objective: "Play 6 matches", target: 6, rewardCoins: 2000, icon: "fire" },
    { id: "w3", objective: "Play 10 matches", target: 10, rewardCoins: 2500, icon: "sparkles" },
    { id: "w4", objective: "Play 15 matches", target: 15, rewardCoins: 3000, icon: "trophy-star" },
  ],
};

export const DEMO_MILESTONE_OFFERS: readonly MilestoneDefinition[] = [
  {
    id: "alt-win-cons",
    title: "Alternate Win Cons",
    durationDays: 14,
    buyInCoins: 750,
    icon: "crown",
    artQuery: 'o:"you win the game"',
    steps: [
      { id: "aw0", objective: "Mill 30 opponent cards", target: 30, rewardCoins: 250, icon: "tornado" },
      { id: "aw1", objective: "Deck out an opponent", target: 1, rewardCoins: 450, icon: "ghost" },
      { id: "aw2", objective: "Cast 10 enchantments or artifacts", target: 10, rewardCoins: 350, icon: "cubes" },
      { id: "aw3", objective: "Win with zero combat damage", target: 1, rewardCoins: 500, icon: "hand-sparkles" },
      { id: "aw4", objective: "Win with Coalition Victory", target: 1, rewardCoins: 750, icon: "crown" },
      { id: "aw5", objective: "Win with any alt win condition", target: 1, rewardCoins: 900, icon: "trophy-star" },
    ],
  },
  {
    id: "stack-and-tempo",
    title: "Stack & Tempo",
    durationDays: 10,
    buyInCoins: 550,
    icon: "hourglass-half",
    artQuery: "t:instant c:u",
    steps: [
      { id: "u0", objective: "Cast 10 spells on foe's turn", target: 10, rewardCoins: 150, icon: "moon" },
      { id: "u1", objective: "Counter 6 opponent spells", target: 6, rewardCoins: 200, icon: "ban" },
      { id: "u2", objective: "Bounce 5 permanents", target: 5, rewardCoins: 200, icon: "wind" },
      { id: "u3", objective: "Cast 15 Blue spells", target: 15, rewardCoins: 300, icon: "bolt-lightning" },
      { id: "u4", objective: "Draw 12 cards", target: 12, rewardCoins: 300, icon: "cards" },
      { id: "u5", objective: "Cast 10 instant spells", target: 10, rewardCoins: 350, icon: "scroll" },
      { id: "u6", objective: "Win 3 matches", target: 3, rewardCoins: 500, icon: "trophy" },
    ],
  },
  {
    id: "green-mastery",
    title: "Green Mastery",
    durationDays: 14,
    buyInCoins: 600,
    icon: "trees",
    artQuery: "c:g t:creature mv>=6",
    steps: [
      { id: "g0", objective: "Play 15 lands", target: 15, rewardCoins: 150, icon: "seedling" },
      { id: "g1", objective: "Cast 15 Green spells", target: 15, rewardCoins: 200, icon: "paw" },
      { id: "g2", objective: "Cast 3 creatures with power 6+", target: 3, rewardCoins: 200, icon: "claw-marks" },
      { id: "g3", objective: "Deal 20 combat damage", target: 20, rewardCoins: 250, icon: "burst" },
      { id: "g4", objective: "Draw 10 cards", target: 10, rewardCoins: 300, icon: "book-sparkles" },
      { id: "g5", objective: "Destroy 5 enemy artifacts", target: 5, rewardCoins: 300, icon: "hammer-war" },
      { id: "g6", objective: "Win with 10+ lands in play", target: 1, rewardCoins: 400, icon: "tree" },
      { id: "g7", objective: "Win 3 matches", target: 3, rewardCoins: 500, icon: "trophy-star" },
    ],
  },
];

export function totalMilestoneCoins(def: MilestoneDefinition): number {
  return def.steps.reduce((acc, s) => acc + s.rewardCoins, 0);
}
