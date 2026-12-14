import {
  DEFAULT_MATCH_CONTROLS,
  inferEventCode,
  isControlModifierChord,
  matchActionBinding,
  type MatchControlsConfig,
} from "./controls";

/**
 * MTGO-grade priority shortcuts, Yield / Auto-Pass state machine, Full Control
 * toggle, and hover-cast Auto-Tap mana preview.
 */

export type YieldMode = "none" | "smart_eot" | "hard_eot";

export interface PriorityShortcutState {
  readonly yieldMode: YieldMode;
  readonly fullControl: boolean;
  readonly holdFullControlOnce: boolean;
  readonly alwaysYieldSources: ReadonlySet<string>;
  readonly stops: ReadonlySet<string>;
}

export function createInitialPriorityState(): PriorityShortcutState {
  return {
    yieldMode: "none",
    fullControl: false,
    holdFullControlOnce: false,
    alwaysYieldSources: new Set<string>(),
    stops: new Set<string>(),
  };
}

export type PriorityShortcutCommand =
  | { readonly kind: "pass_or_resolve" }
  | { readonly kind: "toggle_smart_yield_eot" }
  | { readonly kind: "toggle_hard_yield_eot" }
  | { readonly kind: "toggle_full_control" }
  | { readonly kind: "arm_full_control_once" }
  | { readonly kind: "undo_mana" }
  | { readonly kind: "cancel_yields" };

export interface KeyboardEventLike {
  readonly key: string;
  readonly code?: string;
  readonly ctrlKey: boolean;
  readonly shiftKey: boolean;
  readonly altKey: boolean;
  readonly metaKey: boolean;
  readonly repeat?: boolean;
  readonly target?:
    | EventTarget
    | {
        readonly tagName?: string;
        readonly isContentEditable?: boolean;
        readonly closest?: (selector: string) => unknown;
      }
    | null;
}

const INTERACTIVE_SELECTOR =
  'button, a, [role="button"], [role="link"], [role="menuitem"], [role="option"], [role="tab"], [role="checkbox"], [role="radio"], [role="switch"], [role="slider"], [role="combobox"], [role="listbox"], [role="log"]';

export function isEditableTarget(
  target: KeyboardEventLike["target"],
): boolean {
  if (!target || typeof target !== "object") return false;
  const candidate = target as {
    readonly tagName?: unknown;
    readonly isContentEditable?: unknown;
  };
  if (candidate.isContentEditable === true) return true;
  const tag =
    typeof candidate.tagName === "string"
      ? candidate.tagName.toUpperCase()
      : "";
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
}

export function isInteractiveTarget(
  target: KeyboardEventLike["target"],
): boolean {
  if (!target || typeof target !== "object") return false;
  const candidate = target as {
    readonly tagName?: unknown;
    readonly closest?: unknown;
  };
  const tag =
    typeof candidate.tagName === "string"
      ? candidate.tagName.toUpperCase()
      : "";
  if (tag === "BUTTON" || tag === "A") return true;
  if (typeof candidate.closest === "function") {
    return Boolean(
      (candidate.closest as (selector: string) => unknown)(INTERACTIVE_SELECTOR),
    );
  }
  return false;
}

const PRIORITY_COMMAND_ORDER: readonly PriorityShortcutCommand["kind"][] = [
  "toggle_hard_yield_eot",
  "toggle_smart_yield_eot",
  "toggle_full_control",
  "arm_full_control_once",
  "pass_or_resolve",
  "undo_mana",
  "cancel_yields",
];

/**
 * Resolves a standalone Control or Control+Shift release chord against the
 * player's configured gameplay bindings.
 */
export function resolveControlChordCommand(
  controls: MatchControlsConfig,
  shiftSeen: boolean,
): PriorityShortcutCommand | null {
  for (const kind of PRIORITY_COMMAND_ORDER) {
    const binding = controls.bindings[kind].keyboard;
    if (!isControlModifierChord(binding)) continue;
    if (Boolean(binding?.shift) === shiftSeen) {
      return { kind };
    }
  }
  return null;
}

/**
 * Translates a match table keyboard event into a deterministic priority command
 * using the player's configured in-game controls. Ignores keystrokes inside
 * editable inputs, key repeats, and Space/Enter on focused interactive UI controls.
 */
export function resolvePriorityShortcut(
  event: KeyboardEventLike,
  options: {
    readonly modalOpen?: boolean;
    readonly controls?: MatchControlsConfig;
  } = {},
): PriorityShortcutCommand | null {
  if (options.modalOpen || event.repeat || isEditableTarget(event.target)) {
    return null;
  }
  const controls = options.controls ?? DEFAULT_MATCH_CONTROLS;
  const eventCode = inferEventCode(event);

  for (const kind of PRIORITY_COMMAND_ORDER) {
    const entry = controls.bindings[kind];
    if (!matchActionBinding(event, entry)) continue;
    if (
      kind === "pass_or_resolve" &&
      (eventCode === "Space" || eventCode === "Enter") &&
      isInteractiveTarget(event.target)
    ) {
      return null;
    }
    return { kind };
  }
  return null;
}

export function applyPriorityShortcut(
  state: PriorityShortcutState,
  command: PriorityShortcutCommand,
): PriorityShortcutState {
  switch (command.kind) {
    case "toggle_smart_yield_eot":
      return {
        ...state,
        yieldMode: state.yieldMode === "smart_eot" ? "none" : "smart_eot",
        fullControl: state.yieldMode === "smart_eot" ? state.fullControl : false,
      };
    case "toggle_hard_yield_eot":
      return {
        ...state,
        yieldMode: state.yieldMode === "hard_eot" ? "none" : "hard_eot",
        fullControl: state.yieldMode === "hard_eot" ? state.fullControl : false,
      };
    case "toggle_full_control":
      return {
        ...state,
        fullControl: !state.fullControl,
        holdFullControlOnce: false,
        yieldMode: !state.fullControl ? "none" : state.yieldMode,
      };
    case "arm_full_control_once":
      return {
        ...state,
        holdFullControlOnce: true,
        yieldMode: "none",
      };
    case "cancel_yields":
      return {
        ...state,
        yieldMode: "none",
        holdFullControlOnce: false,
      };
    case "pass_or_resolve":
      return state.holdFullControlOnce
        ? { ...state, holdFullControlOnce: false }
        : state;
    case "undo_mana":
      return state;
  }
}

export function toggleAlwaysYieldSource(
  state: PriorityShortcutState,
  sourceKey: string,
): PriorityShortcutState {
  const next = new Set(state.alwaysYieldSources);
  if (next.has(sourceKey)) next.delete(sourceKey);
  else next.add(sourceKey);
  return { ...state, alwaysYieldSources: next };
}

export function togglePhaseStop(
  state: PriorityShortcutState,
  stopKey: string,
): PriorityShortcutState {
  const next = new Set(state.stops);
  if (next.has(stopKey)) next.delete(stopKey);
  else next.add(stopKey);
  return { ...state, stops: next };
}

export function resetYieldsOnNewTurn(
  state: PriorityShortcutState,
): PriorityShortcutState {
  if (state.yieldMode === "none" && !state.holdFullControlOnce) return state;
  return {
    ...state,
    yieldMode: "none",
    holdFullControlOnce: false,
  };
}

export interface AutoPassContext {
  readonly hasPriority: boolean;
  /** Only an explicit negative from this priority window permits implicit passing. */
  readonly hasPriorityAction?: boolean | undefined;
  readonly stackTopSourceKey: string | null;
  readonly opponentActedOnStack: boolean;
  readonly blockersRequired: boolean;
  readonly mandatoryChoicePending: boolean;
  readonly currentPhaseKey?: string | null;
  readonly currentStepKey?: string | null;
}

/**
 * Decides whether the client should automatically emit a Pass Priority action.
 * Never auto-passes during Full Control, mandatory choices, blocker declaration,
 * or on a phase/step where the player has armed a stop (unless Hard Yield).
 */
export function shouldAutoPassPriority(
  state: PriorityShortcutState,
  context: AutoPassContext,
): boolean {
  if (!context.hasPriority) return false;
  if (context.mandatoryChoicePending || context.blockersRequired) return false;
  if (state.fullControl || state.holdFullControlOnce) return false;

  if (state.yieldMode === "hard_eot") return true;
  if (
    (context.currentPhaseKey && state.stops.has(context.currentPhaseKey)) ||
    (context.currentStepKey && state.stops.has(context.currentStepKey))
  ) {
    return false;
  }
  if (context.hasPriorityAction === false) return true;
  if (state.yieldMode === "smart_eot") return !context.opponentActedOnStack;
  return context.stackTopSourceKey !== null && state.alwaysYieldSources.has(context.stackTopSourceKey);
}

export type ManaColor = "W" | "U" | "B" | "R" | "G" | "C";

export interface ManaSourceCandidate {
  readonly id: string;
  readonly produces: readonly ManaColor[];
  readonly isTapped: boolean;
  readonly isBasicLand: boolean;
  readonly hasUtilityAbility?: boolean;
  readonly paysLife?: boolean;
}

export interface ManaCostRequirement {
  readonly colored: Readonly<Partial<Record<ManaColor, number>>>;
  readonly generic: number;
}

export interface AutoTapPreviewResult {
  readonly canPay: boolean;
  readonly tappedIds: readonly string[];
  readonly remainingUnpaid: number;
}

function sanitizeCount(value: number | undefined): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 0;
  return Math.max(0, Math.floor(value));
}

/**
 * Deterministic hover-cast Auto-Tap mana preview using an exact minimum-penalty
 * backtracking solver for colored pips so overlapping dual/utility mana bases
 * never suffer greedy false-negatives.
 */
export function previewAutoTapMana(
  sources: readonly ManaSourceCandidate[],
  cost: ManaCostRequirement,
): AutoTapPreviewResult {
  const normalized = sources
    .filter((s) => !s.isTapped)
    .map((s) => {
      const uniqueProduces = Array.from(new Set(s.produces));
      let penalty = uniqueProduces.length * 10;
      if (!s.isBasicLand) penalty += 5;
      if (s.hasUtilityAbility) penalty += 20;
      if (s.paysLife) penalty += 40;
      return {
        id: s.id,
        produces: uniqueProduces,
        penalty,
      };
    })
    .filter((s) => s.produces.length > 0)
    .sort((a, b) => a.penalty - b.penalty || a.id.localeCompare(b.id));

  const coloredPips: ManaColor[] = [];
  for (const color of ["W", "U", "B", "R", "G", "C"] as const) {
    const count = sanitizeCount(cost.colored[color]);
    for (let i = 0; i < count; i += 1) {
      coloredPips.push(color);
    }
  }
  const genericNeeded = sanitizeCount(cost.generic);

  // Order colored pips by fewest candidate sources first to prune search immediately.
  coloredPips.sort((a, b) => {
    const countA = normalized.filter((s) => s.produces.includes(a)).length;
    const countB = normalized.filter((s) => s.produces.includes(b)).length;
    return countA - countB || a.localeCompare(b);
  });

  const candidatesPerPip = coloredPips.map((color) =>
    normalized
      .map((s, idx) => (s.produces.includes(color) ? idx : -1))
      .filter((idx) => idx >= 0),
  );

  // Precompute optimistic suffix lower-bound penalty for remaining pips so branch-and-bound prunes immediately.
  const minRemainingPenalty = new Array<number>(coloredPips.length + 1).fill(0);
  for (let i = coloredPips.length - 1; i >= 0; i -= 1) {
    const firstCand = candidatesPerPip[i]![0];
    const minPipPenalty = firstCand !== undefined ? normalized[firstCand]!.penalty : 0;
    minRemainingPenalty[i] = minRemainingPenalty[i + 1]! + minPipPenalty;
  }

  // Exact minimum-penalty solver over colored pips with suffix lower-bound pruning,
  // symmetry breaking for identical consecutive colors, and a hard node cap (<1ms on hover).
  const MAX_SEARCH_NODES = 4096;
  let visitedNodes = 0;
  const used = new Array<boolean>(normalized.length).fill(false);
  const currentAssignment: number[] = [];
  let bestFullAssignment: number[] | null = null;
  let bestFullPenalty = Number.POSITIVE_INFINITY;
  let bestPartialAssignment: number[] = [];
  let bestPartialPenalty = Number.POSITIVE_INFINITY;

  const search = (
    pipIndex: number,
    penaltySoFar: number,
    matchedCount: number,
    prevChosenSrcIdx: number,
  ): void => {
    if (visitedNodes >= MAX_SEARCH_NODES) return;
    visitedNodes += 1;

    if (pipIndex === coloredPips.length) {
      if (matchedCount === coloredPips.length) {
        if (penaltySoFar < bestFullPenalty) {
          bestFullPenalty = penaltySoFar;
          bestFullAssignment = [...currentAssignment];
        }
      } else if (
        matchedCount > bestPartialAssignment.length ||
        (matchedCount === bestPartialAssignment.length &&
          penaltySoFar < bestPartialPenalty)
      ) {
        bestPartialPenalty = penaltySoFar;
        bestPartialAssignment = [...currentAssignment];
      }
      return;
    }

    // Prune whenever even the optimistic lower bound for remaining pips cannot beat bestFullPenalty.
    const remainingPips = coloredPips.length - pipIndex;
    if (
      bestFullAssignment !== null &&
      matchedCount + remainingPips === coloredPips.length &&
      penaltySoFar + minRemainingPenalty[pipIndex]! >= bestFullPenalty
    ) {
      return;
    }

    const sameColorAsPrev =
      pipIndex > 0 &&
      coloredPips[pipIndex] === coloredPips[pipIndex - 1] &&
      prevChosenSrcIdx >= 0;

    const candidates = candidatesPerPip[pipIndex]!;
    let triedAny = false;
    for (const srcIdx of candidates) {
      if (used[srcIdx]) continue;
      if (sameColorAsPrev && srcIdx <= prevChosenSrcIdx) continue;
      triedAny = true;
      used[srcIdx] = true;
      currentAssignment.push(srcIdx);
      search(
        pipIndex + 1,
        penaltySoFar + normalized[srcIdx]!.penalty,
        matchedCount + 1,
        srcIdx,
      );
      currentAssignment.pop();
      used[srcIdx] = false;
      if (visitedNodes >= MAX_SEARCH_NODES) return;
    }

    // Only explore skipping this pip if no full solution exists yet.
    if (!triedAny && bestFullAssignment === null) {
      search(pipIndex + 1, penaltySoFar, matchedCount, -1);
    }
  };

  search(0, 0, 0, -1);

  const chosenIndices =
    bestFullAssignment !== null ? bestFullAssignment : bestPartialAssignment;
  const coloredUnpaid = coloredPips.length - chosenIndices.length;

  const usedSet = new Set<number>(chosenIndices);
  const tappedIds = chosenIndices.map((idx) => normalized[idx]!.id);

  let remainingGeneric = genericNeeded;
  for (let idx = 0; idx < normalized.length && remainingGeneric > 0; idx += 1) {
    if (usedSet.has(idx)) continue;
    usedSet.add(idx);
    tappedIds.push(normalized[idx]!.id);
    remainingGeneric -= 1;
  }

  const totalUnpaid = coloredUnpaid + remainingGeneric;
  return {
    canPay: totalUnpaid === 0,
    tappedIds,
    remainingUnpaid: totalUnpaid,
  };
}
