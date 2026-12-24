import { targetRoute, targetGroupLabel } from "../../match/cast-draft";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { controlMotion } from "@spellwake/ui/motion";
import { OriginalCardFace } from "@spellwake/ui";
import type {
  PlayerDecision,
  PlayerDecisionProbeRequest,
} from "@spellwake/application-contracts";
import { availableBattlefieldManaSources } from "../../match/action-wiring";
import { promptObjectsReply } from "../../match/decision-drafts";
import { followDecisionRead } from "../../match/decision-read";
import { reachableTarget } from "./use-table-choice";
import { decisionMana } from "../../match/decision-mana";
import { anchorOf, CastAllocation, CastAmount, CastPrice, CastOptions, castMarks } from "./CastSteps";
import { DraftCards } from "./DecisionCard";
import { DecisionChoiceRows, RulesText, type StageChoice } from "./DecisionStage";
import * as hud from "./match-hud.css";
import {
  adjustShare,
  setShareAmount,
  beginCast,
  canAddShare,
  canConfirmModes,
  canConfirmShares,
  canShareMinus,
  canSharePlus,
  castAction,
  castSteps,
  castGroupProgress,
  finishCastGroup,
  castDivision,
  castTargetKey,
  castTargets,
  chooseCastCostOption,
  castOptionsAt,
  chooseCastResource,
  selectedCostOption,
  confirmCastResources,
  chooseCastKicker,
  chooseCastMode,
  chooseCastTarget,
  chooseCastX,
  castXChoices,
  selectCastX,
  castCostQuote,
  selectCastPrice,
  confirmCastModes,
  confirmShares,
  effectiveCastVariant,
  immediateSpell,
  kickerChoices,
  kickerId,
  modeCount,
  needsTargetStepProbe,
  offerFor,
  payCast,
  paymentSegments, quotedModeLabel,
  modifierChoices,
  reconcileCast,
  resolutionCastReply,
  resolutionDecisionToCastOffer,
  resolutionManaChoices,
  sharedOut,
  toggleResolutionManaChoice,
  toggleShare,
  type CastDraft,
  type CastOffer,
  type CastStep,
  type CastTarget,
  type TargetStepProbe,
} from "../../match/cast-draft";
import type { ReadyMatch } from "../../match/match-sources";
import type {
  PrintedModeRegion,
  PrintedModes,
} from "../../match/printed-modes";
import { useAnchors } from "./anchors";
import {
  buildCurvedArrow,
  resolveAnchorTargetPoint,
  type CurvedArrowGeom,
} from "./arrows";
import { TargetArrows } from "./TargetArrows";
import type { CardMark, CombatUi, SeatMark } from "./combat";
import type { DamagePill } from "./damage";
import {
  STACK_CARD as FACE,
  pendingInView,
  remainingPaymentSources,
  submittedSpell,
  type CastOrigin,
  type PendingSpell,
} from "../../match/stack-layout";
import { useStackColumn } from "./stack";
import { manaSymbols } from "../../match/seat-counters";
import { currentObject, manaLotChoices, paymentOffer, paymentPreviewSources } from "../../match/automatic-payment";
import * as s from "./match-table.css";

export interface Casting {
  panel?: ReactElement;
  /** The draft's marks and actions, while one waits for the player. */
  ui: CombatUi | null;
  /** Hand cards the game offers to cast, rimmed as playable. */
  playable: ReadonlySet<string>;
  /** Start casting a card. False when the game does not offer it. */
  begin: (handle: string) => boolean;
  /** Cancel the active cast draft and return to normal play. */
  cancel: () => void;
  /** Players the waiting spell may be given, or has been given, chosen by their portrait. */
  targetSeats: ReadonlySet<string>;
  chooseSeat: (seatId: string) => void;
  /** Spells on the stack the waiting spell may target, chosen on the pile. */
  stackTargets: ReadonlySet<string>;
  chooseStack: (handle: string) => void;
  /** The card handle currently lifted out of hand into an active cast draft, if any. */
  activeSource: string | null;
  /** Submitted spell awaiting the authoritative view, including during mana taps. */
  pending: PendingSpell | null;
  /** Targets already locked in during targeting or divided damage assignment. */
  lockedTargets: readonly CastTarget[];
  /** True while the player still needs to select a target or assign remaining divided damage. */
  showCursorArrow: boolean;
  /**
   * The spell being cast on its own complete face, unified across every cast
   * mechanic (single-target, multi-target, modal, divided, or payment pause).
   */
  sourceFace: CastSourceView | null;
  prompt:
    | {
        kind: "target";
        text: string;
      }
    | { kind: "payment"; cost: string }
    | null;
  /** A modal or kicker spell waiting for its options. */
  modeChoice: ModeChoiceView | null;
  controls: ReactElement | null;
  /** A divided spell's amounts, one beside each chosen target. */
  pills: readonly DamagePill[];
  /** A divided spell's shares are being sent after its cast. */
  dividing: boolean;
}

/** Any spell's card face for center-stage casting, with optional printed mode/slot regions. */
function routedFace(face: CastFace | null, choice?: CastOffer["costOptions"], id?: string): CastFace | null {
  const route = id && choice?.find(option => option.id === id);
  return face && route && (route.face || route.adventure) ? { ...face, tag: route.face === "prepare" ? "Prepared" : route.label } : face;
}

export interface CastFace {
  name: string;
  tag?: string;
  src?: string | undefined;
  rulesText?: string | undefined;
  printed?: PrintedModes | null | undefined;
}
export interface ModeChoiceView {
  cards?: readonly { id: string; face: CastFace }[];
  title?: string | undefined;
  face: CastFace | null;
  modes: readonly StageChoice[];
  count: number;
  selected: readonly string[];
  focusId: string | undefined;
  onChoose: (mode: string) => void;
  onRemove?: ((mode: string) => void) | undefined;
  next: { enabled: boolean; onActivate: () => void } | null;
  onBack?: () => void;
  onCancel: () => void;
}
export interface CastSourceView {
  source: string;
  choices?: ReactElement;
  /** Keep the same mounted face while a mana command rotates opaque handles. */
  submittedFrom?: string;
  face: CastFace;
  highlights: readonly {
    id: string;
    region: PrintedModeRegion;
    tone: "available" | "selected" | "earlier";
  }[];
  /** A line from a sentence to what was chosen for it. */
  links: readonly { id: string; region: PrintedModeRegion; to: string }[];
}

const NONE: ReadonlySet<string> = new Set();
const NO_PILLS: readonly DamagePill[] = [];
/** The printed region a step's target belongs to, where the face is known. */
function regionOf(
  offer: CastOffer,
  face: CastFace,
  of: ReturnType<typeof castSteps>[number]["of"],
): PrintedModeRegion | undefined {
  if (!of || !face.printed) return undefined;
  const index =
    of.kind === "slot"
      ? of.slot
      : (offer.modes?.findIndex((mode) => mode.mode === of.mode) ?? -1);
  return face.printed.regions[index];
}

/**
 * Casting from hand, on the table itself: offered cards are rimmed, a modal
 * spell's modes are chosen beside its face, each thing it targets is chosen in
 * printed order with Back to the one before, a divided amount is shared out
 * beside its targets, and a cost the game pauses for shows Pay with Auto Pay.
 * The last choice sends the cast; a refusal puts the draft back exactly as it
 * was.
 */
export function useCasting(
  source: ReadyMatch,
  /** Nothing else is being declared, and the player may act. */
  free: boolean,
  /** A card's face artwork, text, and optional printed mode/slot regions. */
  castFace: (handle: string) => CastFace | null,
  /** What a target is called, for the names of its controls. */
  describe: (target: CastTarget) => string,
  /** True when a higher-priority modal (settings, inspect, pile browser, etc.) owns Escape. */
  escapeBlocked = false,
  decision?: PlayerDecision,
  interrupted = false,
): Casting {
  const { castOffers, sendAction, commandPending, commandError, snapshot } =
    source;
  const resolutionMana = useMemo(
    () =>
      decision
        ? resolutionManaChoices(availableBattlefieldManaSources(snapshot))
        : [],
    [decision, snapshot],
  );
  const resolutionSpec = useMemo(
    () =>
      decision
        ? resolutionDecisionToCastOffer(
            decision.domain,
            snapshot,
            castFace,
            resolutionMana,
          )
        : null,
    [decision, snapshot, castFace, resolutionMana],
  );
  const [resolutionTaps, setResolutionTaps] = useState<{
    decision: string;
    taps: readonly string[];
  } | null>(null);
  const activeResolutionTaps =
    decision && resolutionTaps?.decision === decision.decision
      ? resolutionTaps.taps
      : [];
  const offers = resolutionSpec
    ? [resolutionSpec.offer]
    : free
      ? (castOffers ?? [])
      : [];
  const offered = offers.map((entry) => entry.source).join("|");
  const lastMode = useRef<string | undefined>(undefined);
  const [draft, setDraft] = useState<CastDraft | null>(null);
  const focus = source.focusTargets;
  const activeOffer = draft && offerFor(offers, draft.source);
  const activePrice = activeOffer && draft && targetRoute(activeOffer, draft);
  const activeQuery = activePrice?.targetQuery;
  const activePriceOrigin = draft?.costOptionId
    ? source.priceOrigin?.(draft.source, draft.costOptionId)
    : undefined;
  const width = activePrice?.slots?.length;

  // Engine-owned target-step probe for constrained target slots (`requireEachOf`,
  // `distinctSlots`, linked target masks) — zero client set-cover or bipartite math.
  const [targetProbe, setTargetProbe] = useState<{
    key: string;
    result: TargetStepProbe | null;
  } | null>(null);
  const needsStepProbe = Boolean(
    draft &&
      draft.stage === "target" &&
      activePrice &&
      needsTargetStepProbe(activePrice) &&
      source.probeDecision,
  );
  const pickedForProbe = useMemo(() => {
    if (!draft) return [];
    if (draft.groups) return draft.groups.flat();
    return draft.targets
      .slice(0, draft.step)
      .filter((t): t is CastTarget => t !== null);
  }, [draft]);
  const targetProbeKey =
    needsStepProbe && draft
      ? JSON.stringify([
          snapshot.basis,
          snapshot.viewerSeatId,
          draft.source,
          draft.costOptionId,
          draft.chosenX,
          pickedForProbe,
        ])
      : null;
  useEffect(() => {
    if (!needsStepProbe || !draft || !source.probeDecision || !targetProbeKey) {
      return;
    }
    const req: PlayerDecisionProbeRequest = {
      kind: "target-step",
      viewerSeatId: snapshot.viewerSeatId,
      basis: snapshot.basis,
      requestId: crypto.randomUUID(),
      source: draft.source,
      ...(draft.costOptionId ? { costOptionId: draft.costOptionId } : {}),
      ...(draft.chosenX !== undefined ? { chosenX: draft.chosenX } : {}),
      picked: pickedForProbe,
    };
    return followDecisionRead(
      (signal) => source.probeDecision!(req, signal),
      (res) =>
        setTargetProbe({
          key: targetProbeKey,
          result: res?.kind === "target-step" ? res : null,
        }),
    );
  }, [
    needsStepProbe,
    draft,
    source.probeDecision,
    targetProbeKey,
    snapshot.basis,
    snapshot.viewerSeatId,
    pickedForProbe,
  ]);
  const liveTargetProbe =
    targetProbe && targetProbe.key === targetProbeKey ? targetProbe.result : null;

  // Immediate prompt-choice spell wrapper (`castingSource`).
  const promptSpell = decision
    ? immediateSpell(decision, snapshot.visibleObjects)
    : undefined;
  const resolutionImmediate: Partial<Casting> | null =
    decision && promptSpell && snapshot.turn
      ? (() => {
          const { handle } = promptSpell;
          const sf = {
            source: handle,
            highlights: [],
            links: [],
            face: castFace(handle) ?? promptSpell.face,
          };
          if (!promptSpell.offer) return { activeSource: handle, sourceFace: sf };
          const busy = commandPending || interrupted;
          const choose = (objects: string[]) => {
            if (!busy) {
              void sendAction({
                kind: "choose",
                decision: decision.decision,
                response: promptObjectsReply(objects),
              });
            }
          };
          return {
            activeSource: handle,
            sourceFace: sf,
            ui: {
              marks: new Map(),
              seatMarks: new Map(),
              lines: [],
              status: null,
              onCard: () => false,
              onSeat: () => false,
              primary: {
                label: "Cast",
                pending: busy,
                disabled: busy,
                onActivate: () => choose([handle]),
              },
              skip: {
                label: "Skip cast",
                pending: busy,
                onActivate: () => choose([]),
              },
              secondary: null,
            },
          };
        })()
      : null;
  useEffect(() => {
    if (!focus || !draft || activeQuery === undefined) return;
    const chosen = draft.targets.flatMap(t => t ? [[t]] : []);
    if (width && chosen.length < width) chosen.push([]);
    focus({
      query: activeQuery,
      groups: draft.groups ?? (chosen.length ? chosen : [[]]),
      ...(activePriceOrigin ? { price: activePriceOrigin } : {}),
    });
    return () => focus(null);
  }, [draft, activeQuery, activePriceOrigin, width, focus]);
  // Private edits belong to one authoritative revision. No undo sends a command.
  const edits = useRef<{ revision: string; values: CastDraft[] }>({ revision: "", values: [] });
  const revision = snapshot.throughEventSequence;
  const previous = edits.current.revision === revision ? edits.current.values.at(-1) : null;
  // While a cast is with the game: what to put back if it is refused.
  const [sent, setSent] = useState<{
    action: Extract<CastStep, { kind: "submit" }>["action"];
    origin: CastDraft | null;
    spell: PendingSpell | null;
    face: CastFace | null;
    view: ReadyMatch["snapshot"];
    settled: boolean;
  } | null>(null);
  // A divided spell's shares, owed to the game once it asks for them.
  const [owed, setOwed] = useState<NonNullable<
    Extract<CastStep, { kind: "submit" }>["division"]
  > | null>(null);

  useEffect(() => {
    if (!sent?.settled || commandPending) return;
    setDraft(commandError ? sent.origin : null);
    if (commandError) setOwed(null);
    setSent(null);
  }, [sent, commandPending, commandError]);
  // A draft the game no longer offers is dropped; nothing is chosen for it.
  useEffect(() => {
    if (sent) return;
    const kept = reconcileCast(offers, draft);
    if (kept !== draft) setDraft(kept);
    // `offered` and the offers' own contents stand for the list.
  }, [castOffers, offered, draft, sent]);

  // The game asks how a divided spell is shared once it is cast: the shares
  // already chosen answer it, so the player is not asked twice.
  const asked = owed
    ? snapshot.decisions.find(
        (entry) =>
          entry.domain.kind === "distribution" &&
          entry.domain.targets.length === owed.length &&
          owed.every((share) =>
            entry.domain.kind === "distribution"
              ? entry.domain.targets.some(
                  (target) =>
                    castTargetKey(target) === castTargetKey(share.target),
                )
              : false,
          ),
      )
    : undefined;
  const askedKey = asked?.decision ?? null;
  useLayoutEffect(() => {
    if (!askedKey || !owed || commandPending) return;
    setOwed(null);
    void sendAction({
      kind: "choose",
      decision: askedKey,
      response: { kind: "distribution", allocations: [...owed] },
    });
    // Sent once for each question.
  }, [askedKey, commandPending]);
  // Shares the game never asked for are not kept once the player may act again.
  useEffect(() => {
    if (owed && free && !sent && !commandPending) setOwed(null);
  }, [owed, free, sent, commandPending]);

  const payer = snapshot.players.find(seat => seat.seatId === snapshot.viewerSeatId);
  const apply = (step: CastStep, origin: CastDraft | null): boolean => {
    if (step.kind === "ignored") return false;
    if (step.kind === "submit" && decision && resolutionSpec) {
      const selectedTaps = activeResolutionTaps.flatMap(
        (id) => resolutionMana.find((m) => m.id === id) ?? [],
      );
      const reply = resolutionCastReply(
        decision.domain,
        resolutionSpec.offer,
        step.draft,
        resolutionSpec.routes,
        snapshot,
        selectedTaps,
      );
      if (!origin || edits.current.revision !== revision) {
        edits.current = { revision, values: [] };
      }
      setDraft(null);
      setResolutionTaps(null);
      void sendAction({ kind: "choose", decision: decision.decision, response: reply });
      return true;
    }
    if (step.kind === "submit" && payer?.manaLots?.length) {
      const price = paymentOffer(snapshot, step.action);
      // A fully floated payment can bind the exact current lot IDs. A sequence
      // of new mana activations would need a fresh payment offer.
      if (price?.payment && !price.paySources?.length && "payment" in step.action) {
        const lots = manaLotChoices(payer, price.payment, step.draft.fromLots);
        if (lots.length && origin?.stage !== "payment") {
          return apply({ kind: "draft", draft: { ...step.draft, stage: "payment" } }, origin);
        }
        if (origin?.fromLots && Object.keys(origin.fromLots).length) {
          if (Object.keys(origin.fromLots).some(id => !lots.some(lot => String(lot.id) === id)))
            return false;
          step = { ...step, action: { ...step.action, payment: { ...price.payment, fromLots: origin.fromLots } } };
        }
      }
    }
    if (!origin || edits.current.revision !== revision) edits.current = { revision, values: [] };
    if (origin && step.kind === "draft") edits.current.values.push(origin);
    setDraft(step.draft);
    if (step.kind === "submit") {
      const object = snapshot.visibleObjects.find(
        (entry) => entry.handle === step.draft.source,
      );
      const offeredSpell = offerFor(offers, step.draft.source);
      const spell =
        object && offeredSpell
          ? submittedSpell(
              step.draft,
              offeredSpell,
              object,
              snapshot.viewerSeatId,
              !origin,
            )
          : null;
      setSent({
        action: step.action, origin, spell, view: snapshot, settled: false,
        face: routedFace(castFace(step.draft.source), offeredSpell?.costOptions, step.draft.costOptionId),
      });
      setOwed(step.division ?? null);
      void sendAction(step.action).finally(() =>
        setSent((current) => current && { ...current, settled: true }),
      );
    }
    return true;
  };

  const sending = sent !== null;
  const offer = draft ? offerFor(offers, draft.source) : undefined;
  const division = castDivision(offer, draft);
  const targets = sending
    ? []
    : liveTargetProbe && draft?.stage === "target"
      ? liveTargetProbe.legalNextTargets
      : castTargets(offers, draft);
  const dividing = draft?.stage === "divide" && !sending;
  const press = (target: CastTarget): boolean => {
    if (!draft || sending) return false;
    return draft.stage === "divide"
      ? apply(toggleShare(offers, draft, target), draft)
      : apply(chooseCastTarget(offers, draft, target), draft);
  };

  let ui: CombatUi | null = null;
  let controls: ReactElement | null = null;
  const pending = useMemo(() => {
    const spell = sent?.spell;
    const handle = spell?.entry.sourceObject;
    if (!sent || !spell || !handle) return null;
    const same = pendingInView(spell, snapshot);
    if (same) return same;
    const source = currentObject(sent.view, snapshot, handle);
    if (!source) return null;
    const currentTargets = spell.entry.targets.flatMap((target): CastTarget[] => {
      if (target.kind === "seat") return [target];
      if (target.kind === "stack") {
        const index = sent.view.stack.findIndex((s) => s.handle === target.handle);
        const entry = snapshot.stack[index];
        return entry && entry.label === sent.view.stack[index]?.label &&
          entry.oracleText === sent.view.stack[index]?.oracleText &&
          entry.controllerSeatId === sent.view.stack[index]?.controllerSeatId
          ? [{ kind: "stack", handle: entry.handle }] : [];
      }
      const card = currentObject(sent.view, snapshot, target.handle);
      return card ? [{ kind: "object", handle: card.handle }] : [];
    });
    return pendingInView({ ...spell, zone: source.zone,
      entry: { ...spell.entry, sourceObject: source.handle, targets: currentTargets } }, snapshot);
  }, [sent, snapshot]);
  const choosingMode = draft?.stage === "mode" && !sending;
  const choosingKicker = draft?.stage === "kicker" && !sending;
  const resourceChoice = draft?.selectedResources && offer
    ? selectedCostOption(offer, draft)
    : undefined;
  const choosingCostOption = draft?.stage === "cost-option" && !sending;
  const choosingX = draft?.stage === "choose-x" && !sending;
  const alternatives = choosingKicker && offer ? kickerChoices(offer) : null;
  const kickerStatus = draft?.kicker?.secondIndex !== undefined ? "Both kickers" : "Kicked";
  const resourceTargets = resourceChoice?.candidates?.map(handle => ({ kind: "object" as const, handle }));
  const onTable = choosingCostOption && resourceTargets?.length &&
    resourceTargets.every(target => reachableTarget(source, target));
  const costRows = choosingCostOption && offer ? castOptionsAt(offer, draft.chosenX) : [];
  const modifiers = choosingCostOption && !resourceChoice ? modifierChoices(costRows, draft.costOptionId) : undefined;
  const paymentList = modifiers?.listFirst && !draft?.costOptionId ? modifiers.routes : undefined;
  const counters = paymentList ? undefined : modifiers;
  const payments = choosingCostOption && !resourceChoice ? paymentSegments(costRows, offer?.hasMorePrices) : undefined;
  const choosingDialog = !!(choosingCostOption && !onTable && resourceChoice?.candidates);
  const [selection, setSelection] = useState<{ draft: CastDraft; id: string; quote: string | undefined } | null>(null);
  const shown = draft && offer && !sending && !choosingDialog;
  const draftRef = useRef<CastDraft | null>(draft);
  draftRef.current = draft;
  const sendingRef = useRef(sending);
  sendingRef.current = sending;
  const escapeBlockedRef = useRef(escapeBlocked);
  escapeBlockedRef.current = escapeBlocked;

  const cancelDraft = useCallback(() => {
    if (sendingRef.current) return;
    edits.current.values = [];
    setDraft(null);
    setOwed(null);
  }, []);

  // Dialogs handle Escape themselves, including returning from a peek.
  const dialogRef = useRef(choosingDialog);
  dialogRef.current = choosingDialog;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" && event.code !== "Escape") return;
      if (
        !draftRef.current ||
        dialogRef.current ||
        sendingRef.current ||
        escapeBlockedRef.current
      ) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      cancelDraft();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [cancelDraft]);

  const face = draft ? routedFace(castFace(draft.source), offer?.costOptions, draft.costOptionId) : null;
  const steps = draft && offer ? castSteps(offer, draft.modes, draft, draft.step, liveTargetProbe) : [];
  const variant = offer ? effectiveCastVariant(offer, draft) : null;
  const step = draft?.stage === "target" ? steps[draft.step] : undefined;
  // Legal recipients remain selectable when an existing share can donate.
  // Only draw the cursor guide while there are points left to assign.
  const needsMoreShares = Boolean(
    dividing && division && BigInt(sharedOut(draft)) < BigInt(division.total),
  );
  const addable =
    dividing && division
      ? division.targets.filter((target) =>
          canAddShare(offers, draft, target),
        )
      : [];
  if (pending) {
    // Never offer Cancel or solicit another target after submission, even
    // when automatic payment takes several separate mana taps.
    const marks = new Map<string, CardMark>();
    const seatMarks = new Map<string, SeatMark>();
    for (const handle of remainingPaymentSources(
      sent && pending.entry.sourceObject
        ? paymentPreviewSources(sent.view, snapshot, pending.entry.sourceObject, pending.paySources, sent.action)
        : [],
      snapshot.visibleObjects,
    )) {
      marks.set(handle, "gold");
    }
    for (const target of pending.entry.targets) {
      if (target.kind === "object") marks.set(target.handle, "linked");
      if (target.kind === "seat") seatMarks.set(target.seatId, "marked");
    }
    ui = {
      marks,
      seatMarks,
      lines: [],
      onCard: () => false,
      onSeat: () => false,
      primary: { label: "Casting…", pending: true, disabled: true, onActivate: () => {} },
      secondary: null,
      status: null,
    };
  }
  if (draft && shown) {
    const paying = draft.stage === "payment";
    const marksForTargets = draft.targets.flatMap((target, index) =>
      target && (paying || index <= draft.step) ? [target] : []);
    const shares = draft.shares.map(share => share.target);
    const { marks, seatMarks } = castMarks(
      draft.source, [...marksForTargets, ...shares], [...targets, ...addable, ...shares],
      remainingPaymentSources(variant?.paySources ?? offer.paySources, snapshot.visibleObjects),
    );
    const back = previous ? {
      label: "Undo",
      onActivate: () => {
        if (sendingRef.current || edits.current.revision !== revision) return;
        const prior = edits.current.values.pop();
        if (prior) setDraft(reconcileCast(offers, prior));
      },
    } : { label: "Cancel", onActivate: cancelDraft };

    const edit = (next: CastDraft) => apply({ kind: "draft", draft: next }, draft);
    let nextStep: CastStep | undefined;
    const progress = draft.stage === "target" ? castGroupProgress(offer, draft, liveTargetProbe) : undefined;
    if (progress && draft.groups) {
      const count = draft.groups?.at(-1)?.length ?? 0;
      controls = <div className={hud.castControl}>
        <span>{progress.width > 1
          ? targetGroupLabel(draft.groups.length, progress.width)
          : `${count} ${count === 1 ? "target" : "targets"}`}</span>
        <CastPrice cost={variant?.cost ?? offer.cost} />
      </div>;
      nextStep = finishCastGroup(offer, draft);
    } else if (counters) {
      const { active, amounts, routes, route } = counters;
      const change = (next?: typeof active) => {
        if (next) edit(selectCastPrice(draft, next));
      };
      const rows = amounts.map(({ source, label, value, less, more }, index) =>
        <CastAmount key={source} label={label} value={value} cost={index === 0 ? active.cost : ""}
          less={!!less} more={!!more} onStep={by => change(by < 0 ? less : more)} />);
      controls = (counters.listFirst || routes.length === 1) && rows.length === 1 && !(offer.hasMorePrices && source.loadMorePrices) ? rows[0]! : (
        <div className={hud.lotControls}>
          {!counters.listFirst && routes.length > 1 && <CastOptions label="Payment" value={route.id}
            options={routes.map(r => ({ value: r.id, label: r.intent?.lifeSource ? r.label : "Mana" }))}
            onValueChange={id => change(counters.changeRoute(id))} />}
          {rows.length ? rows : <div className={hud.castControl}><span>Pay</span><CastPrice cost={active.cost} /></div>}
          {offer.hasMorePrices && source.loadMorePrices && (
            <button
              className={hud.castControl}
              type="button"
              disabled={source.loadingPrices}
              onClick={() => source.loadMorePrices?.(offer.source)}
            >
              <span>{source.loadingPrices ? "Loading prices…" : "More prices"}</span>
            </button>
          )}
        </div>
      );
      nextStep = chooseCastCostOption(offers, draft, active.id);
    } else if (payments) {
      const selected = draft.costOptionId ?? payments[0]!.id;
      controls = payments.length === 1
        ? <div className={hud.castControl}><span>Pay</span><CastPrice cost={payments[0]!.cost} /></div>
        : <CastOptions
            label="Payment"
            value={selected}
            options={payments.map(({ id, cost }) => {
              const [mana, life] = cost.split(" + ");
              const label = cost.replace(/\{(.)\}/g, (_, symbol: string) =>
                (decisionMana(symbol)?.label ?? symbol + " generic mana") + " ").trim();
              return {
                value: id, label,
                chipContent: mana?.startsWith("{") ? (
                  <span className={hud.paymentChoice}>
                    <span><RulesText text={mana} /></span>
                    {life && <span>+ {life}</span>}
                  </span>
                ) : cost,
              };
            })}
            onValueChange={id => {
              const price = costRows.find(row => row.id === id);
              if (price) edit(selectCastPrice(draft, price));
            }}
          />;
      nextStep = chooseCastCostOption(offers, draft, selected);
    } else if (onTable && resourceChoice && resourceTargets) {
      const selected = draft.selectedResources ?? [];
      const count = resourceChoice.resources.length;
      for (const { handle } of resourceTargets) {
        if (selected.includes(handle)) marks.set(handle, "linked");
        else if (selected.length < count) marks.set(handle, "teal");
      }
      controls = (
        <div className={hud.castControl}>
          <span>{selected.length} / {count}</span>
          <CastPrice cost={resourceChoice.cost} />
        </div>
      );
      nextStep = confirmCastResources(offers, draft);
    } else if (choosingX) {
      const choices = castXChoices(offer);
      const index = choices.findIndex(choice => choice.x === draft.chosenX);
      const active = choices[index];
      if (active) {
        const canLoadMore = Boolean(offer.hasMorePrices && source.loadMorePrices && !offer.xChoices?.length);
        controls = <CastAmount label="X" value={active.x} cost={active.cost}
          less={index > 0} more={index + 1 < choices.length || (canLoadMore && !source.loadingPrices)}
          onStep={by => {
            const choice = choices[index + by];
            if (choice) edit(selectCastX(draft, choice));
            else if (by > 0 && canLoadMore) source.loadMorePrices?.(offer.source);
          }} />;
        nextStep = chooseCastX(offers, draft, active.x);
      }
    } else if (choosingKicker && offer.kickerOptions?.length) {
      const options = offer.kickerOptions;
      const index = options.findIndex(k => draft.kicker && kickerId(k) === kickerId(draft.kicker));
      const active = options[index];
      const select = (i: number) => {
        const k = options[i];
        edit({ ...draft, kicker: k ? { index: k.index, times: k.times } : null });
      };
      const cost = active?.cost ?? offer.cost;
      controls = options.length === 1
        ? <button className={hud.castControl} type="button" aria-pressed={!!active}
            onClick={() => select(active ? -1 : 0)}>
            <span>{active ? "Kicked" : "Kicker"}</span><CastPrice cost={cost} />
          </button>
        : <CastAmount label="Kicker" value={active?.times ?? 0} cost={cost}
            less={index >= 0} more={index + 1 < options.length} onStep={by => select(index + by)} />;
      nextStep = chooseCastKicker(offers, draft, draft.kicker ?? null);
    }
    const price = paying && payer?.manaLots?.length ? paymentOffer(snapshot, castAction(offer, draft)) : null;
    const lots = !price?.paySources?.length ? manaLotChoices(payer, price?.payment, draft.fromLots) : [];
    if (lots.length) {
      controls = (
        <div className={hud.lotControls}>
          <div className={hud.castControl}><span>Pay</span><CastPrice cost={variant?.cost ?? offer.cost} /></div>
          {lots.map(lot => (
            <CastAmount key={lot.id} label={lot.effect.replaceAll("-", " ")} value={lot.value}
              cost={"{" + manaSymbols[lot.color].symbol + "}"} less={lot.less} more={lot.more}
              onStep={by => {
                if (by === 1 ? !lot.more : !lot.less) return;
                const fromLots = { ...draft.fromLots };
                if (lot.value + by > 0) fromLots[lot.id] = String(lot.value + by);
                else delete fromLots[lot.id];
                edit({ ...draft, fromLots });
              }} />
          ))}
        </div>
      );
    }
    if (draft.stage === "divide" && division) {
      controls = (
        <CastAllocation assigned={sharedOut(draft)} total={division.total} cost={variant?.cost ?? offer.cost} />
      );
    }
    const selectedPrice = selectedCostOption(offer, draft);
    const selectedX = selectedPrice?.x ?? draft.chosenX;
    const paymentChosen = selectedPrice?.additional?.length || selectedPrice?.intent ||
      (draft.costOptionId && paymentSegments(offer.costOptions));
    if (!controls && !paying && (selectedX !== undefined || draft.kicker || paymentChosen)) {
      controls = (
        <div className={hud.castControl}>
          <span>{selectedX !== undefined ? "X = " + selectedX : paymentChosen ? "Pay" : kickerStatus}</span>
          <CastPrice cost={variant?.cost ?? offer.cost} />
        </div>
      );
    }
    const resolutionPaying = Boolean(decision && resolutionSpec && paying);
    if (resolutionPaying) {
      for (const m of resolutionMana) marks.set(m.source, "teal");
      for (const id of activeResolutionTaps) {
        const hit = resolutionMana.find((m) => m.id === id);
        if (hit) marks.set(hit.source, "gold");
      }
    }
    ui = {
      marks,
      seatMarks,
      lines: [],
      onCard: (object) => {
        if (resolutionPaying && decision) {
          const matching = resolutionMana.filter((m) => m.source === object.handle);
          if (!matching.length) return false;
          const active = matching.find((m) => activeResolutionTaps.includes(m.id));
          const choiceId = active?.id ?? matching[0]!.id;
          setResolutionTaps({
            decision: decision.decision,
            taps: toggleResolutionManaChoice(resolutionMana, activeResolutionTaps, choiceId),
          });
          return true;
        }
        return onTable
          ? apply(chooseCastResource(offers, draft, object.handle), draft)
          : press({ kind: "object", handle: object.handle });
      },
      // A highlighted seat is the same legal target as its battlefield portrait.
      onSeat: (seatId) =>
        seatMarks.get(seatId) === "target" && press({ kind: "seat", seatId }),
      primary: nextStep
        ? {
            label: nextStep.kind === "submit" || progress?.last ? "Cast" : "Continue",
            disabled: nextStep.kind === "ignored",
            onActivate: () => apply(nextStep, draft),
          }
        : paying
          ? { label: lots.length ? "Pay" : (variant?.paySources ?? offer.paySources).length ? "Choose mana" : "Pay", onActivate: () => apply(payCast(offers, draft), draft) }
          : draft.stage === "divide" && canConfirmShares(offers, draft)
            ? { label: "Confirm", onActivate: () => apply(confirmShares(offers, draft), draft) }
            : { label: "Cancel", cancelOnly: true, onActivate: cancelDraft },
      secondary: back,
      status: onTable ? resourceChoice?.label ?? null : null,
    };
  } else if (decision && resolutionSpec && !sending) {
    // Entry point for an optional mid-resolution cast on the unified casting rail.
    const spellHandle = resolutionSpec.offer.source;
    const busy = commandPending || interrupted;
    const { marks, seatMarks } = castMarks(spellHandle, [], [], []);
    ui = {
      marks,
      seatMarks,
      lines: [],
      status: null,
      onCard: () => false,
      onSeat: () => false,
      primary: {
        label: resolutionSpec.routes.length === 1 ? resolutionSpec.routes[0]!.label : "Cast",
        pending: busy,
        disabled: busy,
        onActivate: () => {
          if (!busy) apply(beginCast(offers, spellHandle), null);
        },
      },
      skip: {
        label: "Skip cast",
        pending: busy,
        onActivate: () => {
          if (!busy) {
            void sendAction({
              kind: "choose",
              decision: decision.decision,
              response: { kind: "decline" },
            });
          }
        },
      },
      secondary: null,
    };
  }

  // A deferred payment has a real engine object but still occupies the cast slot.
  const announced = snapshot.stack.find(entry => entry.awaitingPayment);
  const sourceFace = useMemo((): CastSourceView | null => {
    if (announced?.sourceObject) {
      return { source: announced.sourceObject, face: castFace(announced.sourceObject) ?? { name: announced.label },
        highlights: [], links: [] };
    }
    if (pending?.entry.sourceObject && sent?.spell?.entry.sourceObject) {
      return {
        source: pending.entry.sourceObject,
        submittedFrom: sent.spell.entry.sourceObject,
        face: sent.face ?? { name: "Spell" },
        highlights: [],
        links: [],
      };
    }
    if (!draft || !offer || !shown) {
      if (decision && resolutionSpec && !sending) {
        const handle = resolutionSpec.offer.source;
        return {
          source: handle,
          face: castFace(handle) ?? { name: "Spell" },
          highlights: [],
          links: [],
        };
      }
      return null;
    }
    const resolvedFace: CastFace = face ?? { name: "Spell" };
    const paying = draft.stage === "payment";
    const several = steps.length > 1;
    const highlights: CastSourceView["highlights"][number][] = [];
    const links: CastSourceView["links"][number][] = [];
    const stepOf = new Map<number, number>();
    steps.forEach((entry, index) => {
      const region = regionOf(offer, resolvedFace, entry.of);
      if (!region) return;
      const target = draft.targets[index];
      const done = paying || index < draft.step;
      const current = !paying && index === draft.step;
      if (entry.of?.kind === "mode" && stepOf.get(entry.of.mode) !== draft.step) stepOf.set(entry.of.mode, index);
      if (entry.of?.kind === "slot" && (done || current))
        highlights.push({
          id: `slot:${index}`,
          region,
          tone: current ? "available" : "earlier",
        });
      // A choice already made, or one gone back to, keeps its line.
      if (target && (done || current))
        links.push({ id: `link:${index}`, region, to: anchorOf(target) });
    });
    offer.modes?.forEach((mode, index) => {
      const region = resolvedFace.printed?.regions[index];
      if (!region || !draft.modes.includes(mode.mode)) return;
      const at = stepOf.get(mode.mode);
      const tone =
        !several || at === undefined || paying
          ? "selected"
          : at === draft.step
            ? "available"
            : at < draft.step
              ? "earlier"
              : "selected";
      highlights.push({ id: `mode:${mode.mode}`, region, tone });
    });
    return { source: draft.source, face: resolvedFace, highlights, links };
    // The draft and offer carry everything the face shows.
  }, [
    announced,
    castFace,
    pending,
    sent,
    draft,
    offer,
    shown,
    face?.name,
    face?.src,
    face?.rulesText,
    face?.printed,
  ]);

  const pills = useMemo((): readonly DamagePill[] => {
    if (!draft || !shown || draft.stage !== "divide" || !division)
      return NO_PILLS;
    return draft.shares.map((share) => {
      const change = (by: -1 | 1) => () =>
        void apply(adjustShare(offers, draft, share.target, by), draft);
      return {
        key: castTargetKey(share.target),
        anchor: anchorOf(share.target),
        name: describe(share.target),
        amount: share.amount,
        ...(BigInt(division.total) >= 100n ? {
          setAmount: (text: string) => void apply(setShareAmount(offers, draft, share.target, text), draft),
        } : {}),
        minus: canShareMinus(offers, draft, share.target) ? change(-1) : null,
        plus: canSharePlus(offers, draft, share.target) ? change(1) : null,
      };
    });
    // The draft and the offers decide every pill.
  }, [draft, shown, offered, castOffers]);

  const choice: ModeChoiceView | null =
      alternatives && draft
        ? {
            title: "Choose kickers",
            face,
            modes: alternatives,
            count: 1,
            selected: draft.kicker ? [kickerId(draft.kicker)] : ["normal"],
            focusId: undefined,
            onChoose: id => {
              const choice = alternatives.find(option => option.id === id);
              if (choice) apply(chooseCastKicker(offers, draft, choice.selection), draft);
            },
            next: null,
            onCancel: cancelDraft,
          }
        : choosingMode && draft && offer?.modes
        ? {
            face,
            modes: offer.modes.map(({ mode, label, unavailableReason, allowRepeat }) => ({
              id: String(mode),
              label,
              unavailableReason,
              disabled: modeCount(offer) > 1 &&
                draft.modes.length >= modeCount(offer) && (!!allowRepeat || !draft.modes.includes(mode)),
            })),
            onRemove: offer.modes.some(m => m.allowRepeat)
              ? (mode) => apply(chooseCastMode(offers, draft, Number(mode), true), draft)
              : undefined,
            count: modeCount(offer),
            selected: draft.modes.map(String),
            focusId: lastMode.current,
            onChoose: (mode) => {
              lastMode.current = mode;
              apply(chooseCastMode(offers, draft, Number(mode)), draft);
            },
            next: modeCount(offer) > 1
              ? {
                  enabled: canConfirmModes(offers, draft),
                  onActivate: () => apply(confirmCastModes(offers, draft), draft),
                }
              : null,
            onCancel: cancelDraft,
          }
          : choosingCostOption && !onTable && draft && resourceChoice?.candidates
            ? {
                title: resourceChoice.label,
                face,
                modes: [],
                cards: resourceChoice.candidates.map((id) => {
                  const card = snapshot.visibleObjects.find(o => o.handle === id);
                  const name = card?.identity.kind === "known" ? card.identity.characteristics.name : "Card";
                  return { id, face: castFace(id) ?? { name } };
                }),
                count: resourceChoice.resources.length,
                selected: [...(draft.selectedResources ?? [])],
                focusId: undefined,
                onChoose: (id) => apply(chooseCastResource(offers, draft, id), draft),
                onBack: () => {
                  if (sendingRef.current || edits.current.revision !== revision) return;
                  const history = edits.current.values;
                  const index = history.findLastIndex(item =>
                    item.stage === "choose-x" || (item.stage === "cost-option" && !item.selectedResources));
                  if (index < 0) return cancelDraft();
                  const prior = history[index]!;
                  history.length = index;
                  setDraft(reconcileCast(offers, prior));
                },
                next: {
                  enabled: draft.selectedResources?.length === resourceChoice.resources.length,
                  onActivate: () => apply(confirmCastResources(offers, draft), draft),
                },
                onCancel: cancelDraft,
              }
          : choosingCostOption && !onTable && !payments && !counters && draft && (offer?.costOptions?.length || offer?.hasMorePrices)
            ? {
                title: costRows.length > 0 && costRows.every(o => o.modeSlots?.length) ? "Choose modes" : "Choose how to cast",
                face,
                modes: (paymentList ?? costRows).map((opt) => ({
                  id: opt.id,
                  label: opt.intent?.assistantSeatId
                    ? `Ask ${source.seatNames.get(opt.intent.assistantSeatId) ?? "opponent"} for help`
                    : opt.giftRecipientSeatId
                    ? `Promise a gift to ${source.seatNames.get(opt.giftRecipientSeatId) ?? "opponent"}`
                    : quotedModeLabel(costRows, opt),
                  cost: opt.cost || undefined,
                })),
                count: 1,
                selected: [],
                focusId: undefined,
                onChoose: (id) => {
                  const price = paymentList?.find(row => row.id === id);
                  apply(price
                    ? { kind: "draft", draft: selectCastPrice(draft, price) }
                    : chooseCastCostOption(offers, draft, id), draft);
                },
                next: null,
                onCancel: cancelDraft,
              }
            : null;
  let choices: ReactElement | undefined;
  if (choice && !choice.cards && draft && ui) {
    const quote = (id: string) => {
      const price = costRows.find(row => row.id === id);
      return price && castCostQuote(price);
    };
    const selected = selection?.draft === draft && selection.quote === quote(selection.id)
      ? selection.id : choice.selected[0];
    const active = choice.modes.find(item => item.id === selected && !item.disabled && !item.unavailableReason);
    const picked = choice.next ? choice.selected : active ? [active.id] : [];
    const title = choice.title ?? (choice.count > 1 ? `Choose ${choice.count}` : "Choose a mode");
    choices = (
      <div role="group" aria-label={title} className={s.railOptions}>
        <DecisionChoiceRows choices={choice.modes} picked={picked}
          onChoose={choice.next ? choice.onChoose : id => setSelection({ draft, id, quote: quote(id) })}
          onRemove={choice.onRemove} />
        {choosingCostOption && offer?.hasMorePrices && source.loadMorePrices && (
          <button
            className={hud.castControl}
            type="button"
            disabled={source.loadingPrices}
            onClick={() => source.loadMorePrices?.(offer.source)}
          >
            <span>{source.loadingPrices ? "Loading more prices…" : "Load more prices"}</span>
          </button>
        )}
      </div>
    );
    controls = <div className={hud.castControl}>
      <span>{title}</span><span>{picked.length} / {choice.count}</span>
    </div>;
    ui = { ...ui, primary: {
      label: "Confirm", disabled: !(choice.next?.enabled ?? !!active),
      onActivate: () => {
        if (choice.next) choice.next.onActivate();
        else if (active) choice.onChoose(active.id);
      },
    } };
  }

  const seatsOf = (list: readonly CastTarget[]) =>
    list.flatMap((target) => (target.kind === "seat" ? [target.seatId] : []));
  return {
    ui,
    playable: useMemo(
      () => (draft || sent ? NONE : new Set(offered ? offered.split("|") : [])),
      [offered, draft, sent],
    ),
    begin: (handle) => {
      if (draft || sent) return false;
      lastMode.current = undefined;
      return apply(beginCast(offers, handle), null);
    },
    cancel: cancelDraft,
    targetSeats: useMemo(
      () =>
        new Set(
          seatsOf([
            ...targets,
            ...addable,
            ...(dividing && draft ? draft.shares.map((s) => s.target) : []),
          ]),
        ),
      // The targets are a function of these.
      [castOffers, offered, draft, sending],
    ),
    chooseSeat: (seatId) => void press({ kind: "seat", seatId }),
    stackTargets: useMemo(
      () =>
        new Set(
          targets.flatMap((target) =>
            target.kind === "stack" ? [target.handle] : [],
          ),
        ),
      [castOffers, offered, draft, sending],
    ),
    chooseStack: (handle) => void press({ kind: "stack", handle }),
    activeSource:
      pending?.entry.sourceObject ??
      draft?.source ??
      (decision && resolutionSpec ? resolutionSpec.offer.source : null),
    pending,
    lockedTargets: useMemo((): readonly CastTarget[] => {
      if (announced) return announced.targets;
      if (pending) return pending.entry.targets;
      if (!draft || !shown) return [];
      return [
        ...draft.shares.map(share => share.target),
        ...draft.targets.filter((target): target is CastTarget => target !== null),
      ];
    }, [draft, shown, pending, announced]),
    showCursorArrow: Boolean(
      draft && shown && (draft.stage === "target" || needsMoreShares),
    ),
    sourceFace: choices && sourceFace ? { ...sourceFace, choices } : sourceFace,
    prompt:
      !draft || !shown || choosingMode || choosingX || choosingKicker || choosingCostOption
        ? null
        : draft.stage === "payment"
          ? { kind: "payment", cost: variant?.cost ?? offer.cost }
          : draft.stage === "divide" && division
            ? {
                kind: "target",
                text: `${division.ask} · ${sharedOut(draft)}/${division.total}`,
              }
            : {
                kind: "target",
                text:
                  steps.length > 1 && step
                    ? `${step.ask} · ${draft.step + 1}/${steps.length}`
                    : (step?.ask ?? "Choose a target"),
              },
    modeChoice: choice?.cards ? choice : null,
    controls,
    pills,
    dividing: owed !== null,
    ...(!sent && !owed && resolutionImmediate),
  };
}

export function ModeChoice({ choice }: { choice: ModeChoiceView | null }): ReactElement | null {
  if (!choice?.cards || !choice.next) return null;
  return (
    <DraftCards title={choice.title ?? "Choose cards"} selected={choice.selected}
      cards={choice.cards.map(card => ({ ...card,
        disabled: choice.selected.length >= choice.count && !choice.selected.includes(card.id) }))}
      enabled={choice.next.enabled} pending={false} onPick={choice.onChoose}
      onConfirm={choice.next.onActivate} onCancel={choice.onCancel} onBack={choice.onBack} />
  );
}

/**
 * The spell being cast on its complete face, gliding smoothly from where it
 * was dragged to the edge of the stack with a live cursor and locked-in
 * target arrows that track every 3D camera frame.
 */
export function CastSource({
  view,
  activating,
  stackCount,
  fastMode = false,
  showCursorArrow = false,
  lockedTargets = [],
  castOrigin = null,
  follow,
  clearBottom = 0,
}: {
  view: CastSourceView | null;
  activating: boolean;
  /** Number of stack items beside the spell being drafted. */
  stackCount: number;
  fastMode?: boolean;
  /** Show the live luminous blue arrow pointing straight to the player's cursor while targeting/dividing. */
  showCursorArrow?: boolean;
  /** Locked-in targets (for divided damage or multi-target spells) to connect with luminous blue arrows. */
  lockedTargets?: readonly CastTarget[];
  /** Screen coordinates relative to the match stage where the player released a dragged spell. */
  castOrigin?: CastOrigin | null;
  /** Changes whenever the cards may have moved. */
  follow: unknown;
  clearBottom?: number;
}): ReactElement {
  const root = useRef<HTMLDivElement>(null);
  const prefersReduced = useReducedMotion();
  const reduced = prefersReduced || fastMode;
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const place = useStackColumn(root, stackCount, clearBottom, !!view)?.cast;
  const allAnchorNames = useMemo(() => {
    const set = new Set<string>();
    for (const link of view?.links ?? []) {
      set.add(link.to);
      if (link.to.startsWith("seat:"))
        set.add(`seat-board:${link.to.slice(5)}`);
    }
    for (const target of lockedTargets) {
      const a = anchorOf(target);
      set.add(a);
      if (a.startsWith("seat:")) set.add(`seat-board:${a.slice(5)}`);
    }
    return [...set];
  }, [view?.links, lockedTargets]);
  const { rects, width, height } = useAnchors(
    root,
    allAnchorNames,
    `${String(follow)}:${place?.x}:${place?.y}:${place?.scale}:${stackCount}`,
  );

  useEffect(() => {
    if (!view || !showCursorArrow) {
      setCursor(null);
      return;
    }
    const syncInitial = () => {
      const layer = root.current?.getBoundingClientRect();
      if (!layer || !lastClientPointer.ready) return;
      setCursor({
        x: lastClientPointer.x - layer.left,
        y: lastClientPointer.y - layer.top,
      });
    };
    syncInitial();
    const onMove = (event: PointerEvent) => {
      const layer = root.current?.getBoundingClientRect();
      if (!layer) return;
      setCursor({
        x: event.clientX - layer.left,
        y: event.clientY - layer.top,
      });
    };
    window.addEventListener("pointermove", onMove, { passive: true });
    return () => window.removeEventListener("pointermove", onMove);
  }, [view, showCursorArrow]);

  // An empty anchor list has no measured width. The first target and a
  // payment with no targets still need a visible source and cursor arrow.
  const shown = view && place ? { view, place } : null;
  const [moving, setMoving] = useState<{ source: string; x: number; y: number } | null>(null);
  useLayoutEffect(() => {
    setMoving(null);
  }, [view?.source]);
  const cardCenterOrigin = shown && !reduced && moving?.source === shown.view.source
    ? moving
    : shown
    ? {
        x: shown.place.x + (FACE.width * shown.place.scale) / 2,
        y: shown.place.y + (FACE.height * shown.place.scale) / 2,
      }
    : null;

  // Build locked-in blue arrows for both printed-slot links and divided-damage targets,
  // originating from the exact center of the cast card and landing at the center of each target.
  const lockedArrows: { id: string; geom: CurvedArrowGeom }[] = [];
  if (shown && cardCenterOrigin) {
    const linkedAnchors = new Set<string>();
    for (const link of shown.view.links) {
      linkedAnchors.add(link.to);
      const to = resolveAnchorTargetPoint(rects, width, height, link.to);
      if (!to) continue;
      const geom = buildCurvedArrow(cardCenterOrigin, to);
      if (geom) lockedArrows.push({ id: link.id, geom });
    }
    for (const target of lockedTargets) {
      const a = anchorOf(target);
      if (linkedAnchors.has(a)) continue;
      linkedAnchors.add(a);
      const to = resolveAnchorTargetPoint(rects, width, height, a);
      if (!to) continue;
      const geom = buildCurvedArrow(cardCenterOrigin, to);
      if (geom) lockedArrows.push({ id: `locked:${a}`, geom });
    }
  }
  const liveArrow =
    shown && showCursorArrow && cardCenterOrigin && cursor
      ? buildCurvedArrow(cardCenterOrigin, cursor)
      : null;

  const faceW = shown ? FACE.width * shown.place.scale : FACE.width;
  const faceH = shown ? FACE.height * shown.place.scale : FACE.height;
  const startX =
    shown && castOrigin ? castOrigin.x - faceW / 2 : (shown?.place.x ?? 0);
  const startY =
    shown && castOrigin ? castOrigin.y - faceH / 2 : (shown?.place.y ?? 0) + 56;

  return (
    <div ref={root} className={s.sourceLayer}>
      {shown?.view.choices && (
        <div className={s.railChoices}
          style={{ left: shown.place.x - 12, top: shown.place.y + faceH,
            maxWidth: shown.place.x - 24, maxHeight: Math.max(100, shown.place.y + faceH - 80) }}>
          {shown.view.choices}
        </div>
      )}
      {(lockedArrows.length > 0 || liveArrow) && (
        <TargetArrows links={lockedArrows} cursor={liveArrow} />
      )}
      <AnimatePresence>
        {shown && (
          <motion.div
            key={shown.view.submittedFrom ?? shown.view.source}
            aria-hidden="true"
            className={s.sourceFace}
            data-stack-tag={shown.view.face.tag}
            data-cast-source={shown.view.face.name}
            data-cast-handle={shown.view.source}
            data-submitted={shown.view.submittedFrom ? "" : undefined}
            onUpdate={({ x, y }) => {
              if (reduced || (!showCursorArrow && !lockedTargets.length && !shown.view.links.length) ||
                  typeof x !== "number" || typeof y !== "number") return;
              setMoving({ source: shown.view.source, x: x + faceW / 2, y: y + faceH / 2 });
            }}
            onAnimationComplete={() => setMoving(null)}
            style={{ width: faceW }}
            initial={
              reduced
                ? false
                : {
                    opacity: castOrigin ? 1 : 0,
                    x: startX,
                    y: startY,
                    scale: castOrigin?.width ? castOrigin.width / faceW : 0.88,
                  }
            }
            animate={{
              opacity: 1,
              x: shown.place.x,
              y: shown.place.y,
              scale: 1,
            }}
            exit={{
              opacity: 0,
              transition: { duration: reduced || shown.view.submittedFrom ? 0 : controlMotion.feedback },
            }}
            transition={
              reduced
                ? { duration: 0 }
                : {
                    type: "spring",
                    stiffness: 175,
                    damping: 26,
                    mass: 1,
                  }
            }
          >
            <div className={hud.cardCaption}>{activating ? "Activating" : "Casting"}</div>
            {shown.view.face.src ? (
              <OriginalCardFace
                image={{
                  src: shown.view.face.src,
                  name: shown.view.face.name,
                  width: shown.view.face.printed?.width ?? 488,
                  height: shown.view.face.printed?.height ?? 680,
                }}
                highlights={shown.view.highlights}
              />
            ) : (
              <div
                className={s.pendingCastFallback}
                style={{ width: faceW, height: faceH, borderRadius: 11 }}
              >
                <strong>{shown.view.face.name}</strong>
                {shown.view.face.rulesText && (
                  <span>{shown.view.face.rulesText}</span>
                )}
              </div>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

const lastClientPointer = { x: 0, y: 0, ready: false };
if (typeof window !== "undefined") {
  window.addEventListener(
    "pointermove",
    (event) => {
      lastClientPointer.x = event.clientX;
      lastClientPointer.y = event.clientY;
      lastClientPointer.ready = true;
    },
    { passive: true },
  );
}
