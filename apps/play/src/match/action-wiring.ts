import type {
  PlayerObject,
  PlayerSnapshot,
  PlayerTarget,
  PlayerZone,
} from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";

export type PlayableZoneKind =
  | "hand"
  | "exile"
  | "graveyard"
  | "command"
  | "library";

export type EntryManaColor = "white" | "blue" | "black" | "red" | "green";

export type SpecialActionItem =
  | {
      id: string;
      kind: "turn-face-up";
      label: string;
      abilityIndex: number;
    }
  | {
      id: string;
      kind: "cast-face-down";
      label: string;
      appearance: "morph" | "disguise";
    }
  | {
      id: string;
      kind: "foretell";
      label: string;
    }
  | {
      id: string;
      kind: "plot";
      label: string;
    }
  | {
      id: string;
      kind: "suspend";
      label: string;
    }
  | {
      id: string;
      kind: "discard-special-action";
      label: string;
    }
  | {
      id: string;
      kind: "play-land-with-entry-color";
      label: string;
    }
  | {
      id: string;
      kind: "play-land-with-entry-reveal";
      label: string;
    };

export type AbilityActivationMode =
  | { kind: "direct"; action: MatchActionCommand }
  | { kind: "target"; multi?: boolean }
  | { kind: "untargeted-x" }
  | { kind: "cycle-x" }
  | { kind: "loyalty-x" }
  | { kind: "creatures"; label: string }
  | { kind: "cost-objects"; needsTarget: boolean }
  | { kind: "ninjutsu" }
  | { kind: "non-activatable" };

export type ViewerEmblem = NonNullable<
  PlayerSnapshot["players"][number]["emblems"]
>[number];

const GRAVEYARD_CAST_KEYWORDS = new Set(["retrace", "jump-start"]);

const GRAVEYARD_CAST_TEXT_RE =
  /\b(flashback|escape|disturb|retrace|jump-start|aftermath|harmonize|mayhem)\b|cast\b[^.\n]*\bfrom your graveyard/i;

const MORPH_TEXT_RE = /\b(morph|megamorph)\b/i;
const DISGUISE_TEXT_RE = /\bdisguise\b/i;
const FORETELL_TEXT_RE = /\bforetell\b/i;
const PLOT_TEXT_RE = /\bplot\b/i;
const SUSPEND_TEXT_RE = /\bsuspend\s+\d+/i;
const DISCARD_SPECIAL_RE =
  /\b(channel|bloodrush|reinforce|forecast)\b|^discard\s+[^:\n]+:/im;
const LAND_ENTRY_COLOR_RE =
  /as\s+[^.\n]+\s+enters[^.\n]*,\s*choose\s+a\s+color/i;
const LAND_ENTRY_REVEAL_RE =
  /as\s+[^.\n]+\s+enters[^.\n]*,\s*you\s+may\s+reveal\b/i;

const TARGET_LABEL_RE = /\btarget\b/i;
const MULTI_TARGET_LABEL_RE =
  /\b(two|three|four|five|any number of|up to \w+)\s+target\b|\btarget\b[^.]+\band\b[^.]+\btarget\b/i;
const X_COST_RE = /\{X\}|^[+-]?X\s*:/i;
const LOYALTY_X_RE = /^[+-]?X\s*:/i;
const COST_OBJECT_LABEL_RE =
  /\b(sacrifice|exile|tap\s+an?\s+untapped|discard\s+a|return\s+a)\b[^:]*:/i;

/** Look up the zoneType of an object from the current snapshot. */
export function resolveObjectZoneType(
  snapshot: PlayerSnapshot,
  object: PlayerObject,
): PlayerZone["zoneType"] | null {
  return (
    snapshot.zones.find((zone) => zone.handle === object.zone)?.zoneType ?? null
  );
}

/** Format a face-up option cost (generic + colored mana spends) into a compact string. */
export function formatFaceUpCost(
  option: NonNullable<PlayerObject["faceUpOptions"]>[number],
): string {
  const parts: string[] = [];
  if (option.generic !== "0") parts.push(`{${option.generic}}`);
  const code: Record<string, string> = {
    white: "W",
    blue: "U",
    black: "B",
    red: "R",
    green: "G",
    colourless: "C",
  };
  for (const spend of option.required) {
    const count = Number(spend.amount);
    const sym = code[spend.color] ?? spend.color;
    if (Number.isInteger(count) && count > 0 && count <= 8) {
      for (let i = 0; i < count; i += 1) parts.push(`{${sym}}`);
    } else {
      parts.push(`${spend.amount}{${sym}}`);
    }
  }
  return parts.length > 0 ? parts.join("") : "{0}";
}

export function isLandObject(object: PlayerObject): boolean {
  return object.publicProperties?.cardTypes.includes("land") ?? false;
}

/**
 * Determine whether an object in the given zone can be cast or played by the viewer.
 * Covers hand, exile, graveyard, command, and library zones cleanly.
 */
export function isPlayableFromZone(
  object: PlayerObject,
  zoneType: PlayerZone["zoneType"] | null,
  viewerSeatId: string,
  castOfferHandles: ReadonlySet<string>,
  hasServerCastOffers: boolean,
): boolean {
  if (!zoneType) return false;
  if (castOfferHandles.has(object.handle)) return true;

  if (zoneType === "hand") {
    if (object.ownerSeatId !== viewerSeatId) return false;
    if (isLandObject(object)) return true;
    return !hasServerCastOffers;
  }

  if (zoneType === "command") {
    if (object.ownerSeatId !== viewerSeatId) return false;
    if (isLandObject(object)) return true;
    return object.commander !== undefined || !hasServerCastOffers;
  }

  if (zoneType === "exile") {
    if (
      object.mayPlayFromExile === true ||
      object.mayCastFreeFromExile === true
    ) {
      return true;
    }
    if (
      object.ownerSeatId === viewerSeatId &&
      (object.foretoldOnTurn !== undefined ||
        object.plottedOnTurn !== undefined ||
        object.warpedOnTurn !== undefined)
    ) {
      return true;
    }
    return false;
  }

  if (zoneType === "graveyard") {
    if (object.ownerSeatId !== viewerSeatId) return false;
    if (
      object.publicProperties?.keywords.some((kw) =>
        GRAVEYARD_CAST_KEYWORDS.has(kw),
      )
    ) {
      return true;
    }
    if (
      object.identity.kind === "known" &&
      GRAVEYARD_CAST_TEXT_RE.test(object.identity.characteristics.rulesText)
    ) {
      return true;
    }
    return false;
  }

  if (zoneType === "library") {
    return object.mayPlayFromLibrary === true;
  }

  return false;
}

/** Contextual Cast/Play button label for a playable card in any zone. */
export function castPlayLabel(
  object: PlayerObject,
  zoneType: PlayerZone["zoneType"] | null,
): string {
  const land = isLandObject(object);
  switch (zoneType) {
    case "command":
      return land ? "Play from command" : "Cast commander";
    case "exile":
      if (object.mayCastFreeFromExile) return "Cast free from exile";
      if (object.foretoldOnTurn !== undefined) return "Cast foretold";
      if (object.plottedOnTurn !== undefined) return "Cast plotted";
      if (object.warpedOnTurn !== undefined) return "Cast warped";
      return land ? "Play from exile" : "Cast from exile";
    case "graveyard":
      return land ? "Play from graveyard" : "Cast from graveyard";
    case "library":
      return land ? "Play from library" : "Cast from library";
    default:
      return land ? "Play land" : "Cast";
  }
}

/** Detect special actions available on a card in its current zone. */
export function detectSpecialActions(
  object: PlayerObject,
  zoneType: PlayerZone["zoneType"] | null,
  viewerSeatId: string,
): SpecialActionItem[] {
  const items: SpecialActionItem[] = [];
  const rulesText =
    object.identity.kind === "known"
      ? object.identity.characteristics.rulesText
      : "";
  const isOwner = object.ownerSeatId === viewerSeatId;
  const isController =
    (object.controllerSeatId ?? object.ownerSeatId) === viewerSeatId;

  if (
    zoneType === "battlefield" &&
    isController &&
    object.faceUpOptions &&
    object.faceUpOptions.length > 0
  ) {
    for (const opt of object.faceUpOptions) {
      items.push({
        id: `turn-face-up:${opt.ability}`,
        kind: "turn-face-up",
        label: `Turn face up (${formatFaceUpCost(opt)})`,
        abilityIndex: opt.ability,
      });
    }
  }

  if (zoneType === "hand" && isOwner) {
    if (isLandObject(object)) {
      if (LAND_ENTRY_COLOR_RE.test(rulesText)) {
        items.push({
          id: "play-land-with-entry-color",
          kind: "play-land-with-entry-color",
          label: "Play land (choose color)",
        });
      }
      if (LAND_ENTRY_REVEAL_RE.test(rulesText)) {
        items.push({
          id: "play-land-with-entry-reveal",
          kind: "play-land-with-entry-reveal",
          label: "Play land (reveal choice)",
        });
      }
    } else {
      if (DISGUISE_TEXT_RE.test(rulesText)) {
        items.push({
          id: "cast-face-down:disguise",
          kind: "cast-face-down",
          label: "Cast face down (Disguise)",
          appearance: "disguise",
        });
      } else if (MORPH_TEXT_RE.test(rulesText)) {
        items.push({
          id: "cast-face-down:morph",
          kind: "cast-face-down",
          label: "Cast face down (Morph)",
          appearance: "morph",
        });
      }
      if (FORETELL_TEXT_RE.test(rulesText)) {
        items.push({
          id: "foretell",
          kind: "foretell",
          label: "Foretell ({2})",
        });
      }
      if (PLOT_TEXT_RE.test(rulesText)) {
        items.push({
          id: "plot",
          kind: "plot",
          label: "Plot",
        });
      }
      if (SUSPEND_TEXT_RE.test(rulesText)) {
        items.push({
          id: "suspend",
          kind: "suspend",
          label: "Suspend",
        });
      }
      if (DISCARD_SPECIAL_RE.test(rulesText)) {
        items.push({
          id: "discard-special-action",
          kind: "discard-special-action",
          label: "Discard special action",
        });
      }
    }
  }

  return items;
}

/** Classify an ability to decide whether it fires immediately or needs interactive parameters. */
export function classifyAbility(
  object: PlayerObject,
  ability: PlayerObject["abilities"][number],
): AbilityActivationMode {
  switch (ability.kind) {
    case "triggered":
    case "continuous":
      return { kind: "non-activatable" };
    case "mana":
      return {
        kind: "direct",
        action: buildActivateManaAction(object.handle, ability.handle),
      };
    case "cycling":
      if (X_COST_RE.test(ability.label)) {
        return { kind: "cycle-x" };
      }
      return {
        kind: "direct",
        action: buildCycleAction(object.handle, ability.handle),
      };
    case "transmute":
      return {
        kind: "direct",
        action: buildTransmuteAction(object.handle, ability.handle),
      };
    case "ninjutsu":
      return { kind: "ninjutsu" };
    case "crew":
      return { kind: "creatures", label: "Crew" };
    case "saddle":
      return { kind: "creatures", label: "Saddle" };
    case "station":
      return { kind: "creatures", label: "Station" };
    case "tap-chosen-permanent":
      return {
        kind: "cost-objects",
        needsTarget: TARGET_LABEL_RE.test(ability.label),
      };
    case "activated-untargeted":
      if (X_COST_RE.test(ability.label)) {
        return { kind: "untargeted-x" };
      }
      return {
        kind: "direct",
        action: buildActivateUntargetedAbilityAction(
          object.handle,
          ability.handle,
        ),
      };
    case "activated": {
      const label = ability.label;
      const isPlaneswalker =
        object.publicProperties?.cardTypes.includes("planeswalker") ?? false;
      const hasTarget = TARGET_LABEL_RE.test(label);
      const hasX = X_COST_RE.test(label);

      if (isPlaneswalker && LOYALTY_X_RE.test(label) && hasTarget) {
        return { kind: "loyalty-x" };
      }
      if (COST_OBJECT_LABEL_RE.test(label)) {
        return { kind: "cost-objects", needsTarget: hasTarget };
      }
      if (hasTarget) {
        return {
          kind: "target",
          multi: MULTI_TARGET_LABEL_RE.test(label),
        };
      }
      if (hasX) {
        return { kind: "untargeted-x" };
      }
      return {
        kind: "direct",
        action: buildActivateUntargetedAbilityAction(
          object.handle,
          ability.handle,
        ),
      };
    }
  }
}

/** True when an ability can be activated by the player (filters out triggered/continuous). */
export function isActivatableAbility(
  ability: PlayerObject["abilities"][number],
): boolean {
  return ability.kind !== "triggered" && ability.kind !== "continuous";
}

/** True when an emblem has an activated ability the player can trigger. */
export function isActivatableEmblem(emblem: ViewerEmblem): boolean {
  return emblem.kind === "sacrifice-creature-gain-life-draw";
}

/** Human-readable short label for an emblem in the HUD. */
export function emblemLabel(emblem: ViewerEmblem): string {
  switch (emblem.kind) {
    case "sacrifice-creature-gain-life-draw":
      return "Emblem: Sacrifice creature";
    case "prevent-all-but-one":
      return "Emblem: Prevent all but 1";
    case "loyalty-any-turn":
      return "Emblem: Loyalty any turn";
    case "return-fallen-artifacts":
      return "Emblem: Return artifacts";
    case "unlimited-hand-with-graveyard-return":
      return "Emblem: No max hand size";
    case "upkeep-damage":
      return `Emblem: Upkeep ${emblem.amount} dmg`;
    case "spellcast-damage":
      return `Emblem: Spell ${emblem.amount} dmg`;
    case "controlled-creature-bonus":
      return `Emblem: +${emblem.power}/+${emblem.toughness}`;
    case "authored":
      return emblem.label;
  }
}

/** Normalize a non-negative integer count for `chosenX` (`rulesCountSchema`). */
export function normalizeRulesCount(value: number | string): string {
  const numeric = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(numeric) || numeric < 0) return "0";
  return String(Math.floor(numeric));
}

/* Pure PlayerAction builders matching packages/application-contracts/src/player-actions.ts */

export function buildPlayLandAction(source: string): MatchActionCommand {
  return { kind: "play-land", source };
}

export function buildPlayLandWithEntryColorAction(
  source: string,
  color: EntryManaColor,
): MatchActionCommand {
  return { kind: "play-land-with-entry-color", source, color };
}

export function buildPlayLandWithEntryRevealAction(
  source: string,
  reveal: string | null,
): MatchActionCommand {
  return { kind: "play-land-with-entry-reveal", source, reveal };
}

export function buildCastUntargetedAction(source: string): MatchActionCommand {
  return { kind: "cast-untargeted", source, payment: null };
}

export function buildCastTargetedAction(
  source: string,
  target: PlayerTarget,
): MatchActionCommand {
  return { kind: "cast-targeted", source, target, payment: null };
}

export function buildCastFaceDownAction(
  source: string,
  appearance: "morph" | "disguise",
): MatchActionCommand {
  return { kind: "cast-face-down", source, appearance, payment: null };
}

export function buildTurnFaceUpAction(
  source: string,
  ability: number,
): MatchActionCommand {
  return { kind: "turn-face-up", source, ability, payment: null };
}

export function buildForetellAction(source: string): MatchActionCommand {
  return { kind: "foretell", source, payment: null };
}

export function buildPlotAction(source: string): MatchActionCommand {
  return { kind: "plot", source, payment: null };
}

export function buildSuspendAction(source: string): MatchActionCommand {
  return { kind: "suspend", source, payment: null };
}

export function buildDiscardSpecialAction(source: string): MatchActionCommand {
  return { kind: "discard-special-action", source };
}

export function buildActivateManaAction(
  source: string,
  ability: string,
): MatchActionCommand {
  return { kind: "activate-mana", source, ability };
}

export function buildCycleAction(
  source: string,
  ability: string,
  chosenX?: number,
): MatchActionCommand {
  if (chosenX !== undefined) {
    return {
      kind: "cycle",
      source,
      ability,
      chosenX: normalizeRulesCount(chosenX),
      payment: null,
    };
  }
  return { kind: "cycle", source, ability, payment: null };
}

export function buildTransmuteAction(
  source: string,
  ability: string,
): MatchActionCommand {
  return { kind: "transmute", source, ability, payment: null };
}

export function buildNinjutsuAction(
  source: string,
  ability: string,
  attacker: string,
): MatchActionCommand {
  return { kind: "ninjutsu", source, ability, attacker, payment: null };
}

export function buildActivateUntargetedAbilityAction(
  source: string,
  ability: string,
): MatchActionCommand {
  return { kind: "activate-untargeted-ability", source, ability, payment: null };
}

export function buildActivateTargetedAbilityAction(
  source: string,
  ability: string,
  target: PlayerTarget,
): MatchActionCommand {
  return { kind: "activate-ability", source, ability, target, payment: null };
}

export function buildActivatePermanentTargetsAction(
  source: string,
  ability: string,
  targets: readonly PlayerTarget[],
): MatchActionCommand {
  return {
    kind: "activate-permanent-targets",
    source,
    ability,
    targets: [...targets],
    payment: null,
  };
}

export function buildActivateUntargetedXAction(
  source: string,
  ability: string,
  chosenX: number | string,
): MatchActionCommand {
  return {
    kind: "activate-untargeted-x",
    source,
    ability,
    chosenX: normalizeRulesCount(chosenX),
    payment: null,
  };
}

export function buildActivateLoyaltyXAction(
  source: string,
  ability: string,
  target: PlayerTarget,
  chosenX: number | string,
): MatchActionCommand {
  return {
    kind: "activate-loyalty-x",
    source,
    ability,
    target,
    chosenX: normalizeRulesCount(chosenX),
    payment: null,
  };
}

export function buildActivateWithCreaturesAction(
  source: string,
  ability: string,
  creatures: readonly string[],
): MatchActionCommand {
  return {
    kind: "activate-with-creatures",
    source,
    ability,
    creatures: [...new Set(creatures)],
  };
}

export function buildActivateWithCostObjectsAction(
  source: string,
  ability: string,
  objects: readonly string[],
  target: PlayerTarget | null = null,
): MatchActionCommand {
  return {
    kind: "activate-with-cost-objects",
    source,
    ability,
    target,
    objects: [...new Set(objects)],
    payment: null,
  };
}

export function buildActivateEmblemAction(
  emblemIndex: number,
  creature: string,
): MatchActionCommand {
  return {
    kind: "activate-emblem",
    emblemIndex,
    creature,
    payment: null,
  };
}
