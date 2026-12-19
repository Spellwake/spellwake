import {
  playerTargetKey,
  type PlayerCastResource,
  type PlayerCastOffer,
  type PlayerCastCostOption,
  type PlayerTarget,
} from "@spellwake/application-contracts";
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
  tuples?: readonly (readonly CastTarget[])[] | undefined;
  /** What is asked for, such as Choose a creature. */
  ask: string;
  /** What this instruction may target. A later one may repeat an earlier choice. */
  targets: readonly CastTarget[];
}

/** An amount shared out among the spell's targets as it is cast. */
export interface CastDivision {
  /** What is asked for, such as Divide 3 damage. */
  ask: string;
  total: number;
  /** The least each chosen target must receive. */
  minimum: number;
  /** The most targets that may be chosen. */
  most: number;
  /** What may be chosen, in the game's own order. */
  targets: readonly CastTarget[];
}

/** One optional kicker / multikicker cast variant offered by the server. */
export interface CastKickerOffer {
  hybridChoices?: PlayerCastCostOption["hybridChoices"];
  index: number;
  times: number;
  label: string;
  cost: string;
  targets: readonly CastTarget[] | null;
  paySources: readonly string[];
}

/** One affordable X value for an X-cost spell offered by the server. */
export interface CastXOffer {
  hybridChoices?: PlayerCastCostOption["hybridChoices"];
  x: number;
  cost: string;
  targets: readonly CastTarget[] | null;
  paySources: readonly string[];
}

/** One verified additional-cost / resource-payment cast variant offered by the server. */
export interface CastCostOption extends Pick<PlayerCastCostOption,
  "face" | "adventure" | "useAlternative" | "hybridChoices" | "candidates"> {
  id: string;
  label: string;
  cost: string;
  resources: readonly PlayerCastResource[];
  targets: readonly CastTarget[] | null;
  slots?: readonly CastSlotOffer[];
  useSlotTargets?: boolean;
  paySources: readonly string[];
}

/**
 * One card the game offers to cast. The player view does not carry these yet,
 * so only the preview supplies them: a match with no offers shows no playable
 * cards and starts no cast here.
 */
export interface CastOffer {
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
  /** How many different modes must be chosen. One when absent. */
  choose?: number;
  /** Optional kicker / multikicker cast variants, when affordable. */
  kickerOptions?: readonly CastKickerOffer[];
  /** Verified affordable X values for an X-cost spell, ordered ascending. */
  xChoices?: readonly CastXOffer[];
  /** Verified additional-cost / resource-backed cast variants (sacrifice, discard, Delve). */
  costOptions?: readonly CastCostOption[];
  /** Verified default cast resources when casting directly without choosing a cost option. */
  resources?: readonly PlayerCastResource[];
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
  amount: number;
}

export interface CastDraft {
  source: string;
  /** Waiting for X, for kicker, for cost option, for modes, for a target, for a division, or for payment. */
  stage: "choose-x" | "kicker" | "cost-option" | "mode" | "target" | "divide" | "payment";
  /** Chosen X value for an X-cost spell, once selected. */
  chosenX?: number;
  /** Chosen kicker payment (`null` = unkicked, `{ index, times }` = kicked). */
  kicker?: { index: number; times: number } | null;
  /** Chosen additional-cost / resource option id, once selected. */
  costOptionId?: string;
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

function selectedCostOption(
  offer: CastOffer,
  draft?: Pick<CastDraft, "costOptionId"> | null,
): CastCostOption | undefined {
  if (!draft?.costOptionId || !offer.costOptions) return undefined;
  return offer.costOptions.find((opt) => opt.id === draft.costOptionId);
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
    const match = offer.kickerOptions.find(
      (opt) =>
        opt.index === draft.kicker?.index && opt.times === draft.kicker?.times,
    );
    if (match) return match.targets;
  }
  return offer.targets;
}

/** Resolve the effective cost string and pay sources for the current draft variant. */
export function effectiveCastVariant(
  offer: CastOffer,
  draft: Pick<CastDraft, "chosenX" | "kicker" | "costOptionId"> | null,
): { cost: string; paySources: readonly string[] } {
  const costOpt = selectedCostOption(offer, draft);
  if (costOpt) return { cost: costOpt.cost, paySources: costOpt.paySources };
  if (draft?.chosenX !== undefined && offer.xChoices) {
    const match = offer.xChoices.find((choice) => choice.x === draft.chosenX);
    if (match) return { cost: match.cost, paySources: match.paySources };
  }
  if (draft?.kicker && offer.kickerOptions) {
    const match = offer.kickerOptions.find(
      (opt) =>
        opt.index === draft.kicker?.index && opt.times === draft.kicker?.times,
    );
    if (match) return { cost: match.cost, paySources: match.paySources };
  }
  return { cost: offer.cost, paySources: offer.paySources };
}

/** The targets a draft will be asked for, in printed order. */
export function castSteps(
  offer: CastOffer,
  modes: readonly number[],
  draft?: Pick<CastDraft, "chosenX" | "kicker" | "costOptionId"> & Partial<Pick<CastDraft, "targets">>,
): CastTargetStep[] {
  if (offer.divide) return [];
  if (offer.modes)
    return offer.modes.flatMap((entry) =>
      modes.includes(entry.mode) && entry.targets !== null
        ? [
            {
              ask: entry.ask ?? ASK,
              targets: entry.targets,
              of: { kind: "mode" as const, mode: entry.mode },
            },
          ]
        : [],
    );
  const variant = selectedCostOption(offer, draft);
  const activeSlots = variant ? variant.slots : offer.slots;
  if (activeSlots) {
    const tuples = activeSlots[0]?.tuples;
    return activeSlots.map((slot, index) => ({
      ask: slot.ask,
      targets: tuples?.length ? slot.targets.filter(target => tuples.some(row =>
        row.length === activeSlots.length && row.every((candidate, j) => {
          const pick = j === index ? target : draft?.targets?.[j];
          return j > index || !pick || castTargetKey(pick) === castTargetKey(candidate);
        }))) : slot.targets,
      of: { kind: "slot" as const, slot: index },
    }));
  }
  const targets = effectiveTargets(offer, draft);
  return targets === null
    ? []
    : [{ ask: ASK, targets, of: null }];
}

const offered = (targets: readonly CastTarget[], target: CastTarget) =>
  targets.some((entry) => castTargetKey(entry) === castTargetKey(target));

/** What is sent for a finished draft. A null payment leaves paying to the game. */
export function castAction(
  offer: CastOffer,
  draft: CastDraft,
): MatchActionCommand {
  const steps = castSteps(offer, draft.modes, draft);
  const costOpt = selectedCostOption(offer, draft);
  const hybridChoices = costOpt ? costOpt.hybridChoices
    : draft.chosenX !== undefined ? offer.xChoices?.find(x => x.x === draft.chosenX)?.hybridChoices
    : draft.kicker ? offer.kickerOptions?.find(k =>
        k.index === draft.kicker?.index && k.times === draft.kicker.times)?.hybridChoices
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
    payment: null,
    resources: activeResources,
    ...(costOpt?.face && { face: costOpt.face }),
    ...(costOpt?.adventure && { adventure: true }),
    ...(costOpt?.useAlternative && { useAlternative: true }),
    ...(hybridChoices?.length && { hybridChoices }),
  };
  if (offer.modes)
    return {
      ...resources,
      // Modes go in printed order, each with the target chosen for it.
      modes: offer.modes.flatMap((entry) => {
        if (!draft.modes.includes(entry.mode)) return [];
        const at = steps.findIndex(
          (step) => step.of?.kind === "mode" && step.of.mode === entry.mode,
        );
        return [{ mode: entry.mode, target: draft.targets[at] ?? null }];
      }),
    };
  const activeSlots = costOpt ? costOpt.slots : offer.slots;
  if (activeSlots) {
    const chosen = draft.targets.flatMap((target) => (target ? [target] : []));
    const useSlots = costOpt?.slots ? Boolean(costOpt.useSlotTargets) : Boolean(offer.useSlotTargets);
    return useSlots
      ? {
          ...resources,
          slotTargets: chosen.map((target) => [target]),
        }
      : {
          ...resources,
          fixedTargets: chosen,
        };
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
    return {
      ...resources,
      target,
      ...(draft.chosenX !== undefined ? { chosenX: String(draft.chosenX) } : {}),
      ...(draft.kicker
        ? {
            additional: [
              { index: draft.kicker.index, times: String(draft.kicker.times) },
            ],
          }
        : {}),
    };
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

const settle = (offer: CastOffer, draft: CastDraft): CastStep =>
  offer.payment === "paused"
    ? { kind: "draft", draft: { ...draft, stage: "payment" } }
    : submit(offer, draft);

/** Go on to the first target, or finish when nothing is targeted. */
function toTargets(offer: CastOffer, draft: CastDraft): CastStep {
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
    const open = offer.modes.filter((mode) => !mode.unavailableReason).length;
    return open >= modeCount(offer)
      ? { kind: "draft", draft: { ...draft, stage: "mode" } }
      : IGNORED;
  }
  if (offer.divide)
    return offer.divide.targets.length > 0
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
  if (offer.xChoices && offer.xChoices.length > 0) {
    const defaultX = offer.xChoices[offer.xChoices.length - 1]!.x;
    return {
      kind: "draft",
      draft: { ...draft, stage: "choose-x", chosenX: defaultX },
    };
  }
  if (offer.kickerOptions && offer.kickerOptions.length > 0) {
    return {
      kind: "draft",
      draft: { ...draft, stage: "kicker" },
    };
  }
  if (offer.costOptions && offer.costOptions.length > 0) {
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
    draft.stage !== "cost-option" ||
    !offer.costOptions.some((opt) => opt.id === optionId)
  ) {
    return IGNORED;
  }
  const opt = offer.costOptions.find(o => o.id === optionId)!;
  if (opt.candidates?.length) {
    if (!opt.resources.length || opt.resources.length > opt.candidates.length) return IGNORED;
    return { kind: "draft", draft: { ...draft, costOptionId: optionId, selectedResources: [] } };
  }
  const { selectedResources: _previous, ...reset } = draft;
  return afterCastOptions(offer, { ...reset, costOptionId: optionId });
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
  if (
    !offer?.xChoices ||
    draft.stage !== "choose-x" ||
    !offer.xChoices.some((choice) => choice.x === x)
  ) {
    return IGNORED;
  }
  const next: CastDraft = { ...draft, chosenX: x };
  if (offer.kickerOptions && offer.kickerOptions.length > 0) {
    return { kind: "draft", draft: { ...next, stage: "kicker" } };
  }
  return afterCastOptions(offer, next);
}

/** Choose whether to pay kicker (null = unkicked, `{ index, times }` = kicked). */
export function chooseCastKicker(
  offers: readonly CastOffer[],
  draft: CastDraft,
  selection: { index: number; times: number } | null,
): CastStep {
  const offer = offerFor(offers, draft.source);
  if (!offer?.kickerOptions || draft.stage !== "kicker") return IGNORED;
  if (
    selection !== null &&
    !offer.kickerOptions.some(
      (opt) => opt.index === selection.index && opt.times === selection.times,
    )
  ) {
    return IGNORED;
  }
  return afterCastOptions(offer, { ...draft, kicker: selection });
}

/** When editing a cast, a retained target follows its mode, never its slot. */
function changeModes(offer: CastOffer, draft: CastDraft, modes: number[]): CastDraft {
  if (!draft.targets.length) return { ...draft, modes };
  const previous = castSteps(offer, draft.modes);
  const targets = castSteps(offer, modes).map(({ of }) => {
    if (of?.kind !== "mode") return null;
    const index = previous.findIndex((step) =>
      step.of?.kind === "mode" && step.of.mode === of.mode);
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
): CastStep {
  const offer = offerFor(offers, draft.source);
  const chosen = offer ? modeOf(offer, mode) : undefined;
  if (!offer || !chosen || draft.stage !== "mode" || chosen.unavailableReason)
    return IGNORED;
  if (modeCount(offer) === 1)
    return toTargets(offer, changeModes(offer, draft, [mode]));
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
  return offer ? (castSteps(offer, draft.modes, draft)[draft.step] ?? null) : null;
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
  (draft.step > 0 ||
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
  if (draft.step > 0) {
    return { kind: "draft", draft: { ...draft, step: draft.step - 1 } };
  }
  if (draft.modes.length > 0) {
    return { kind: "draft", draft: { ...draft, stage: "mode" } };
  }
  if (draft.costOptionId !== undefined) {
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
export const sharedOut = (draft: CastDraft): number =>
  draft.shares.reduce((total, share) => total + share.amount, 0);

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
        share.amount > division.minimum,
    );
}

const divisionOf = (
  offers: readonly CastOffer[],
  draft: CastDraft | null,
): CastDivision | null =>
  draft?.stage === "divide"
    ? (offerFor(offers, draft.source)?.divide ?? null)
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
  return (
    sharedOut(draft) < division.total ||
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
  const left = division.total - sharedOut(draft);
  if (left > 0) {
    const initial = Math.min(left, division.minimum);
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
          share === from ? { ...share, amount: share.amount - 1 } : share,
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
  return Boolean(division && share && share.amount > 0);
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
    sharedOut(draft) < division.total ||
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
  if (change === -1 && current && current.amount - 1 < division.minimum) {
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
    change === 1 && sharedOut(draft) >= division.total
      ? donor(division, draft.shares, target)
      : undefined;
  return {
    kind: "draft",
    draft: {
      ...draft,
      shares: draft.shares.map((share) =>
        castTargetKey(share.target) === castTargetKey(target)
          ? { ...share, amount: share.amount + change }
          : share === from
            ? { ...share, amount: share.amount - 1 }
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
  return Boolean(
    division &&
    draft &&
    draft.shares.length >= 1 &&
    draft.shares.length <= division.most &&
    draft.shares.every((share) => share.amount >= division.minimum) &&
    sharedOut(draft) === division.total,
  );
}

/** Confirm a finished division: it is cast unless the game pauses for payment. */
export function confirmShares(
  offers: readonly CastOffer[],
  draft: CastDraft,
): CastStep {
  const offer = offerFor(offers, draft.source);
  return offer && canConfirmShares(offers, draft)
    ? settle(offer, draft)
    : IGNORED;
}

/** Pay for a paused draft. Only a draft waiting for payment can be paid. */
export function payCast(
  offers: readonly CastOffer[],
  draft: CastDraft,
): CastStep {
  const offer = offerFor(offers, draft.source);
  return draft.stage === "payment" && offer ? submit(offer, draft) : IGNORED;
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
  if (offer.modes && !["mode", "choose-x", "kicker", "cost-option"].includes(draft.stage) && draft.modes.length === 0)
    return null;
  for (const chosen of draft.modes) {
    const mode = modeOf(offer, chosen);
    if (!mode || mode.unavailableReason) return null;
  }
  if (draft.modes.length > modeCount(offer)) return null;
  if (Boolean(offer.divide) !== (draft.stage === "divide" || hasShares(draft)))
    return null;
  if (offer.divide) {
    const division = offer.divide;
    if (
      draft.shares.length > division.most ||
      sharedOut(draft) > division.total ||
      draft.shares.some((share) => !offered(division.targets, share.target))
    )
      return null;
    return draft;
  }
  if (draft.stage === "choose-x") {
    return offer.xChoices?.length ? draft : null;
  }
  if (draft.stage === "kicker") {
    return offer.kickerOptions?.length ? draft : null;
  }
  if (draft.stage === "cost-option") {
    return offer.costOptions?.length ? draft : null;
  }
  if (draft.chosenX !== undefined) {
    if (!offer.xChoices?.some((choice) => choice.x === draft.chosenX)) {
      return null;
    }
  }
  if (draft.costOptionId !== undefined) {
    if (!offer.costOptions?.some((opt) => opt.id === draft.costOptionId)) {
      return null;
    }
  }
  if (draft.kicker) {
    if (
      !offer.kickerOptions?.some(
        (opt) =>
          opt.index === draft.kicker?.index &&
          opt.times === draft.kicker?.times,
      )
    ) {
      return null;
    }
  }
  if (draft.stage === "mode") return draft;
  const steps = castSteps(offer, draft.modes, draft);
  if (steps.length !== draft.targets.length) return null;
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
      hybridChoices: offer.hybridChoices,
      targets: offer.targets ?? null,
      ...(offer.slots?.length ? { slots: offer.slots } : {}),
      ...(offer.useSlotTargets ? { useSlotTargets: true } : {}),
      ...(offer.resources?.length ? { resources: offer.resources } : {}),
      ...(offer.modes
        ? {
            modes: offer.modes.map((m) => ({
              mode: m.mode,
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
              label: opt.label,
              cost: opt.cost,
              face: opt.face,
              adventure: opt.adventure,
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
