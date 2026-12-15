/**
 * League Milestone icon & definition types.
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

export function totalMilestoneCoins(def: MilestoneDefinition): number {
  return def.steps.reduce((acc, s) => acc + s.rewardCoins, 0);
}
