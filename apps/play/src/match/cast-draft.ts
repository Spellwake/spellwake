import { type DivisionAmount, divisionAmount, divisionAmountSchema } from "@spellwake/application-contracts";
import { setDivisionShare } from "./target-list";
import { indispensable } from "./object-cost";
import {
  playerTargetKey,
  type PlayerCastResource,
  type PlayerCastOffer,
  type PlayerCastCostOption,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { activationTargets, independentGroup, requiredTargetProgress, undoActivationTarget } from "./activation-targets";
import type { MatchActionCommand } from "./match-sources";

/**
 * Casting a spell from hand, as approved (BC-01 to BC-09, MC-01 to MC-06,
 * MM-00 to MM-07, MT-00 to MT-06, the mixed spell and permanent sequence, and
 * DC-00 to DC-11): an offered card is started, a modal spell waits for its
 * modes, each thing it targets is chosen in printed order, a divided amount
 * is shared out, and a cost the game pauses for waits for payment.
 * Everything that decides what may be done comes from the game's offers;
 * nothing here reads a card's text or counts mana. Pure, so every step can
 * be tested.
 */

/** A card, a player, or a spell on the stack. */
export type CastTarget = PlayerTarget;
export const castTargetKey = playerTargetKey;

/** One printed mode of a modal spell, as the game offers it. */
export interface CastModeOffer {
  allowRepeat?: boolean | undefined;
  /** The game's zero-based number for this mode, in printed order. */
  mode: number;
  /** The mode's own words for its choice button. */
  label: string;
  /** What this mode may target, or null for a mode with no target. */
  targets: readonly CastTarget[] | null;
  /** What its target is called when asked for, such as Choose a permanent. */
  ask?: string;
  /** Why the mode cannot be chosen now, such as No legal targets. */
  unavailableReason?: string;
}

/** One printed instruction that takes a target, of a spell with several. */
export interface CastSlotOffer {
  minimum?: number | undefined;
  maximum?: number | undefined;
  group?: number | undefined;
  requireEachOf?: readonly (readonly CastTarget[])[] | undefined;
  division?: {
    total: DivisionAmount;
    maximum: number;
    requireOneOf?: readonly CastTarget[] | undefined;
  } | undefined;
  tuples?: readonly (readonly CastTarget[])[] | undefined;
  secondTargetMasks?: readonly (readonly number[])[] | undefined;
  thirdTargetMasks?: readonly number[] | undefined;
  distinctSlots?: boolean | undefined;
  /** What is asked for, such as Choose a creature. */
  ask: string;
  /** What this instruction may target. A later one may repeat an earlier choice. */
  targets: readonly CastTarget[];
}

/** An amount shared out among the spell's targets as it is cast. */
export interface CastDivision {
  /** What is asked for, such as Divide 3 damage. */
  ask: string;
  total: DivisionAmount;
  /** The least each chosen target must receive. */
  minimum: number;
  /** The most targets that may be chosen. */
  most: number;
  /** What may be chosen, in the game's own order. */
  targets: readonly CastTarget[];
}

/** One optional kicker / multikicker cast variant offered by the server. */
interface KickerSelection {
  index: number;
  secondIndex?: number | undefined;
  times: number;
}
export interface CastKickerOffer extends KickerSelection {
  hybridChoices?: PlayerCastCostOption["hybridChoices"];
  label: string;
  cost: string;
  targets: readonly CastTarget[] | null;
  paySources: readonly string[];
}

/** One affordable X value for an X-cost spell offered by the server. */
export interface CastXOffer extends Pick<PlayerCastCostOption, "payment" | "taps"> {
  slots?: readonly CastSlotOffer[];
  targetQuery?: number | undefined;
  targetPlans?: PlayerCastOffer["targetPlans"];
  useSlotTargets?: boolean;
  hybridChoices?: PlayerCastCostOption["hybridChoices"];
  x: number;
  cost: string;
  targets: readonly CastTarget[] | null;
  paySources: readonly string[];
}

/** One verified additional-cost / resource-payment cast variant offered by the server. */
export interface CastCostOption extends Pick<PlayerCastCostOption,
  "modeSlots" | "targetQuery" | "targetPlans" | "intent" | "x" | "additional" | "giftRecipientSeatId" | "face" | "adventure" | "useAlternative" | "hybridChoices" | "candidates" | "payment" | "taps"> {
  id: string;
  label: string;
  cost: string;
  resources: readonly PlayerCastResource[];
  targets: readonly CastTarget[] | null;
  slots?: readonly CastSlotOffer[];
  useSlotTargets?: boolean;
  paySources: readonly string[];
}

/** Group verified counter amounts by their other costs. Each change selects
 * another complete price, so a reduction cannot outlive its source. */
export function modifierChoices(options: readonly CastCostOption[], selected?: string) {
  if (!options.some(o => o.intent?.counterSource) ||
    options.some(o => o.resources.length || o.face || o.useAlternative ||
      o.giftRecipientSeatId || o.adventure || o.intent?.assistantSeatId ||
      !(o.id === "normal" || o.id === "normal-x" || o.additional?.length || o.intent?.lifeSource || o.intent?.counterSource))) return;
  const routeKey = (o: CastCostOption) =>
    JSON.stringify([o.additional?.map(a => [a.index, a.times]), o.intent?.lifeSource, ...(o.intent?.extraLifeSources ?? [])]);
  const amount = (o: CastCostOption, handle: string) => o.intent?.counterSource === handle
    ? o.intent.counterMana ?? 0 : o.intent?.extraCounterPayments?.find(([h]) => h === handle)?.[1] ?? 0;
  const routes = options.filter(o => !o.intent?.counterSource);
  if (!routes.length || options.some(o => !routes.some(r => routeKey(r) === routeKey(o)))) return;
  const active = options.find(o => o.id === selected) ?? routes[0]!;
  const prices = options.filter(o => routeKey(o) === routeKey(active));
  const sources = [...new Set(prices.flatMap(o => o.intent?.counterSource
    ? [o.intent.counterSource, ...(o.intent.extraCounterPayments ?? []).map(([h]) => h)] : []))];
  const amounts = sources.map((source, index) => {
    const steps = prices.filter(o => sources.every(h => h === source || amount(o, h) === amount(active, h)))
      .sort((a, b) => amount(a, source) - amount(b, source));
    const at = steps.indexOf(active);
    return { source, label: sources.length === 1 ? "Extra" : "Extra " + (index + 1),
      value: amount(active, source), less: steps[at - 1], more: steps[at + 1] };
  });
  const listFirst = routes.length > 2 || routes.some(r => r.additional?.length || (r.intent?.lifeSource && r.label.length > 12));
  return { active, amounts, routes, listFirst, route: routes.find(o => routeKey(o) === routeKey(active))!,
    changeRoute: (id: string) => {
      const next = routes.find(r => r.id === id);
      if (!next) return;
      return options.find(o => routeKey(o) === routeKey(next) &&
        sources.every(h => amount(o, h) === amount(active, h)) &&
        (!o.intent?.counterSource || sources.includes(o.intent.counterSource))) ?? next;
    } };
}

/** Refer back to choices shown in this picker without repeating their rules text. */
export function quotedModeLabel(options: readonly CastCostOption[], option: CastCostOption) {
  const chosen = option.modeSlots;
  if (!chosen || chosen.length < 2) return option.label;
  const singles = options.flatMap(o => o.modeSlots?.length === 1 ? [o.modeSlots[0]![0]] : []);
  if (!chosen.every(([id]) => singles.includes(id))) return option.label;
  if (chosen.length === singles.length && new Set(chosen.map(([id]) => id)).size === singles.length)
    return chosen.length === 2 ? "Both modes" : "All " + chosen.length + " modes";
  return "Modes " + chosen.map(([id]) => singles.indexOf(id) + 1).join(" + ");
}

export function paymentSegments(options: readonly CastCostOption[] | undefined, hasMorePrices?: boolean) {
  if (hasMorePrices) return;
  if (options?.length && options.length <= 3 && options.some(o => o.intent?.lifeSource) &&
      options.every(o => o.id === "normal" || (o.intent?.lifeSource && o.label.length <= 12 && !o.intent.counterSource && !o.intent.extraLifeSources?.length))) {
    return options.map(o => o.intent?.lifeSource
      ? { ...o, cost: (o.cost && o.cost !== "{0}" ? o.cost + " + " : "") + o.label.replace(/^Pay /, "") }
      : o);
  }
  if (!options?.length || options.length > 3) return;
  if (options.some(o => o.intent || o.additional?.length || !o.hybridChoices?.length || o.face || o.adventure ||
      o.giftRecipientSeatId || o.useAlternative || o.resources.length || o.candidates?.length || !o.cost)) return;
  if (options.length > 1 && (new Set(options.map(o => o.cost)).size !== options.length ||
      options.some(o => !/^(?:(?:\{[WUBRGC0-9]\}){1,3}(?: \+ \d+ life)?|\d+ life)$/.test(o.cost)))) return;
  return options;
}

/** One viewer-authorized cast. The absence of an offer never implies permission. */
export interface CastOffer {
  hasMorePrices?: true | undefined;
  targetQuery?: number | undefined;
  targetPlans?: PlayerCastOffer["targetPlans"];
  hybridChoices?: PlayerCastCostOption["hybridChoices"];
  /** The card that may be cast. */
  source: string;
  /** What it may target, or null for a spell with no target. */
  targets: readonly CastTarget[] | null;
  /**
   * A modal spell's modes. Each mode carries its own targets; `targets` above
   * is then unused.
   */
  modes?: readonly CastModeOffer[];
  /** How many mode choices must be chosen. One when absent. */
  choose?: number;
  /** Optional kicker / multikicker cast variants, when affordable. */
  kickerOptions?: readonly CastKickerOffer[];
  /** Verified affordable X values for an X-cost spell, ordered ascending. */
  xChoices?: readonly CastXOffer[];
  /** Verified additional-cost / resource-backed cast variants (sacrifice, discard, Delve). */
  costOptions?: readonly CastCostOption[];
  /** Verified default cast resources when casting directly without choosing a cost option. */
  resources?: readonly PlayerCastResource[];
  xResources?: readonly PlayerCastResource[];
  /** Several printed instructions, each given its own target in order. */
  slots?: readonly CastSlotOffer[];
  /** When true, `slots` submits `slotTargets`; otherwise `fixedTargets`. */
  useSlotTargets?: boolean;
  /** An amount divided among one or more chosen targets. */
  divide?: CastDivision;
  /** Its cost as printed, such as `{1}{R}`, for the payment prompt. */
  cost: string;
  /**
   * Whether the game completes an ordinary payment itself, or pauses for the
   * player to pay.
   */
  payment: "automatic" | "paused";
  /** While paused: the mana sources an automatic payment would use. */
  paySources: readonly string[];
}

/** One target's part of a divided amount. */
export interface CastShare {
  target: CastTarget;
  amount: DivisionAmount;
}

export interface CastDraft {
  groups?: CastTarget[][];
  fromLots?: Record<string, string>;
  source: string;
  /** Waiting for X, for kicker, for cost option, for modes, for a target, for a division, or for payment. */
  stage: "choose-x" | "kicker" | "cost-option" | "mode" | "target" | "divide" | "payment";
  /** Chosen X value for an X-cost spell, once selected. */
  chosenX?: number;
  /** A bare X row may be repriced independently of subsequent cost options. */
  xQuote?: string;
  /** An X stepper for one face goes back to the amount, not the route picker. */
  xSide?: true;
  /** Server option IDs are positional and may be reused by a later offer. */
  costQuote?: string;
  /** Chosen kicker payment (`null` = unkicked, `{ index, times }` = kicked). */
  kicker?: KickerSelection | null;
  /** Chosen additional-cost / resource option id, once selected. */
  costOptionId?: string;
  /** Identical casting route with disjoint prices determined solely by the picks. */
  targetQuotes?: string;
  selectedResources?: readonly string[];
  /** The chosen modes, in printed order. */
  modes: readonly number[];
  /** The target being chosen now, counted from zero. */
  step: number;
  /**
   * One target for each step, in order. A step gone back to keeps its old
   * choice until another replaces it.
   */
  targets: readonly (CastTarget | null)[];
  /** A divided spell's chosen targets and what each receives. */
  shares: readonly CastShare[];
}

/** One target the spell asks for, in the order it is asked. */
export interface CastTargetStep {
  ask: string;
  targets: readonly CastTarget[];
  /** The mode, or the printed instruction, that this target belongs to. */
  of: { kind: "mode"; mode: number } | { kind: "slot"; slot: number } | null;
}

export type CastStep =
  /** Nothing was offered: the card is not started. */
  | { kind: "ignored" }
  /** The draft now waits for the player. */
  | { kind: "draft"; draft: CastDraft }
  /** Every choice is made: this is sent to the game. */
  | {
      kind: "submit";
      draft: CastDraft;
      action: MatchActionCommand;
      /**
       * A divided spell's amounts. The cast names only its targets; the game
       * then asks how the amount is shared, and this answers it.
       */
      division?: readonly { target: CastTarget; amount: string }[];
    };

const IGNORED: CastStep = { kind: "ignored" };
const ASK = "Choose a target";

export const offerFor = (
  offers: readonly CastOffer[],
  source: string,
): CastOffer | undefined => offers.find((offer) => offer.source === source);

const modeOf = (
  offer: CastOffer,
  mode: number | undefined,
): CastModeOffer | undefined =>
  offer.modes?.find((entry) => entry.mode === mode);

/** How many modes the spell asks for. */
export const modeCount = (offer: CastOffer): number => offer.choose ?? 1;

export function kickerId(selection: KickerSelection) {
  const { index, secondIndex, times } = selection;
  return secondIndex === undefined ? `${index}:${times}` : `${index}+${secondIndex}:${times}`;
}

function chosenKicker(offer: CastOffer, selection: KickerSelection) {
  const id = kickerId(selection);
  return offer.kickerOptions?.find(option => kickerId(option) === id);
}

/** A quantity belongs to one printed kicker. Different costs are alternatives
 * unless the server supplies a verified combined payment. */
export function kickerChoices(offer: CastOffer) {
  const options = offer.kickerOptions ?? [];
  if (!options.some(option => option.secondIndex !== undefined) &&
      new Set(options.map(option => option.index)).size < 2) return null;
  return [
    { id: "normal", label: "Without kicker", cost: offer.cost, selection: null },
    ...options.map(({ index, secondIndex, times, cost, label }) => ({
      id: kickerId({ index, secondIndex, times }),
      label: secondIndex !== undefined ? "Both kickers" : /^Kick(?:ed|er)(?: ×\d+)?$/i.test(label)
        ? `Kicker ${index + 1}${times === 1 ? "" : ` ×${times}`}`
        : label,
      cost,
      selection: { index, secondIndex, times },
    })),
  ];
}

type CastXChoice = CastXOffer | (CastCostOption & { x: number });

const xRoute = (price: CastCostOption) => JSON.stringify([price.face, !!price.adventure]);
/** Keep the chosen route and payment together. Legal targets and available
 * candidates can change independently and are checked against the actual picks. */
export function castCostQuote(price: CastCostOption): string {
  return JSON.stringify([price.face, !!price.adventure, price.x, price.cost, price.payment,
    price.taps, price.paySources, price.intent, price.additional, price.resources,
    price.modeSlots, price.giftRecipientSeatId, !!price.useAlternative, price.hybridChoices]);
}

export function selectCastPrice(draft: CastDraft, price: CastCostOption): CastDraft {
  return { ...draft, costOptionId: price.id, costQuote: castCostQuote(price) };
}

/** An ordinary X offer can have optional prices after X. A single spell side
 * instead supplies one complete price per X, with no implicit normal cast. */
export function castXChoices(offer: CastOffer): readonly CastXChoice[] {
  if (offer.xChoices?.length) return offer.xChoices;
  const rows = offer.costOptions;
  const first = rows?.[0];
  if (!first || !rows || offer.xResources || offer.kickerOptions?.length ||
      offer.resources?.length || offer.hybridChoices?.length ||
      !(first.adventure || first.face) || first.adventure && first.face) return [];
  const route = xRoute(first);
  if (!rows.every((row): row is CastCostOption & { x: number } =>
      row.x !== undefined && xRoute(row) === route &&
      !row.intent && !row.additional?.length && !row.resources.length && !row.candidates?.length &&
      !row.modeSlots?.length && !row.useAlternative && !row.giftRecipientSeatId &&
      !row.hybridChoices?.length && !row.payment?.useGrantedFlashback && !row.payment?.alternativeCostSource) ||
      new Set(rows.map(row => row.x)).size !== rows.length ||
      new Set(rows.map(row => row.id)).size !== rows.length) return [];
  return [...rows].sort((a, b) => a.x - b.x);
}

const xQuote = (price: CastXOffer) => JSON.stringify([
  price.x, price.cost, price.hybridChoices, price.payment, price.taps, price.paySources,
]);

export function selectCastX(draft: CastDraft, choice: CastXChoice): CastDraft {
  const next = { ...draft, chosenX: choice.x };
  return "id" in choice ? { ...selectCastPrice(next, choice), xSide: true } : { ...next, xQuote: xQuote(choice) };
}

/** A refresh can reuse the same price ID and amount for a different face
 * before the UI reconciles an in-flight target or confirmation. */
function matchesCastPrice(offer: CastOffer, draft: CastDraft): boolean {
  if (draft.targetQuotes !== undefined &&
      draft.targetQuotes !== JSON.stringify(targetPrices(offer, draft.chosenX))) return false;
  if (draft.costOptionId !== undefined) {
    const price = selectedCostOption(offer, draft);
    if (!price || draft.costQuote !== castCostQuote(price)) return false;
  }
  if (draft.chosenX === undefined) return draft.stage !== "choose-x" && !draft.xSide;
  const choice = castXChoices(offer).find(row => row.x === draft.chosenX);
  if (!choice) return false;
  return "id" in choice
    ? draft.xSide === true && draft.costOptionId === choice.id
    : !draft.xSide && draft.xQuote === xQuote(choice);
}

export function castOptionsAt(offer: CastOffer, x?: number): readonly CastCostOption[] {
  if (x === undefined) return offer.costOptions ?? [];
  const matched = offer.costOptions?.filter(o => o.x === x) ?? [];
  const row = offer.xChoices?.find(row => row.x === x);
  if ((!matched.length && !offer.hasMorePrices) || !row) return [];
  return [{ ...row, id: "normal-x", label: "Cast normally", resources: [] }, ...matched];
}

/** No price decision exists if every legal completion belongs to exactly
 * one otherwise identical route. Use only proof from the quoted target
 * domains. Overlapping routes, costs with choices and opaque plans stay explicit. */
function targetPrices(offer: CastOffer, x?: number) {
  if (offer.hasMorePrices) return;
  const rows = castOptionsAt(offer, x);
  if (rows.length !== 2 || offer.modes || offer.kickerOptions?.length || offer.divide ||
      rows.some(p => p.resources.length || p.candidates?.length || p.intent || p.additional?.length ||
        p.face || p.adventure || p.modeSlots || p.useAlternative || p.giftRecipientSeatId ||
        p.hybridChoices?.length || p.payment?.useGrantedFlashback || p.payment?.alternativeCostSource ||
        p.targetQuery !== undefined || p.targetPlans?.length || p.slots?.some(s => !!s.division))) return;
  const a = rows[0]!, b = rows[1]!;
  if (a.id === b.id || a.cost === b.cost || a.x !== x || b.x !== x) return;
  if (!a.slots && !b.slots && a.targets?.length && b.targets?.length) {
    const keys = new Set(a.targets.map(castTargetKey));
    if (!b.targets.some(t => keys.has(castTargetKey(t)))) return rows;
  }
  if (independentGroup(a) && independentGroup(b)) {
    const excluded = (row: CastCostOption, other: CastCostOption) => {
      const keys = new Set(other.slots![0]!.targets.map(castTargetKey));
      const first = row.slots![0]!;
      return (first.minimum ?? first.maximum ?? row.slots!.length) > 0 &&
        first.requireEachOf?.some(set => set.every(t => !keys.has(castTargetKey(t))));
    };
    if (excluded(a,b) || excluded(b,a)) return rows;
  }
  if (a.useSlotTargets && b.useSlotTargets && a.slots?.length === b.slots?.length &&
      a.slots?.[0]?.tuples?.length && b.slots?.[0]?.tuples?.length) {
    const key = (tuple: readonly CastTarget[]) => JSON.stringify(tuple.map(castTargetKey));
    const keys = new Set(a.slots[0].tuples.map(key));
    if (!b.slots[0].tuples.some(tuple => keys.has(key(tuple)))) return rows;
  }
  return undefined;
}

function startTargetPrices(offer: CastOffer, draft: CastDraft): CastStep | undefined {
  const prices = targetPrices(offer, draft.chosenX);
  if (!prices) return;
  const next: CastDraft = { ...draft, stage: "target", targetQuotes: JSON.stringify(prices) };
  if (independentGroup(prices[0]!)) return continueGroups(offer, withGroups(next, [[]]));
  return { kind: "draft", draft: { ...next, targets: Array(prices[0]!.slots?.length ?? 1).fill(null) } };
}

const unionTargets = (rows: readonly (readonly CastTarget[])[]) =>
  [...new Map(rows.flat().map(t => [castTargetKey(t), t])).values()];

function pricedGroups(offer: CastOffer, draft: Pick<CastDraft, "chosenX" | "groups">) {
  return castOptionsAt(offer, draft.chosenX).flatMap(price => {
    const progress = independentGroup(price)?.(draft.groups?.[0] ?? []);
    return progress && (progress.ready || progress.targets.length) ? [{price, progress}] : [];
  });
}

function pricedSteps(offer: CastOffer, draft: Pick<CastDraft, "chosenX"> & Partial<Pick<CastDraft, "targets">>) {
  return castOptionsAt(offer, draft.chosenX).flatMap(price => {
    const steps = castSteps(offer, [], { ...draft, costOptionId: price.id });
    return steps.every((step, i) => !draft.targets?.[i] || offered(step.targets, draft.targets[i]!))
      ? [{price, steps}] : [];
  });
}

export function selectedCostOption(
  offer: CastOffer,
  draft?: Pick<CastDraft, "costOptionId" | "chosenX"> | null,
): CastCostOption | undefined {
  if (offer.xResources && draft?.chosenX) {
    const price = offer.xChoices?.find(row => row.x === draft.chosenX);
    if (!price || price.x > offer.xResources.length) return;
    return {
      ...price, id: "x-resources",
      label: `Exile ${price.x} ${price.x === 1 ? "card" : "cards"} from your graveyard`,
      resources: offer.xResources.slice(0, price.x),
      candidates: offer.xResources.map(r => r.source),
    };
  }
  if (!draft?.costOptionId || !offer.costOptions) return undefined;
  if (draft.chosenX !== undefined && !offer.xChoices?.length)
    return offer.costOptions.find(opt => opt.id === draft.costOptionId && opt.x === draft.chosenX);
  return castOptionsAt(offer, draft.chosenX).find((opt) => opt.id === draft.costOptionId);
}

/** A split card's other face must never inherit the first face's division. */
export function castDivision(
  offer: CastOffer | undefined,
  draft?: Pick<CastDraft, "costOptionId" | "chosenX"> | null,
): CastDivision | undefined {
  if (!offer) return undefined;
  const slot = targetRoute(offer, draft ?? undefined).slots?.find(s => s.division);
  return slot?.division
    ? { ask: slot.ask, targets: slot.targets, total: slot.division.total, minimum: 1, most: slot.division.maximum }
    : offer.divide;
}

/** Resolve the active targets for a draft, accounting for chosen cost option, X, or kicker variants. */
function effectiveTargets(
  offer: CastOffer,
  draft?: Pick<CastDraft, "chosenX" | "kicker" | "costOptionId">,
): readonly CastTarget[] | null {
  const costOpt = selectedCostOption(offer, draft);
  if (costOpt) return costOpt.targets;
  if (draft?.chosenX !== undefined && offer.xChoices) {
    const match = offer.xChoices.find((choice) => choice.x === draft.chosenX);
    if (match) return match.targets;
  }
  if (draft?.kicker && offer.kickerOptions) {
    const match = chosenKicker(offer, draft.kicker);
    if (match) return match.targets;
  }
  return offer.targets;
}

/** Resolve the effective cost string and pay sources for the current draft variant. */
export function effectiveCastVariant(
  offer: CastOffer,
  draft: CastDraft | null,
): { cost: string; paySources: readonly string[] } {
  const costOpt = selectedCostOption(offer, draft);
  if (costOpt) return { cost: costOpt.cost, paySources: costOpt.paySources };
  if (draft?.targetQuotes) {
    const groups = draft.groups ? pricedGroups(offer, draft) : undefined;
    const options = groups ?? pricedSteps(offer, draft);
    const price = groups?.find(row => row.progress.ready)?.price
      ?? (options.length === 1 ? options[0]!.price : undefined);
    if (price) return { cost: price.cost, paySources: price.paySources };
    return { cost: "", paySources: [] };
  }
  if (draft?.chosenX !== undefined && offer.xChoices) {
    const match = offer.xChoices.find((choice) => choice.x === draft.chosenX);
    if (match) return { cost: match.cost, paySources: match.paySources };
  }
  if (draft?.kicker && offer.kickerOptions) {
    const match = chosenKicker(offer, draft.kicker);
    if (match) return { cost: match.cost, paySources: match.paySources };
  }
  return { cost: offer.cost, paySources: offer.paySources };
}

function modeOccurrences(offer: CastOffer, modes: readonly number[]) {
  return offer.modes?.flatMap(entry => modes.filter(mode => mode === entry.mode).map(() => entry)) ?? [];
}

export function targetRoute(offer: CastOffer, draft?: Pick<CastDraft, "chosenX" | "costOptionId">) {
  const variant = selectedCostOption(offer, draft);
  if (variant) return variant;
  const price = offer.xChoices?.find(row => row.x === draft?.chosenX);
  if (!price) return offer;
  // Earlier offers share fixed target slots across all X values. A
  // distribution or variable plan belongs exclusively to its own price.
  if (!price.slots && !price.targetPlans && offer.slots && !offer.slots.some(s => s.division))
    return { ...price, slots: offer.slots, useSlotTargets: offer.useSlotTargets };
  return price;
}

/** Both spells and abilities follow only prefixes of complete engine announcements. */
export function castGroupProgress(offer: CastOffer, draft: CastDraft) {
  if (draft.targetQuotes && !draft.costOptionId && draft.groups) {
    const rows = pricedGroups(offer, draft);
    return { width: 1, last: true, ready: rows.some(r => r.progress.ready),
      targets: unionTargets(rows.map(r => r.progress.targets)), witness: undefined };
  }
  const route = targetRoute(offer, draft);
  const independent = independentGroup(route);
  if (independent && draft.groups?.length === 1) return independent(draft.groups[0]!);
  const plans = route.targetPlans;
  return plans && draft.groups ? activationTargets(plans, draft.groups, route.targetQuery === undefined) : undefined;
}

function withGroups(draft: CastDraft, groups: CastTarget[][]): CastDraft {
  const targets = groups.flat();
  return { ...draft, stage: "target", groups, targets, step: targets.length };
}

function continueGroups(offer: CastOffer, draft: CastDraft): CastStep {
  const progress = castGroupProgress(offer, draft);
  if (!progress || (!progress.ready && !progress.targets.length)) return IGNORED;
  // A page ending at a valid shorter prefix does not prove the group
  // has no further targets. Keep the ordinary Next / Confirm control.
  if (progress.targets.length || targetRoute(offer, draft).targetQuery !== undefined)
    return { kind: "draft", draft };
  return finishCastGroup(offer, draft);
}

export function finishCastGroup(offer: CastOffer, draft: CastDraft): CastStep {
  const progress = castGroupProgress(offer, draft);
  if (draft.stage !== "target" || !progress?.ready || !draft.groups) return IGNORED;
  if (progress.last) return settle(offer, draft);
  return continueGroups(offer, withGroups(draft, [...draft.groups, []]));
}

export function targetRequirements(slots: readonly CastSlotOffer[] | undefined) {
  const single = slots?.find(slot => slot.division)?.division?.requireOneOf;
  return slots?.[0]?.requireEachOf ?? (single ? [single] : []);
}

function requirementProgress(
  slots: readonly CastSlotOffer[] | undefined,
  shares: readonly CastShare[] = [],
  fixed: readonly (CastTarget | null)[] = [],
  openShares = 0,
) {
  const divided = slots?.find(s => s.division);
  const rows = targetRequirements(slots);
  if (!rows.length || !slots) return;
  const remaining = slots.filter(s => !s.division).slice(fixed.length)
    .map(slot => ({ targets: slot.targets, count: 1 }));
  if (openShares && divided) remaining.push({ targets: divided.targets, count: openShares });
  return requiredTargetProgress(rows, [...shares.map(s => s.target), ...fixed], remaining);
}

/** Keep bit positions in offer order. A joint triple indexes its final
 * choices by both preceding positions, a chain only by the last one. */
export function linkedTargets(slots: readonly CastSlotOffer[], prefix: readonly (CastTarget | null)[]) {
  const at = (i: number) => {
    const pick = prefix[i];
    return pick ? slots[i]!.targets.findIndex(t => castTargetKey(t) === castTargetKey(pick)) : -1;
  };
  const last = prefix.length - 1;
  const index = at(last);
  const targets = slots[prefix.length]!.targets;
  const joint = slots[0]!.thirdTargetMasks;
  if (last === 1 && joint) {
    const i = at(0);
    if (i < 0 || index < 0) return [];
    const offset = (i * slots[1]!.targets.length + index) * Math.ceil(targets.length / 32);
    return targets.filter((_, k) => (joint[offset + (k >>> 5)]! & (1 << (k & 31))) !== 0);
  }
  const row = slots[last]!.secondTargetMasks?.[index];
  return row ? targets.filter((_, j) => (row[j >>> 5]! & (1 << (j & 31))) !== 0) : [];
}

/** Use the same exact matching as object costs. Required targets can be
 * reassigned along an augmenting path without losing their coverage. */
function distinctContinuation(
  later: readonly CastSlotOffer[], prefix: readonly (CastTarget | null)[],
) {
  const used = new Set(prefix.flatMap(t => t ? [castTargetKey(t)] : []));
  const reserved = indispensable(later.map(slot => ({ candidates: slot.targets.map(castTargetKey) })), used);
  return (target: CastTarget) => !!reserved && !used.has(castTargetKey(target)) &&
    !reserved.has(castTargetKey(target));
}

/** The targets a draft will be asked for, in printed order. */
export function castSteps(
  offer: CastOffer,
  modes: readonly number[],
  draft?: Pick<CastDraft, "chosenX" | "kicker" | "costOptionId"> & Partial<Pick<CastDraft, "targets" | "groups" | "shares" | "targetQuotes">>,
  activeIndex?: number,
): CastTargetStep[] {
  if (offer.divide) return [];
  if (draft?.targetQuotes && !draft.costOptionId) {
    if (!draft.groups) {
      const rows = pricedSteps(offer, draft);
      return rows[0]?.steps.map((step, i) => ({ ...step,
        targets: unionTargets(rows.map(row => row.steps[i]!.targets)) })) ?? [];
    }
    const targets = unionTargets(pricedGroups(offer, draft).map(row => row.progress.targets));
    const steps: CastTargetStep[] = draft.groups.flat().map(t => ({ask: ASK, targets: [t], of: null}));
    if (targets.length) steps.push({ask: ASK, targets, of: null});
    return steps;
  }
  const route = targetRoute(offer, draft);
  const plans = route.targetPlans;
  const independent = independentGroup(route);
  if (draft?.groups && (plans || independent)) {
    const picked: CastTargetStep[] = draft.groups.flatMap(group =>
      group.map(target => ({ ask: ASK, targets: [target], of: null })));
    const { targets } = independent ? independent(draft.groups[0]!) : activationTargets(plans!, draft.groups, route.targetQuery === undefined);
    if (targets.length) picked.push({ ask: ASK, targets, of: null });
    return picked;
  }
  if (offer.modes)
    return modeOccurrences(offer, modes).flatMap((entry) =>
      entry.targets !== null
        ? [
            {
              ask: entry.ask ?? ASK,
              targets: entry.targets,
              of: { kind: "mode" as const, mode: entry.mode },
            },
          ]
        : [],
    );
  const activeSlots = route.slots?.filter(slot => !slot.division);
  if (activeSlots) {
    const tuples = activeSlots[0]?.tuples;
    return activeSlots.map((slot, index) => {
      // During a click only the active continuation is needed. Reconciliation
      // still rechecks every position when a new quote arrives.
      if (activeIndex !== undefined && activeIndex !== index)
        return { ask: slot.ask, targets: [], of: { kind: "slot" as const, slot: slot.group ?? index } };
      const prefix = draft?.targets?.slice(0, index) ?? [];
      if (index && activeSlots[0]?.secondTargetMasks && prefix.length === index) {
        return { ask: slot.ask, targets: linkedTargets(activeSlots, prefix),
          of: { kind: "slot" as const, slot: index } };
      }
      // Reserve this position for the candidate and look ahead through all later slots.
      const distinct = activeSlots[0]?.distinctSlots && prefix.length === index
        ? distinctContinuation(activeSlots.slice(index + 1), prefix) : undefined;
      const rule = prefix.length === index && prefix.every(Boolean)
        ? requirementProgress(route.slots, draft?.shares, [...prefix, null]) : undefined;
      return {
        ask: slot.ask,
        targets: tuples?.length ? slot.targets.filter(target => tuples.some(row =>
          row.length === activeSlots.length && row.every((candidate, j) => {
            const pick = j === index ? target : draft?.targets?.[j];
            return j > index || !pick || castTargetKey(pick) === castTargetKey(candidate);
          }))) : slot.targets.filter(target =>
            (!rule || rule.allows(target)) &&
            (distinct ? distinct(target) : slot.group === undefined || !draft?.targets?.some((pick, i) =>
              i < index && activeSlots[i]?.group === slot.group && pick &&
              castTargetKey(pick) === castTargetKey(target)))),
        of: { kind: "slot" as const, slot: slot.group ?? index },
      };
    });
  }
  const targets = effectiveTargets(offer, draft);
  return targets === null
    ? []
    : [{ ask: ASK, targets, of: null }];
}

const offered = (targets: readonly CastTarget[], target: CastTarget) =>
  targets.some((entry) => castTargetKey(entry) === castTargetKey(target));

/** Consecutive fixed picks can belong to one clause. A divided clause
 * occupies a single slot but supplies one recipient per positive share. */
export function castSlotGroups(slots: readonly CastSlotOffer[]) {
  const groups: CastSlotOffer[][] = [];
  for (const slot of slots) {
    const prior = groups.at(-1);
    if (prior && slot.group !== undefined && prior[0]?.group === slot.group) prior.push(slot);
    else groups.push([slot]);
  }
  return groups;
}

/** What is sent for a finished draft. A null payment leaves paying to the game. */
export function castAction(
  offer: CastOffer,
  draft: CastDraft,
): MatchActionCommand {
  const costOpt = selectedCostOption(offer, draft);
  const x = costOpt?.x ?? draft.chosenX;
  const hybridChoices = costOpt ? costOpt.hybridChoices
    : draft.chosenX !== undefined ? offer.xChoices?.find(x => x.x === draft.chosenX)?.hybridChoices
    : draft.kicker ? chosenKicker(offer, draft.kicker)?.hybridChoices
    : offer.hybridChoices;
  const activeResources = costOpt
    ? costOpt.resources.map((resource, i) => ({
        ...resource, source: draft.selectedResources?.[i] ?? resource.source,
      }))
    : [...(offer.resources ?? [])];
  const resources = {
    kind: "cast-with-resources" as const,
    source: draft.source,
    target: null,
    payment: costOpt?.payment?.useGrantedFlashback ? costOpt.payment : null,
    resources: activeResources,
    ...(costOpt?.face && { face: costOpt.face }),
    ...(costOpt?.adventure && { adventure: true }),
    ...(costOpt?.intent && { intent: costOpt.intent }),
    ...(costOpt?.additional?.length && { additional: costOpt.additional }),
    ...(costOpt?.giftRecipientSeatId && { giftRecipientSeatId: costOpt.giftRecipientSeatId }),
    ...(costOpt?.useAlternative && { useAlternative: true }),
    ...(hybridChoices?.length && { hybridChoices }),
    ...(x !== undefined && { chosenX: String(x) }),
    ...(draft.kicker && {
      additional: [
        { index: draft.kicker.index, times: String(draft.kicker.times) },
        ...(draft.kicker.secondIndex === undefined ? [] : [{ index: draft.kicker.secondIndex, times: "1" }]),
      ],
    }),
  };
  if (costOpt?.modeSlots) {
    let index = 0;
    return {
      ...resources,
      modes: costOpt.modeSlots.map(([mode, targeted]) => ({
        mode,
        target: targeted ? draft.targets[index++] ?? null : null,
      })),
    };
  }
  if (offer.modes) {
    let targetIndex = 0;
    return {
      ...resources,
      modes: modeOccurrences(offer, draft.modes).map(entry => ({
        mode: entry.mode,
        target: entry.targets === null ? null : draft.targets[targetIndex++] ?? null,
      })),
    };
  }
  if (draft.groups) {
    const groups = castGroupProgress(offer, draft)?.witness ?? draft.groups;
    return targetRoute(offer, draft).useSlotTargets
      ? { ...resources, slotTargets: groups }
      : { ...resources, permanentTargets: groups[0] ?? [] };
  }
  const route = targetRoute(offer, draft);
  const activeSlots = route.slots;
  if (activeSlots) {
    const chosen = draft.targets.flatMap((target) => (target ? [target] : []));
    const division = castDivision(offer, draft);
    const shares = division ? inOfferedOrder(division, draft.shares) : [];
    const recipients = shares.map(s => s.target);
    const amounts = division ? { targetDivision: shares.map(s => s.amount) } : {};
    if (!route.useSlotTargets) return division
      ? { ...resources, ...amounts, permanentTargets: recipients }
      : activeSlots[0]?.group !== undefined
      ? { ...resources, permanentTargets: chosen }
      : { ...resources, fixedTargets: chosen };
    let position = 0;
    const slotTargets = castSlotGroups(activeSlots).map(group => group[0]?.division
      ? recipients : group.map(() => chosen[position++]!));
    return { ...resources, ...amounts, slotTargets };
  }
  if (offer.divide)
    return {
      ...resources,
      fixedTargets: inOfferedOrder(offer.divide, draft.shares).map(
        (share) => share.target,
      ),
    };
  const target = draft.targets[0] ?? null;
  if (
    draft.chosenX !== undefined ||
    draft.kicker ||
    costOpt !== undefined ||
    Boolean(hybridChoices?.length) ||
    activeResources.length > 0
  ) {
    return { ...resources, target };
  }
  return target
    ? {
        kind: "cast-targeted",
        source: draft.source,
        target,
        payment: null,
      }
    : { kind: "cast-untargeted", source: draft.source, payment: null };
}

const submit = (offer: CastOffer, draft: CastDraft): CastStep => ({
  kind: "submit",
  draft,
  action: castAction(offer, draft),
  ...(offer.divide
    ? {
        division: inOfferedOrder(offer.divide, draft.shares).map((share) => ({
          target: share.target,
          amount: String(share.amount),
        })),
      }
    : {}),
});

function settle(offer: CastOffer, draft: CastDraft): CastStep {
  if (!matchesCastPrice(offer, draft)) return IGNORED;
  if (draft.targetQuotes && !draft.costOptionId) {
    const rows = draft.groups ? pricedGroups(offer, draft).filter(row => row.progress.ready)
      : pricedSteps(offer, draft).filter(row => row.steps.every((_,i) => draft.targets[i]));
    if (rows.length !== 1) return IGNORED;
    draft = selectCastPrice(draft, rows[0]!.price);
  }
  return offer.payment === "paused"
    ? { kind: "draft", draft: { ...draft, stage: "payment" } }
    : submit(offer, draft);
}

/** Go on to the first target, or finish when nothing is targeted. */
function toTargets(offer: CastOffer, draft: CastDraft): CastStep {
  const route = targetRoute(offer, draft);
  if (route.targetPlans?.length || independentGroup(route))
    return continueGroups(offer, withGroups(draft, [[]]));
  const steps = castSteps(offer, draft.modes, draft);
  if (steps.length === 0) return settle(offer, draft);
  // A spell that needs a target and is offered none cannot go on.
  if (steps.some((step) => step.targets.length === 0)) return IGNORED;
  return {
    kind: "draft",
    draft: {
      ...draft,
      stage: "target",
      step: 0,
      targets: steps.map((step, index) => {
        const previous = draft.targets[index];
        return previous && offered(step.targets, previous) ? previous : null;
      }),
    },
  };
}

/** Advance after X/kicker choices into mode, divide, or target selection. */
function afterCastOptions(offer: CastOffer, draft: CastDraft): CastStep {
  if (offer.modes) {
    const open = offer.modes.filter((mode) => !mode.unavailableReason);
    return open.length >= modeCount(offer) || open.some(mode => mode.allowRepeat)
      ? { kind: "draft", draft: { ...draft, stage: "mode" } }
      : IGNORED;
  }
  const division = castDivision(offer, draft);
  if (division)
    return division.targets.length > 0
      ? { kind: "draft", draft: { ...draft, stage: "divide" } }
      : IGNORED;
  return toTargets(offer, draft);
}

/** Start casting an offered card. A spell with no target and no pause is sent at once. */
export function beginCast(
  offers: readonly CastOffer[],
  source: string,
): CastStep {
  const offer = offerFor(offers, source);
  if (!offer) return IGNORED;
  const draft: CastDraft = {
    source,
    stage: "target",
    modes: [],
    step: 0,
    targets: [],
    shares: [],
  };
  const defaultX = castXChoices(offer).at(-1);
  if (defaultX) {
    return {
      kind: "draft",
      draft: selectCastX({ ...draft, stage: "choose-x" }, defaultX),
    };
  }
  if (offer.kickerOptions && offer.kickerOptions.length > 0) {
    return {
      kind: "draft",
      draft: { ...draft, stage: "kicker" },
    };
  }
  if ((offer.costOptions && offer.costOptions.length > 0) || offer.hasMorePrices) {
    const targets = startTargetPrices(offer, draft);
    if (targets) return targets;
    const only = !offer.hasMorePrices && offer.costOptions?.length === 1 ? offer.costOptions[0] : undefined;
    // A lone face is a route, not an extra decision. Never silently spend a
    // resource or accept an alternative cost in order to take that route.
    if (only && only.x === undefined && (only.face || only.adventure ||
        (only.hybridChoices?.length && !/life|\/P\}/i.test(only.cost))) && !only.resources.length &&
        !only.intent && !only.additional?.length && !only.candidates?.length && !only.giftRecipientSeatId && !only.useAlternative) {
      return afterCastOptions(offer, selectCastPrice(draft, only));
    }
    return {
      kind: "draft",
      draft: { ...draft, stage: "cost-option" },
    };
  }
  return afterCastOptions(offer, draft);
}

/** Choose one server-offered additional cost / resource variant (sacrifice, discard, Delve). */
export function chooseCastCostOption(
  offers: readonly CastOffer[],
  draft: CastDraft,
  optionId: string,
): CastStep {
  const offer = offerFor(offers, draft.source);
  if (
    !offer?.costOptions ||
    draft.stage !== "cost-option" || !matchesCastPrice(offer, draft) ||
    !castOptionsAt(offer, draft.chosenX).some((opt) => opt.id === optionId)
  ) {
    return IGNORED;
  }
  const opt = castOptionsAt(offer, draft.chosenX).find(o => o.id === optionId)!;
  if (opt.candidates?.length) {
    if (!opt.resources.length || opt.resources.length > opt.candidates.length) return IGNORED;
    return { kind: "draft", draft: { ...selectCastPrice(draft, opt), selectedResources: [] } };
  }
  const { selectedResources: _previous, ...reset } = draft;
  return afterCastOptions(offer, selectCastPrice(reset, opt));
}

/** Select visible cards explicitly, without ever reusing the server's sample payment. */
export function chooseCastResource(
  offers: readonly CastOffer[], draft: CastDraft, source: string,
): CastStep {
  const offer = offerFor(offers, draft.source);
  if (!offer || draft.stage !== "cost-option") return IGNORED;
  const opt = selectedCostOption(offer, draft);
  if (!opt?.candidates?.includes(source) || !draft.selectedResources) return IGNORED;
  const chosen = draft.selectedResources;
  const selectedResources = chosen.includes(source)
    ? chosen.filter(h => h !== source) : [...chosen, source];
  if (selectedResources.length > opt.resources.length) return IGNORED;
  return { kind: "draft", draft: { ...draft, selectedResources } };
}

export function confirmCastResources(offers: readonly CastOffer[], draft: CastDraft): CastStep {
  const offer = offerFor(offers, draft.source);
  if (!offer || !reconcileCast(offers, draft) || draft.stage !== "cost-option" ||
      !draft.selectedResources?.length ||
      selectedCostOption(offer, draft)?.resources.length !== draft.selectedResources.length)
    return IGNORED;
  return afterCastOptions(offer, draft);
}

/** Confirm the chosen value of X on an X-cost spell. */
export function chooseCastX(
  offers: readonly CastOffer[],
  draft: CastDraft,
  x: number,
): CastStep {
  const offer = offerFor(offers, draft.source);
  if (!offer || draft.stage !== "choose-x" || !reconcileCast(offers, draft)) return IGNORED;
  const choice = castXChoices(offer).find(row => row.x === x);
  if (!choice) return IGNORED;
  const next = selectCastX(draft, choice);
  if ("id" in choice) return afterCastOptions(offer, next);
  if (offer.xResources && x > 0) {
    if (x > offer.xResources.length) return IGNORED;
    return { kind: "draft", draft: { ...next, stage: "cost-option", selectedResources: [] } };
  }
  if (offer.kickerOptions && offer.kickerOptions.length > 0) {
    return { kind: "draft", draft: { ...next, stage: "kicker" } };
  }
  if (castOptionsAt(offer, x).length) {
    const targets = startTargetPrices(offer, next);
    if (targets) return targets;
    return { kind: "draft", draft: { ...next, stage: "cost-option" } };
  }
  return afterCastOptions(offer, next);
}

/** Choose whether to pay kicker (null = unkicked, `{ index, times }` = kicked). */
export function chooseCastKicker(
  offers: readonly CastOffer[],
  draft: CastDraft,
  selection: KickerSelection | null,
): CastStep {
  const offer = offerFor(offers, draft.source);
  if (!offer?.kickerOptions || draft.stage !== "kicker") return IGNORED;
  if (selection && !chosenKicker(offer, selection)) return IGNORED;
  return afterCastOptions(offer, { ...draft, kicker: selection });
}

/** When editing a cast, a retained target follows its mode, never its slot. */
function changeModes(offer: CastOffer, draft: CastDraft, modes: number[]): CastDraft {
  if (!draft.targets.length) return { ...draft, modes };
  const previous = castSteps(offer, draft.modes);
  let cursor = 0;
  const targets = castSteps(offer, modes).map(({ of }) => {
    if (of?.kind !== "mode") return null;
    const index = previous.findIndex((step, at) =>
      at >= cursor && step.of?.kind === "mode" && step.of.mode === of.mode);
    if (index >= 0) cursor = index + 1;
    return draft.targets[index] ?? null;
  });
  return { ...draft, modes, targets };
}

/**
 * Press one of a modal spell's modes. A spell that asks for one goes straight
 * on to that mode's targets, or to payment when it has none. A spell that
 * asks for several marks the mode instead: pressing a marked mode unmarks it,
 * and once enough are marked the others cannot be added until one is removed
 * (MM-01 to MM-05). Nothing is replaced on the player's behalf.
 */
export function chooseCastMode(
  offers: readonly CastOffer[],
  draft: CastDraft,
  mode: number,
  remove = false,
): CastStep {
  const offer = offerFor(offers, draft.source);
  const chosen = offer ? modeOf(offer, mode) : undefined;
  if (!offer || !chosen || draft.stage !== "mode" || chosen.unavailableReason)
    return IGNORED;
  if (modeCount(offer) === 1)
    return toTargets(offer, changeModes(offer, draft, [mode]));
  if (chosen.allowRepeat) {
    const index = draft.modes.lastIndexOf(mode);
    if (remove ? index < 0 : draft.modes.length >= modeCount(offer)) return IGNORED;
    const modes = remove ? draft.modes.filter((_, at) => at !== index) : [...draft.modes, mode];
    return { kind: "draft", draft: changeModes(offer, draft, modeOccurrences(offer, modes).map(m => m.mode)) };
  }
  if (draft.modes.includes(mode))
    return {
      kind: "draft",
      draft: changeModes(offer, draft, draft.modes.filter((entry) => entry !== mode)),
    };
  if (draft.modes.length >= modeCount(offer)) return IGNORED;
  const marked = new Set([...draft.modes, mode]);
  return {
    kind: "draft",
    draft: changeModes(offer, draft, offer.modes!.flatMap((entry) =>
      marked.has(entry.mode) ? [entry.mode] : [],
    )),
  };
}

/** Whether the marked modes are exactly as many as the spell asks for. */
export const canConfirmModes = (
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): boolean => {
  const offer = draft ? offerFor(offers, draft.source) : undefined;
  return Boolean(
    draft &&
    offer?.modes &&
    draft.stage === "mode" &&
    draft.modes.length === modeCount(offer),
  );
};

/** Next, once enough modes are marked: on to their targets, or to payment. */
export function confirmCastModes(
  offers: readonly CastOffer[],
  draft: CastDraft,
): CastStep {
  const offer = offerFor(offers, draft.source);
  return offer && canConfirmModes(offers, draft)
    ? toTargets(offer, draft)
    : IGNORED;
}

/** What the waiting spell is asking for now. */
export function currentStep(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): CastTargetStep | null {
  if (!draft || draft.stage !== "target") return null;
  const offer = offerFor(offers, draft.source);
  if (!offer || !matchesCastPrice(offer, draft)) return null;
  return castSteps(offer, draft.modes, draft, draft.step)[draft.step] ?? null;
}

/** The targets the waiting spell may be given now. */
export const castTargets = (
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): readonly CastTarget[] => currentStep(offers, draft)?.targets ?? [];

/**
 * Choose the target being asked for. It goes on to the next one; the last
 * choice sends the cast unless the game pauses for payment. There is no
 * review of the targets in between.
 */
export function chooseCastTarget(
  offers: readonly CastOffer[],
  draft: CastDraft,
  target: CastTarget,
): CastStep {
  const offer = offerFor(offers, draft.source);
  const step = currentStep(offers, draft);
  if (!offer || !step || !offered(step.targets, target)) return IGNORED;
  if (draft.groups) {
    const groups = draft.groups.map((group, i) => i + 1 === draft.groups!.length ? [...group, target] : group);
    return continueGroups(offer, withGroups(draft, groups));
  }
  const targets = draft.targets.map((entry, index) =>
    index === draft.step ? target : index > draft.step ? null : entry,
  );
  const next: CastDraft = { ...draft, targets };
  return draft.step + 1 < targets.length
    ? { kind: "draft", draft: { ...next, step: draft.step + 1 } }
    : settle(offer, next);
}

/** The first target can return to the mode, cost-option, kicker, or X picker. */
export const canGoBack = (draft: CastDraft | null): boolean =>
  draft?.stage === "target" &&
  ((draft.groups?.length ?? 0) > 1 || draft.step > 0 ||
    draft.shares.length > 0 ||
    draft.modes.length > 0 ||
    draft.costOptionId !== undefined ||
    draft.kicker !== undefined ||
    draft.chosenX !== undefined);

/**
 * Go back to the target before this one. Its old choice stays as it was
 * until another is chosen in its place, and nothing is paid (MT-03, MT-05).
 */
export function backCast(draft: CastDraft): CastStep {
  if (!canGoBack(draft)) return IGNORED;
  if (draft.groups) {
    const groups = undoActivationTarget(draft.groups);
    if (groups) return { kind: "draft", draft: withGroups(draft, groups) };
    draft = { ...draft };
    delete draft.groups;
  }
  if (draft.step > 0) {
    // An undone pick must no longer constrain which price is reachable.
    const step = draft.step - 1;
    const targets = draft.targetQuotes
      ? draft.targets.map((t, i) => i < step ? t : null) : draft.targets;
    return { kind: "draft", draft: { ...draft, targets, step } };
  }
  if (draft.shares.length) {
    return { kind: "draft", draft: { ...draft, stage: "divide", targets: [] } };
  }
  if (draft.modes.length > 0) {
    return { kind: "draft", draft: { ...draft, stage: "mode" } };
  }
  if (draft.costOptionId !== undefined && !draft.xSide) {
    return { kind: "draft", draft: { ...draft, stage: "cost-option" } };
  }
  if (draft.kicker !== undefined) {
    return { kind: "draft", draft: { ...draft, stage: "kicker" } };
  }
  return { kind: "draft", draft: { ...draft, stage: "choose-x" } };
}

const inOfferedOrder = (
  division: CastDivision,
  shares: readonly CastShare[],
): CastShare[] =>
  division.targets.flatMap((target) => {
    const share = shares.find(
      (entry) => castTargetKey(entry.target) === castTargetKey(target),
    );
    return share ? [share] : [];
  });

/** How much of the divided amount has been given out. */
export const sharedOut = (draft: CastDraft): DivisionAmount =>
  divisionAmount(draft.shares.reduce((total, share) => total + BigInt(share.amount), 0n));

export function setShareAmount(
  offers: readonly CastOffer[],
  draft: CastDraft,
  target: CastTarget,
  text: string,
): CastStep {
  const division = divisionOf(offers, draft);
  if (!division) return IGNORED;
  const index = draft.shares.findIndex(s => castTargetKey(s.target) === castTargetKey(target));
  const values = setDivisionShare(division.total, draft.shares.map(s => s.amount), index, text);
  if (!values) return IGNORED;
  return {
    kind: "draft",
    draft: { ...draft, shares: draft.shares.map((share, i) => ({ ...share, amount: values[i]! })) },
  };
}

/**
 * Who gives up one when nothing is left to hand out: the last chosen target,
 * in the game's order, that can spare it. The same rule as combat damage.
 */
function donor(
  division: CastDivision,
  shares: readonly CastShare[],
  receiver: CastTarget,
): CastShare | undefined {
  return inOfferedOrder(division, shares)
    .reverse()
    .find(
      (share) =>
        castTargetKey(share.target) !== castTargetKey(receiver) &&
        BigInt(share.amount) > BigInt(division.minimum),
    );
}

const divisionOf = (
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): CastDivision | null =>
  draft?.stage === "divide"
    ? (castDivision(offerFor(offers, draft.source), draft) ?? null)
    : null;

const shareOf = (draft: CastDraft, target: CastTarget) =>
  draft.shares.find(
    (share) => castTargetKey(share.target) === castTargetKey(target),
  );

/** Whether a target not yet chosen can be added. */
export function canAddShare(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
  target: CastTarget,
): boolean {
  const division = divisionOf(offers, draft);
  if (!division || !draft || !offered(division.targets, target)) return false;
  if (shareOf(draft, target) || draft.shares.length >= division.most)
    return false;
  const offer = offerFor(offers, draft.source)!;
  const rule = requirementProgress(targetRoute(offer, draft).slots, draft.shares, [],
    division.most - draft.shares.length - 1);
  if (rule && !rule.allows(target)) return false;
  return (
    BigInt(sharedOut(draft)) < BigInt(division.total) ||
    donor(division, draft.shares, target) !== undefined
  );
}

/**
 * Press a target of a divided spell (DC-01 to DC-08). Each newly selected target
 * starts with the minimum share (1) so you can keep clicking additional targets
 * or use + to allocate remaining damage. Pressing a chosen target removes it.
 */
export function toggleShare(
  offers: readonly CastOffer[],
  draft: CastDraft,
  target: CastTarget,
): CastStep {
  const division = divisionOf(offers, draft);
  if (!division) return IGNORED;
  if (shareOf(draft, target))
    return {
      kind: "draft",
      draft: {
        ...draft,
        shares: draft.shares.filter(
          (share) => castTargetKey(share.target) !== castTargetKey(target),
        ),
      },
    };
  if (!canAddShare(offers, draft, target)) return IGNORED;
  const left = BigInt(division.total) - BigInt(sharedOut(draft));
  if (left > 0n) {
    const initial = left < BigInt(division.minimum) ? Number(left) : division.minimum;
    return {
      kind: "draft",
      draft: {
        ...draft,
        shares: [...draft.shares, { target, amount: initial }],
      },
    };
  }
  const from = donor(division, draft.shares, target)!;
  return {
    kind: "draft",
    draft: {
      ...draft,
      shares: [
        ...draft.shares.map((share) =>
          share === from ? { ...share, amount: divisionAmount(BigInt(share.amount) - 1n) } : share,
        ),
        { target, amount: 1 },
      ],
    },
  };
}

/** Whether a chosen target can give one back. At the minimum (1), decrementing removes the target cleanly. */
export function canShareMinus(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
  target: CastTarget,
): boolean {
  const division = divisionOf(offers, draft);
  const share = draft ? shareOf(draft, target) : undefined;
  return Boolean(division && share && BigInt(share.amount) > 0n);
}

/** Whether a chosen target can take one more. */
export function canSharePlus(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
  target: CastTarget,
): boolean {
  const division = divisionOf(offers, draft);
  if (!division || !draft || !shareOf(draft, target)) return false;
  return (
    BigInt(sharedOut(draft)) < BigInt(division.total) ||
    donor(division, draft.shares, target) !== undefined
  );
}

/** Take one from, or give one to, a chosen target (DC-04). Dropping below minimum removes the target. */
export function adjustShare(
  offers: readonly CastOffer[],
  draft: CastDraft,
  target: CastTarget,
  change: -1 | 1,
): CastStep {
  const division = divisionOf(offers, draft);
  const allowed =
    change === 1
      ? canSharePlus(offers, draft, target)
      : canShareMinus(offers, draft, target);
  if (!division || !allowed) return IGNORED;
  const current = shareOf(draft, target);
  if (change === -1 && current && BigInt(current.amount) - 1n < BigInt(division.minimum)) {
    return {
      kind: "draft",
      draft: {
        ...draft,
        shares: draft.shares.filter(
          (share) => castTargetKey(share.target) !== castTargetKey(target),
        ),
      },
    };
  }
  // One more comes from what is left before it is taken from another target.
  const from =
    change === 1 && BigInt(sharedOut(draft)) >= BigInt(division.total)
      ? donor(division, draft.shares, target)
      : undefined;
  return {
    kind: "draft",
    draft: {
      ...draft,
      shares: draft.shares.map((share) =>
        castTargetKey(share.target) === castTargetKey(target)
          ? { ...share, amount: divisionAmount(BigInt(share.amount) + BigInt(change)) }
          : share === from
            ? { ...share, amount: divisionAmount(BigInt(share.amount) - 1n) }
            : share,
      ),
    },
  };
}

/** Whether the whole amount is given out among targets that each hold enough. */
export function canConfirmShares(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): boolean {
  const division = divisionOf(offers, draft);
  const offer = draft && offerFor(offers, draft.source);
  return Boolean(
    division &&
    draft &&
    offer &&
    requirementProgress(targetRoute(offer, draft).slots, draft.shares)?.ready !== false &&
    draft.shares.length >= 1 &&
    draft.shares.length <= division.most &&
    new Set(draft.shares.map(s => castTargetKey(s.target))).size === draft.shares.length &&
    draft.shares.every(share => divisionAmountSchema.safeParse(share.amount).success && BigInt(share.amount) >= BigInt(division.minimum) &&
      offered(division.targets, share.target)) &&
    BigInt(sharedOut(draft)) === BigInt(division.total),
  );
}

/** Confirm the division before selecting any other target groups. */
export function confirmShares(
  offers: readonly CastOffer[],
  draft: CastDraft,
): CastStep {
  const offer = offerFor(offers, draft.source);
  return offer && canConfirmShares(offers, draft)
    ? toTargets(offer, draft)
    : IGNORED;
}

/** Pay for a paused draft. Only a draft waiting for payment can be paid. */
export function payCast(
  offers: readonly CastOffer[],
  draft: CastDraft,
): CastStep {
  const offer = offerFor(offers, draft.source);
  return draft.stage === "payment" && offer && reconcileCast(offers, draft)
    ? submit(offer, draft) : IGNORED;
}

/**
 * After the game changes: a draft survives only while its card is still
 * offered with everything already chosen. Nothing is chosen on its behalf.
 */
export function reconcileCast(
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): CastDraft | null {
  if (!draft) return null;
  const offer = offerFor(offers, draft.source);
  if (!offer) return null;
  if (draft.selectedResources) {
    const opt = selectedCostOption(offer, draft);
    if (!opt?.candidates || draft.selectedResources.some(h => !opt.candidates?.includes(h)) ||
        new Set(draft.selectedResources).size !== draft.selectedResources.length ||
        draft.selectedResources.length > opt.resources.length ||
        (draft.stage !== "cost-option" && draft.selectedResources.length !== opt.resources.length))
      return null;
  }
  // Every chosen mode must still be one the game offers and allows.
  if (draft.modes.length > 0 && !offer.modes) return null;
  if (offer.modes && !["mode", "choose-x", "kicker", "cost-option"].includes(draft.stage) &&
      draft.modes.length !== modeCount(offer))
    return null;
  for (const chosen of draft.modes) {
    const mode = modeOf(offer, chosen);
    if (!mode || mode.unavailableReason) return null;
  }
  if (draft.modes.length > modeCount(offer) || draft.modes.some((id, index) =>
    !modeOf(offer, id)?.allowRepeat && draft.modes.indexOf(id) !== index)) return null;
  if (!matchesCastPrice(offer, draft)) return null;
  if (draft.kicker && !chosenKicker(offer, draft.kicker)) return null;
  if (draft.stage === "choose-x") return draft;
  if (draft.stage === "kicker") return offer.kickerOptions?.length ? draft : null;
  if (offer.xResources && draft.chosenX && !draft.selectedResources) return null;
  if (draft.stage === "cost-option") return castOptionsAt(offer, draft.chosenX).length || offer.hasMorePrices || draft.selectedResources ? draft : null;
  if (draft.stage === "mode") return offer.modes?.length ? draft : null;
  if ((offer.xChoices?.length && draft.chosenX === undefined) ||
      (offer.kickerOptions?.length && draft.kicker === undefined) ||
      (castOptionsAt(offer, draft.chosenX).length && draft.costOptionId === undefined && !draft.targetQuotes))
    return null;
  const division = castDivision(offer, draft);
  if (Boolean(division) !== (draft.stage === "divide" || hasShares(draft)))
    return null;
  if (division) {
    if (
      draft.shares.length > division.most ||
      new Set(draft.shares.map(s => castTargetKey(s.target))).size !== draft.shares.length ||
      draft.shares.some(share => !offered(division.targets, share.target) ||
        !divisionAmountSchema.safeParse(share.amount).success || BigInt(share.amount) < BigInt(division.minimum)) ||
      BigInt(sharedOut(draft)) > BigInt(division.total)
    )
      return null;
    const remaining = draft.stage === "divide" ? division.most - draft.shares.length : 0;
    if (requirementProgress(targetRoute(offer, draft).slots, draft.shares, [], remaining)?.ready === false)
      return null;
    if (draft.stage === "divide") return draft;
    if (BigInt(sharedOut(draft)) !== BigInt(division.total)) return null;
  }
  const steps = castSteps(offer, draft.modes, draft);
  if (draft.groups) {
    const progress = castGroupProgress(offer, draft);
    if (!progress || (!progress.ready && !progress.targets.length)) return null;
    if (draft.stage === "payment" && (!progress.ready || !progress.last)) return null;
    return draft;
  }
  if (targetRoute(offer, draft).targetPlans?.length || steps.length !== draft.targets.length) return null;
  if (draft.stage === "payment" && draft.targets.includes(null)) return null;
  const kept = draft.targets.every(
    (target, index) => !target || offered(steps[index]!.targets, target),
  );
  return kept ? draft : null;
}
const hasShares = (draft: CastDraft): boolean => draft.shares.length > 0;

/** The symbols of a printed cost, in order: `{1}{R}` gives `1` and `R`. */
export const costSymbols = (cost: string): string[] =>
  Array.from(cost.matchAll(/\{([^}]+)\}/g), (match) => match[1] ?? "");

/** Keep legal targets and the exact payment variant together as the view changes. */
export function mapCastOffers(offers: readonly PlayerCastOffer[], autoTap: boolean): CastOffer[] {
    return offers.map((offer) => ({
      source: offer.source,
      ...(offer.hasMorePrices ? { hasMorePrices: true as const } : {}),
      hybridChoices: offer.hybridChoices,
      targetQuery: offer.targetQuery, targetPlans: offer.targetPlans,
      targets: offer.targets ?? null,
      ...(offer.slots?.length ? { slots: offer.slots } : {}),
      ...(offer.useSlotTargets ? { useSlotTargets: true } : {}),
      ...(offer.resources?.length ? { resources: offer.resources } : {}),
      ...(offer.xResources?.length ? { xResources: offer.xResources } : {}),
      ...(offer.modes
        ? {
            modes: offer.modes.map((m) => ({
              mode: m.mode,
              ...(m.allowRepeat && { allowRepeat: true }),
              label: m.label,
              targets: m.targets,
              ...(m.ask !== undefined ? { ask: m.ask } : {}),
              ...(m.unavailableReason !== undefined
                ? { unavailableReason: m.unavailableReason }
                : {}),
            })),
          }
        : {}),
      ...(offer.choose !== undefined ? { choose: offer.choose } : {}),
      ...(offer.kickerOptions?.length
        ? {
            kickerOptions: offer.kickerOptions.map((opt) => ({
              hybridChoices: opt.hybridChoices,
              index: opt.index,
              secondIndex: opt.secondIndex,
              times: opt.times,
              label: opt.label,
              cost: opt.cost,
              targets: opt.targets ?? null,
              paySources: opt.paySources ?? [],
            })),
          }
        : {}),
      ...(offer.xChoices?.length
        ? {
            xChoices: offer.xChoices.map((choice) => ({
              hybridChoices: choice.hybridChoices,
              payment: choice.payment,
              taps: choice.taps,
              targetQuery: choice.targetQuery, targetPlans: choice.targetPlans,
              ...(choice.slots?.length ? { slots: choice.slots } : {}),
              ...(choice.useSlotTargets ? { useSlotTargets: true } : {}),
              x: choice.x,
              cost: choice.cost,
              targets: choice.targets ?? null,
              paySources: choice.paySources ?? [],
            })),
          }
        : {}),
      ...(offer.costOptions?.length
        ? {
            costOptions: offer.costOptions.map((opt) => ({
              id: opt.id,
              modeSlots: opt.modeSlots,
              payment: opt.payment,
              taps: opt.taps,
              label: opt.label,
              cost: opt.cost,
              face: opt.face,
              adventure: opt.adventure,
              targetQuery: opt.targetQuery, targetPlans: opt.targetPlans,
              intent: opt.intent,
              additional: opt.additional,
              x: opt.x,
              giftRecipientSeatId: opt.giftRecipientSeatId,
              useAlternative: opt.useAlternative,
              hybridChoices: opt.hybridChoices,
              candidates: opt.candidates,
              resources: opt.resources ?? [],
              targets: opt.targets ?? null,
              ...(opt.slots?.length ? { slots: opt.slots } : {}),
              ...(opt.useSlotTargets ? { useSlotTargets: true } : {}),
              paySources: opt.paySources ?? [],
            })),
          }
        : {}),
      cost: offer.cost,
      payment: autoTap ? "automatic" : "paused",
      paySources: offer.paySources ?? [],
    }));
}
