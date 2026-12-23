import type {
  PlayerDecision,
  PlayerObject,
  PlayerSnapshot,
  PlayerTarget,
  PlayerZone,
} from "@spellwake/application-contracts";
import type { MatchActionCommand } from "./match-sources";

/** Name only a confirmed responder. The active player may not have priority. */
export function priorityWaitLabel(
  snapshot: Pick<PlayerSnapshot, "turn" | "decisions" | "viewerSeatId">,
  seatNames: ReadonlyMap<string, string>,
): string | null {
  if (!snapshot.turn) return null;
  const seats = snapshot.decisions.length
    ? [...new Set(snapshot.decisions.flatMap((d) => d.respondingSeatIds))]
    : snapshot.turn.prioritySeatIds;
  if (seats.includes(snapshot.viewerSeatId)) return null;
  const name = seats.length === 1 && seats[0] && seatNames.get(seats[0])?.trim();
  if (name) return `Waiting for ${name}…`;
  return seats.length > 1 ? "Waiting for players…" : "Waiting for play…";
}

export type PlayableZoneKind =
  | "hand"
  | "exile"
  | "graveyard"
  | "command"
  | "library";

export type EntryManaColor = "white" | "blue" | "black" | "red" | "green";

export type SpecialActionItem =
  | { id: string; kind: "offered"; label: string; action: MatchActionCommand }
  | { id: string; kind: "land-face"; label: string }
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

const GRAVEYARD_CAST_KEYWORDS = new Set(["retrace", "jump-start", "escape"]);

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
  option: Pick<NonNullable<PlayerObject["faceUpOptions"]>[number], "generic" | "required">,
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
    return (
      object.publicProperties?.keywords.some((kw) =>
        GRAVEYARD_CAST_KEYWORDS.has(kw),
      ) ?? false
    );
  }

  if (zoneType === "library") {
    return object.mayPlayFromLibrary === true;
  }

  return false;
}

/** An ongoing zone permission can keep a card in the fan across priority
 * windows. Only a current offer enables the blue outline and a drop. */
export function canPlayNow(
  object: PlayerObject,
  snapshot: PlayerSnapshot,
  spells: ReadonlySet<string>,
): boolean {
  if (spells.has(object.handle)) return true;
  if (snapshot.landPlayOffers !== undefined)
    return snapshot.landPlayOffers.includes(object.handle);
  // Older match services lack the land probe. Only offer ordinary land
  // timing here. The authoritative service still validates the action.
  const turn = snapshot.turn;
  return (
    !!turn &&
    turn.activeSeatIds.includes(snapshot.viewerSeatId) &&
    (turn.phase === "precombat-main" || turn.phase === "postcombat-main") &&
    snapshot.stack.length === 0 &&
    isLandObject(object) &&
    isPlayableFromZone(
      object,
      resolveObjectZoneType(snapshot, object),
      snapshot.viewerSeatId,
      spells,
      true,
    )
  );
}

/** Contextual Cast/Play button label for a playable card in any zone. */
export function castPlayLabel(
  object: PlayerObject,
  zoneType: PlayerZone["zoneType"] | null,
  options?: NonNullable<PlayerSnapshot["castOffers"]>[number]["costOptions"],
): string {
  if (zoneType === "battlefield" && options?.[0]?.face === "prepare") return "Cast prepared spell";
  if (zoneType === "hand" && object.identity.kind === "known" && options?.length === 1) {
    const route = options[0]!;
    const face = route.adventure ? object.adventureFace :
      route.face === "split-left" ? object.splitFaces?.[0] :
      route.face === "split-right" ? object.splitFaces?.[1] : undefined;
    if (face && !route.useAlternative && !route.resources?.length) return "Cast " + face.name;
  }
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

export function offeredSpecialActionLabel(
  action: Extract<NonNullable<PlayerSnapshot["actionOffers"]>[number]["action"], {
    kind: "cast-face-down" | "turn-face-up" | "foretell" | "plot" | "suspend" | "discard-special-action";
  }>,
  source?: PlayerObject,
  objects?: ReadonlyMap<string, PlayerObject>,
): string {
  switch (action.kind) {
    case "cast-face-down":
      return action.appearance === "morph" ? "Morph {3}" : "Disguise {3}";
    case "turn-face-up": {
      const cost = source?.faceUpOptions?.find(option => option.ability === action.ability);
      if (action.selectedObjects?.length) {
        const base = cost && formatFaceUpCost(cost);
        const names = action.selectedObjects.map(handle => {
          const card = objects?.get(handle);
          return card?.identity.kind === "known" ? card.identity.characteristics.name : "card";
        });
        return "Turn face up" + (base && base !== "{0}" ? " " + base : "") + " · Reveal " + names.join(", ");
      }
      if (!cost) return "Turn face up";
      const base = formatFaceUpCost(cost);
      if (!cost.xCount) return "Turn face up " + base;
      return "Turn face up " + "{X}".repeat(cost.xCount) + (base === "{0}" ? "" : base);
    }
    case "foretell": return "Foretell {2}";
    case "plot": return "Plot";
    case "suspend": return "Suspend";
    case "discard-special-action": return "Discard";
  }
}

/** Fallback face-up actions only for snapshots predating actionOffers; never parse rulesText. */
export function detectSpecialActions(
  object: PlayerObject,
  zoneType: PlayerZone["zoneType"] | null,
  viewerSeatId: string,
  snapshot?: Pick<PlayerSnapshot, "actionOffers" | "landPlayOffers">,
): SpecialActionItem[] {
  const items: SpecialActionItem[] = [];
  const legacy = snapshot?.actionOffers === undefined;
  const isController =
    (object.controllerSeatId ?? object.ownerSeatId) === viewerSeatId;

  if (
    legacy &&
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

  return items;
}

/** Classify an ability to decide whether it fires immediately or needs interactive parameters. */
export function classifyAbility(
  object: PlayerObject,
  ability: PlayerObject["abilities"][number],
): AbilityActivationMode {
  if (ability.canActivate === false || ability.exhausted) return { kind: "non-activatable" };
  if (ability.activation?.targetPlans?.length ||
      (!ability.objectCostSteps && ability.activation?.slots?.length))
    return { kind: "target", multi: true };
  const choices = ability.activation?.xChoices;
  if (choices?.length) {
    if (ability.kind === "cycling") return { kind: "cycle-x" };
    if (ability.kind === "activated" || ability.kind === "activated-untargeted") {
      return choices.some(choice => choice.targets?.length)
        ? { kind: "loyalty-x" } : { kind: "untargeted-x" };
    }
  }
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
      if (ability.input?.chosenX) {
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
        needsTarget: ability.input?.needsTarget ?? false,
      };
    case "activated-untargeted":
      if (ability.input?.selectedCost) return { kind: "cost-objects", needsTarget: false };
      if (ability.input?.chosenX || ability.input?.loyaltyX) {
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
      const input = ability.input;
      if (input?.loyaltyX && input.needsTarget) return { kind: "loyalty-x" };
      if (input?.selectedCost) return { kind: "cost-objects", needsTarget: input.needsTarget };
      return { kind: "target", multi: input?.multipleTargets ?? false };
    }
  }
}

/**
 * The snapshot includes printed abilities even in hand. Filter impossible
 * sources before offering them. Only the service can verify costs and timing.
 */
export function inspectionAbilities(
  object: PlayerObject,
  zone: PlayerZone["zoneType"] | null,
  viewerSeatId: string,
): PlayerObject["abilities"] {
  if (!zone) return [];
  const controlled = (object.controllerSeatId ?? object.ownerSeatId) === viewerSeatId;
  // A legacy priority probe supplied payment offers for ordinary activations
  // but omitted the explicit availability flag. A printed sibling without
  // an offer is not a second action. Bounded combination searches stay manual.
  const priced = object.abilities.some(ability => ability.activation);
  return object.abilities.filter((ability) => {
    const { kind, exhausted, input } = ability;
    if (ability.canActivate === false || exhausted || kind === "triggered" || kind === "continuous") return false;
    // Some permanents explicitly allow any player or only opponents to act.
    // The viewer-specific positive probe is required for those exceptions.
    const castMana = kind === "mana" && Boolean(ability.castMana?.length);
    if (!controlled && (zone !== "battlefield" || (ability.canActivate !== true && !castMana) ||
        (kind !== "mana" && kind !== "activated" && kind !== "activated-untargeted"))) return false;
    if (priced && input && !input.multipleTargets && !input.selectedCost &&
        (kind === "activated" || kind === "activated-untargeted") &&
        !isOfferedAbility(ability)) return false;
    if (zone === "battlefield" && object.tapped && requiresSourceTap(ability)) return false;
    if (input) return !input.zones.length || input.zones.includes(zone);
    // Archived snapshots predate the native input description.
    if (kind === "cycling" || kind === "transmute" || kind === "ninjutsu") return zone === "hand";
    return zone === "battlefield";
  });
}

type Ability = PlayerObject["abilities"][number];

/** Older snapshots can only certify actions with a payment offer or fixed production. */
export function isOfferedAbility(ability: Ability): boolean {
  return ability.canActivate ?? Boolean(ability.activation || ability.manaColor);
}

export function requiresSourceTap(ability: Ability): boolean {
  return ability.input?.tapsSource ?? false;
}

type SearchOffer = NonNullable<Extract<PlayerDecision["domain"], {kind: "library-search"}>["castOffers"]>[number];
export function searchCastAction(offer: SearchOffer) {
  return offer.payment === null ? {
    kind: "cast-with-resources" as const, source: offer.source, target: null, payment: null,
    resources: [], intent: { openManaWindow: true },
  } : { kind: "cast-untargeted" as const, source: offer.source, payment: offer.payment };
}

export function decisionPayer(snapshot: Pick<PlayerSnapshot, "players" | "viewerSeatId">, decision?: PlayerDecision | null) {
  const id = decision?.domain.kind === "payment" ? decision.domain.payerSeatId : undefined;
  return snapshot.players.find(p => p.seatId === (id ?? snapshot.viewerSeatId));
}

const MANA_DURING_DECISION_KINDS = new Set<PlayerDecision["domain"]["kind"]>([
  "payment",
  "attack-cost",
]);

/** True when the engine permits activating mana abilities while answering this decision. */
export function canActivateManaDuringDecision(
  decision: PlayerDecision | null,
): boolean {
  return decision !== null && MANA_DURING_DECISION_KINDS.has(decision.domain.kind);
}

/** Battlefield mana abilities available to the viewer, including explicit grants. */
export function manaAbilitiesOnPermanent(
  object: PlayerObject,
  snapshot: PlayerSnapshot,
): PlayerObject["abilities"] {
  if (
    resolveObjectZoneType(snapshot, object) !== "battlefield" ||
    object.faceUpOptions?.length ||
    object.identity.kind !== "known"
  ) {
    return [];
  }
  return inspectionAbilities(object, "battlefield", snapshot.viewerSeatId).filter(
    (ability) => ability.kind === "mana",
  );
}

export interface DecisionManaSource {
  offer?: Extract<SpecialActionItem, { kind: "offered" }>;
  castMana?: PlayerObject["abilities"][number]["castMana"];
  source: string;
  ability: string;
  name: string;
  label: string;
}

/** An explicit mana price always uses its offered command. Keep the same
 * object reference for the shared inspection and pending-decision picker. */
export function offeredManaSources(
  offers: NonNullable<PlayerSnapshot["actionOffers"]>,
  objects: ReadonlyMap<string, PlayerObject>,
  seatNames: ReadonlyMap<string, string>,
): DecisionManaSource[] {
  const result: DecisionManaSource[] = [];
  for (const [index, { action }] of offers.entries()) {
    if (action.kind !== "activate-mana-with-cost-objects" &&
        action.kind !== "activate-mana-for-player" &&
        action.kind !== "activate-hybrid-mana" &&
        action.kind !== "activate-mana-with-payment" &&
        action.kind !== "activate-mana-with-bundle") continue;
    const object = objects.get(action.source);
    const ability = object?.abilities.find(ab => ab.handle === action.ability);
    if (!object || !ability) continue;
    const name = object.identity.kind === "known" ? object.identity.characteristics.name : "Mana source";
    let label: string;
    if (action.kind === "activate-mana-for-player") {
      label = "Give mana to " + (seatNames.get(action.recipientSeatId) ?? "player");
    } else if (action.kind === "activate-mana-with-cost-objects") {
      label = ability.oracleText || ability.label || "Add mana";
    } else {
      const pay = offers[index]?.manaInputs ? "Choose payment" : "payment" in action
        ? "Pay " + formatFaceUpCost({ generic: "0", required: action.payment.spend }) : "";
      const range = offers[index]?.manaBundle;
      const add = offers[index]?.quoteManaOutput ? "Choose output" : range ? (range.minimum === range.maximum
        ? "Allocate " + range.maximum + " mana" : "Choose mana amount")
        : "bundle" in action
        ? "Add " + formatFaceUpCost({ generic: "0", required: action.bundle.spend })
        : ability.oracleText?.split(": ").at(-1);
      label = [pay, add].filter(Boolean).join(" → ") || ability.label || "Add mana";
    }
    result.push({
      source: action.source, ability: action.ability, name, label: name + " · " + label,
      offer: { id: "offered-" + index, kind: "offered", label, action },
    });
  }
  return result;
}

/** Untapped/usable battlefield mana abilities the viewer can tap during a payment decision. */
export function availableBattlefieldManaSources(
  snapshot: PlayerSnapshot,
): DecisionManaSource[] {
  const out: DecisionManaSource[] = [];
  for (const object of snapshot.visibleObjects) {
    if (object.identity.kind !== "known") continue;
    const abilities = manaAbilitiesOnPermanent(object, snapshot);
    if (abilities.length === 0) continue;
    const name = object.identity.characteristics.name;
    for (const ability of abilities) {
      if (object.tapped && !ability.input) continue;
      const text = ability.label.trim();
      const label =
        abilities.length > 1 && text.length > 0
          ? `${name} (${text})`
          : `Tap ${name}`;
      out.push({
        source: object.handle,
        ability: ability.handle,
        castMana: ability.castMana,
        name,
        label,
      });
    }
  }
  return out;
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

/** A ninjutsu return is an unblocked attacker, including a tapped one. */
export function activationCreatures(snapshot: PlayerSnapshot, source: string, ninjutsu: boolean, ability?: Ability) {
  const field = snapshot.zones.find(zone => zone.zoneType === "battlefield");
  if (!ninjutsu && ability?.powerCost) {
    const eligible = new Set(ability.powerCost.contributors.map(row => row.source));
    return snapshot.visibleObjects.filter(card => field && card.zone === field.handle && eligible.has(card.handle));
  }
  const combat = snapshot.combat;
  const attacking = new Set(combat?.attackers?.map(entry => entry.attacker));
  const blocked = new Set(combat?.blockers?.flatMap(entry => entry.attackers));
  return snapshot.visibleObjects.filter(card =>
    field && card.zone === field.handle && card.handle !== source &&
    (card.controllerSeatId ?? card.ownerSeatId) === snapshot.viewerSeatId &&
    card.publicProperties?.cardTypes.includes("creature") &&
    (ninjutsu ? attacking.has(card.handle) && !blocked.has(card.handle) : !card.tapped));
}

/** Default to tapping when the same selection also allows a counter payment. */
export function powerPayment(ability: Ability, picks: readonly string[], useCounter = false) {
  const cost = ability.powerCost;
  if (!cost) return null;
  const sources = new Map(cost.contributors.map(row => [row.source, row]));
  const selected = picks.map(handle => sources.get(handle));
  const total = selected.reduce((n, row) => n + BigInt(row?.power ?? 0), 0n);
  const normal = selected.every(row => row?.power != null) &&
    (ability.kind === "station" ? picks.length === 1 : total >= BigInt(cost.minimum));
  const counter = picks.length === 1 ? selected[0]?.alternative : null;
  const alternative = !normal || useCounter ? counter : null;
  return {
    total: total.toString(),
    minimum: cost.minimum,
    choice: normal ? counter : null,
    alternative,
    ready: ability.canActivate === true && new Set(picks).size === picks.length &&
      ((normal && !useCounter) || !!alternative),
  };
}

export function toggleContributor(ability: Ability, picks: readonly string[], handle: string) {
  if (picks.includes(handle)) return picks.filter(h => h !== handle);
  const solo = (source: string) => ability.powerCost?.contributors.some(row =>
    row.source === source && row.power === null);
  return ability.kind === "station" || ability.kind === "ninjutsu" || solo(handle) || picks.some(solo)
    ? [handle] : [...picks, handle];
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
  slotTargets?: PlayerTarget[][],
): MatchActionCommand {
  return {
    kind: "activate-permanent-targets",
    ...(slotTargets && { slotTargets }),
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
  useCounter = false,
): MatchActionCommand {
  return {
    kind: "activate-with-creatures",
    ...(useCounter ? { useCounter: true as const } : {}),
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

/** Only return full commands that passed the server's cost and creature checks. */
export function emblemActions(snapshot: Pick<PlayerSnapshot, "actionOffers">, index: number) {
  return (snapshot.actionOffers ?? []).flatMap(({ action }) =>
    action.kind === "activate-emblem" && action.emblemIndex === index && action.payment ? [action] : []);
}

/** The engine binds X to the paid excess divided by the number of printed X
 * symbols. Preserve its exact offer, including the tap plan and any gaps. */
export function faceUpSteps(snapshot: Pick<PlayerSnapshot, "actionOffers">,
  source: PlayerObject, ability: number) {
  const base = source.faceUpOptions?.find(o => o.ability === ability);
  if (!base?.xCount) return [];
  const count = BigInt(base.xCount);
  const sum = (rows: readonly {amount: string}[]) =>
    rows.reduce((total, row) => total + BigInt(row.amount), 0n);
  const fixed = BigInt(base.generic) + sum(base.required);
  return (snapshot.actionOffers ?? []).flatMap(({action}) => {
    if (action.kind !== "turn-face-up" || action.source !== source.handle ||
        action.ability !== ability || action.selectedObjects?.length) return [];
    const extra = sum(action.payment?.spend ?? []) - fixed;
    if (extra < 0n || extra % count !== 0n || extra > Number.MAX_SAFE_INTEGER) return [];
    const cost = formatFaceUpCost({ generic: String(BigInt(base.generic) + extra), required: base.required });
    return [{x: Number(extra / count), action, cost}];
  }).sort((a, b) => a.x - b.x);
}
