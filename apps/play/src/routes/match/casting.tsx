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
import {
  ActionButton,
  ManaCost,
  OriginalCardFace,
  PrintedModePicker,
  type PrintedMode,
} from "@spellwake/ui";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import {
  adjustShare,
  backCast,
  beginCast,
  canAddShare,
  canConfirmModes,
  canConfirmShares,
  canGoBack,
  canShareMinus,
  canSharePlus,
  castSteps,
  castTargetKey,
  castTargets,
  chooseCastMode,
  chooseCastTarget,
  confirmCastModes,
  confirmShares,
  costSymbols,
  modeCount,
  offerFor,
  payCast,
  reconcileCast,
  sharedOut,
  toggleShare,
  type CastDraft,
  type CastOffer,
  type CastStep,
  type CastTarget,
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
  pendingInView,
  remainingPaymentSources,
  submittedSpell,
  type CastOrigin,
  type PendingSpell,
} from "../../match/stack-layout";
import { usePilePlace, useStackPlace } from "./stack";
import { currentObject, paymentPreviewSources } from "../../match/automatic-payment";
import * as sheet from "./action-sheet.css";
import * as s from "./match-table.css";

export interface Casting {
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
        /** Amounts stand above the cards, so the words keep clear of them. */
        raised?: boolean;
      }
    | { kind: "payment"; cost: string }
    | null;
  /** A modal spell waiting for its modes, chosen on its own face. */
  modeChoice: ModeChoiceView | null;
  /** A divided spell's amounts, one beside each chosen target. */
  pills: readonly DamagePill[];
  /** A divided spell's shares are being sent after its cast. */
  dividing: boolean;
}

/** Any spell's card face for center-stage casting, with optional printed mode/slot regions. */
export interface CastFace {
  name: string;
  src?: string | undefined;
  rulesText?: string | undefined;
  printed?: PrintedModes | null | undefined;
}
/** The original face of a card and optional printed mode bounding regions. */
export interface ModalFace {
  name: string;
  src?: string | undefined;
  printed?: PrintedModes | null | undefined;
}
export interface FallbackModeOption {
  id: string;
  label: string;
  region?: PrintedModeRegion | undefined;
  unavailableReason?: string | undefined;
}
export interface ModeChoiceView {
  face: ModalFace;
  modes: readonly FallbackModeOption[];
  /** True when printed bounding regions cover every mode for on-card picking. */
  hasPrintedRegions: boolean;
  /** How many modes the spell asks for. */
  count: number;
  /** The modes marked so far, for a spell that asks for several. */
  selected: readonly string[];
  /** Press a mode: it is chosen, or marked and unmarked. */
  onChoose: (mode: string) => void;
  /** Go on once enough are marked. Null for a spell that asks for one. */
  next: { enabled: boolean; onActivate: () => void } | null;
  onCancel: () => void;
  /** Hide the choice to look at the table; the draft is kept. */
  onPeek: () => void;
}
export interface CastSourceView {
  source: string;
  face: CastFace;
  highlights: readonly {
    id: string;
    region: PrintedModeRegion;
    tone: "available" | "selected" | "earlier";
  }[];
  /** A line from a sentence to what was chosen for it. */
  links: readonly { id: string; region: PrintedModeRegion; to: string }[];
}

/** A screen too short to keep words clear of the amounts over the table: a phone on its side. */
const SHORT = "(max-height: 480px)";
function useShortScreen(): boolean {
  const [short, setShort] = useState(
    () => typeof window !== "undefined" && window.matchMedia(SHORT).matches,
  );
  useEffect(() => {
    const query = window.matchMedia(SHORT);
    const update = () => setShort(query.matches);
    update();
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, []);
  return short;
}

const NONE: ReadonlySet<string> = new Set();
const NO_PILLS: readonly DamagePill[] = [];
const anchorOf = (target: CastTarget): string =>
  target.kind === "seat"
    ? `seat:${target.seatId}`
    : target.kind === "stack"
      ? `stack:${target.handle}`
      : `card:${target.handle}`;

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
 * spell's modes are chosen on its face, each thing it targets is chosen in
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
): Casting {
  const { castOffers, sendAction, commandPending, commandError, snapshot } =
    source;
  // Keep all server/local cast offers, including modal spells even when
  // printed mode bounding regions are unavailable (ModeChoice falls back cleanly).
  const offers = free ? (castOffers ?? []) : [];
  const offered = offers.map((entry) => entry.source).join("|");
  // Looking at the table while a mode is still to be chosen.
  const [peeking, setPeeking] = useState(false);
  const [draft, setDraft] = useState<CastDraft | null>(null);
  // While a cast is with the game: what to put back if it is refused.
  const [sent, setSent] = useState<{
    origin: CastDraft | null;
    spell: PendingSpell | null;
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
  useEffect(() => {
    if (draft?.stage !== "mode") setPeeking(false);
  }, [draft?.stage]);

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

  const apply = (step: CastStep, origin: CastDraft | null): boolean => {
    if (step.kind === "ignored") return false;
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
      setSent({ origin, spell, view: snapshot, settled: false });
      setOwed(step.division ?? null);
      void sendAction(step.action).finally(() =>
        setSent((current) => current && { ...current, settled: true }),
      );
    }
    return true;
  };

  const short = useShortScreen();
  const sending = sent !== null;
  const offer = draft ? offerFor(castOffers ?? [], draft.source) : undefined;
  const targets = sending ? [] : castTargets(offers, draft);
  const dividing = draft?.stage === "divide" && !sending;
  const press = (target: CastTarget): boolean => {
    if (!draft || sending) return false;
    return draft.stage === "divide"
      ? apply(toggleShare(offers, draft, target), draft)
      : apply(chooseCastTarget(offers, draft, target), draft);
  };

  let ui: CombatUi | null = null;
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
  const shown = draft && offer && !sending && !choosingMode;
  const draftRef = useRef<CastDraft | null>(draft);
  draftRef.current = draft;
  const sendingRef = useRef(sending);
  sendingRef.current = sending;
  const escapeBlockedRef = useRef(escapeBlocked);
  escapeBlockedRef.current = escapeBlocked;

  const cancelDraft = useCallback(() => {
    if (sendingRef.current) return;
    setPeeking(false);
    setDraft(null);
    setOwed(null);
  }, []);

  // Universal Escape-to-cancel across EVERY cast mechanic and stage (mode choice,
  // single-target, multi-target, divided damage, payment pause).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" && event.code !== "Escape") return;
      if (!draftRef.current || sendingRef.current || escapeBlockedRef.current) {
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

  const face = draft ? castFace(draft.source) : null;
  const steps = draft && offer ? castSteps(offer, draft.modes) : [];
  const step = draft?.stage === "target" ? steps[draft.step] : undefined;
  if (choosingMode && peeking) {
    // The table is in view; nothing on it can be played until the choice is made.
    ui = {
      marks: new Map<string, CardMark>([[draft.source, "gold"]]),
      seatMarks: new Map<string, SeatMark>(),
      lines: [],
      onCard: () => false,
      onSeat: () => false,
      primary: {
        label: "Return to choice",
        onActivate: () => setPeeking(false),
      },
      secondary: { label: "Cancel", onActivate: cancelDraft },
      status: null,
    };
  }
  // Only highlight additional unselected targets and show the live cursor arrow
  // while divided damage still has points left to assign.
  const needsMoreShares = Boolean(
    dividing && offer?.divide && sharedOut(draft) < offer.divide.total,
  );
  const addable =
    needsMoreShares && offer?.divide
      ? offer.divide.targets.filter((target) =>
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
        ? paymentPreviewSources(sent.view, snapshot, pending.entry.sourceObject, pending.paySources)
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
      primary: { label: "Cast", pending: true, onActivate: () => {} },
      secondary: null,
      status: null,
    };
  }
  if (draft && shown) {
    const marks = new Map<string, CardMark>([[draft.source, "gold"]]);
    const seatMarks = new Map<string, SeatMark>();
    const paying = draft.stage === "payment";
    // Keep a linked card lit even if the next slot can target it again.
    draft.targets.forEach((target, index) => {
      if (!target || (!paying && index > draft.step)) return;
      if (target.kind === "object") marks.set(target.handle, "linked");
      if (target.kind === "seat") seatMarks.set(target.seatId, "marked");
    });
    for (const { target } of draft.shares) {
      if (target.kind === "object") marks.set(target.handle, "linked");
    }
    for (const target of [
      ...targets,
      ...addable,
      ...draft.shares.map((share) => share.target),
    ]) {
      if (target.kind === "object" && !marks.has(target.handle))
        marks.set(target.handle, "teal");
      if (target.kind === "seat") seatMarks.set(target.seatId, "target");
    }
    // The sources an automatic payment would use are shown, not tapped.
    for (const handle of remainingPaymentSources(
      offer.paySources,
      snapshot.visibleObjects,
    )) {
      if (!marks.has(handle)) marks.set(handle, "gold");
    }
    const cancel = {
      label: "Cancel",
      onActivate: cancelDraft,
    };
    ui = {
      marks,
      seatMarks,
      lines: [],
      onCard: (object) => press({ kind: "object", handle: object.handle }),
      // A player is chosen by their portrait; the rest of the chip still moves the camera.
      onSeat: () => false,
      ...(paying
        ? {
            layout: "payment" as const,
            primary: {
              label: "Auto Pay",
              onActivate: () => apply(payCast(offers, draft), draft),
            },
            secondary: cancel,
          }
        : draft.stage === "divide"
          ? canConfirmShares(offers, draft)
            ? {
                primary: {
                  label: "Confirm",
                  onActivate: () => apply(confirmShares(offers, draft), draft),
                },
                secondary: null,
              }
            : {
                primary: cancel,
                secondary: null,
              }
          : {
              primary: cancel,
              // The first target has none before it: Cancel is the way out.
              secondary: canGoBack(draft)
                ? {
                    label: "Back",
                    onActivate: () => apply(backCast(draft), draft),
                  }
                : null,
            }),
      // A short screen has no clear place over the table for a divided
      // amount's words, so they stand with the actions instead.
      status:
        short && draft.stage === "divide" && offer.divide
          ? `${offer.divide.ask} · ${sharedOut(draft)}/${offer.divide.total}`
          : null,
    };
  }

  const sourceFace = useMemo((): CastSourceView | null => {
    if (!draft || !offer || !shown) return null;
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
      if (entry.of?.kind === "mode") stepOf.set(entry.of.mode, index);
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
    draft,
    offer,
    shown,
    face?.name,
    face?.src,
    face?.rulesText,
    face?.printed,
  ]);

  const pills = useMemo((): readonly DamagePill[] => {
    if (!draft || !shown || draft.stage !== "divide" || !offer?.divide)
      return NO_PILLS;
    return draft.shares.map((share) => {
      const change = (by: -1 | 1) => () =>
        void apply(adjustShare(offers, draft, share.target, by), draft);
      return {
        key: castTargetKey(share.target),
        anchor: anchorOf(share.target),
        name: describe(share.target),
        caption: null,
        amount: share.amount,
        minus: canShareMinus(offers, draft, share.target) ? change(-1) : null,
        plus: canSharePlus(offers, draft, share.target) ? change(1) : null,
      };
    });
    // The draft and the offers decide every pill.
  }, [draft, shown, offered, castOffers]);

  const seatsOf = (list: readonly CastTarget[]) =>
    list.flatMap((target) => (target.kind === "seat" ? [target.seatId] : []));
  return {
    ui,
    playable: useMemo(
      () => (draft || sent ? NONE : new Set(offered ? offered.split("|") : [])),
      [offered, draft, sent],
    ),
    begin: (handle) =>
      !draft && !sent && apply(beginCast(offers, handle), null),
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
    activeSource: pending?.entry.sourceObject ?? draft?.source ?? null,
    pending,
    lockedTargets: useMemo((): readonly CastTarget[] => {
      if (pending) return pending.entry.targets;
      if (!draft || !shown) return [];
      if (draft.stage === "divide") {
        return draft.shares.map((share) => share.target);
      }
      return draft.targets.filter(
        (target): target is CastTarget => target !== null,
      );
    }, [draft, shown, pending]),
    showCursorArrow: Boolean(
      draft && shown && (draft.stage === "target" || needsMoreShares),
    ),
    sourceFace,
    prompt:
      !draft || !shown
        ? null
        : draft.stage === "payment"
          ? { kind: "payment", cost: offer.cost }
          : draft.stage === "divide" && offer.divide
            ? {
                kind: "target",
                text: `${offer.divide.ask} · ${sharedOut(draft)}/${offer.divide.total}`,
                raised: true,
              }
            : {
                kind: "target",
                text:
                  steps.length > 1 && step
                    ? `${step.ask} · ${draft.step + 1}/${steps.length}`
                    : (step?.ask ?? "Choose a target"),
              },
    modeChoice:
      choosingMode && !peeking && draft && offer?.modes
        ? (() => {
            const printed = face?.src ? (face.printed ?? null) : null;
            const hasPrintedRegions = Boolean(
              face?.src &&
              printed &&
              printed.regions.length >= offer.modes.length,
            );
            return {
              face: {
                name: face?.name ?? "Modal spell",
                src: face?.src,
                printed,
              },
              hasPrintedRegions,
              modes: offer.modes.map((mode, index) => ({
                id: String(mode.mode),
                label: mode.label,
                ...(hasPrintedRegions && printed?.regions[index]
                  ? { region: printed.regions[index] }
                  : {}),
                ...(mode.unavailableReason
                  ? { unavailableReason: mode.unavailableReason }
                  : {}),
              })),
              count: modeCount(offer),
              selected: draft.modes.map(String),
              onChoose: (mode) =>
                apply(chooseCastMode(offers, draft, Number(mode)), draft),
              next:
                modeCount(offer) > 1
                  ? {
                      enabled: canConfirmModes(offers, draft),
                      onActivate: () =>
                        apply(confirmCastModes(offers, draft), draft),
                    }
                  : null,
              onCancel: cancelDraft,
              onPeek: () => setPeeking(true),
            };
          })()
        : null,
    pills,
    dividing: owed !== null,
  };
}

/** How the picker's faces are laid out: their width in design pixels, and how many to a row. */
function useFaceLayout(
  count: number,
  gap: number,
): { width: number; columns: number } {
  const [layout, setLayout] = useState({ width: 316, columns: count });
  useLayoutEffect(() => {
    const measure = () => {
      const density =
        parseFloat(getComputedStyle(document.documentElement).fontSize) / 16;
      // The heading above and the actions beneath are drawn in real pixels,
      // and smaller on a short screen, so the room left is measured the same
      // way and turned into design pixels at the end.
      const chrome = window.innerHeight < 480 ? 150 : 262;
      const fit = (columns: number) => {
        const rows = Math.ceil(count / columns);
        const byHeight =
          (window.innerHeight - chrome - (rows - 1) * (gap + 26)) / rows / 1.4;
        const byWidth =
          (window.innerWidth - 40 - gap * (columns - 1)) / columns;
        // Two rows may scroll rather than draw faces too small to press.
        const least = rows > 1 ? 124 : 0;
        return Math.min(316 * density, byWidth, Math.max(byHeight, least));
      };
      // Four faces stand in one row where they fit, and in two rows on a
      // narrow screen, whichever draws them larger.
      const columns =
        count > 2 && fit(Math.ceil(count / 2)) > fit(count)
          ? Math.ceil(count / 2)
          : count;
      const width = Math.round(Math.max(80, fit(columns) / density));
      setLayout((current) =>
        current.width === width && current.columns === columns
          ? current
          : { width, columns },
      );
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [count, gap]);
  return layout;
}

const COUNT_WORDS = ["none", "one", "two", "three", "four", "five"];

/**
 * Choosing a modal spell's modes, as approved (MC-01, MC-02, MM-01 to
 * MM-05): the complete original card once for each mode, with that mode's
 * own paragraph outlined. A spell that asks for one goes straight on to its
 * targets. A spell that asks for several marks each in gold, unmarks one
 * pressed again, and goes on with Next once exactly enough are marked.
 * View Battlefield hides the choice without ending it; Cancel ends the cast.
 */
export function ModeChoice({
  choice,
}: {
  choice: ModeChoiceView | null;
}): ReactElement {
  const dialog = useRef<HTMLDialogElement>(null);
  const gap = 30;
  const layout = useFaceLayout(choice?.modes.length ?? 2, gap);
  const open = choice !== null;
  useEffect(() => {
    const node = dialog.current;
    if (!node) return;
    if (open && !node.open) node.showModal();
    if (!open && node.open) node.close();
  }, [open]);
  const heading = `Choose ${COUNT_WORDS[choice?.count ?? 1] ?? choice?.count}`;
  return (
    <dialog
      ref={dialog}
      className={s.modeDialog}
      aria-label={heading}
      onClick={(event) => {
        if (event.target === dialog.current) choice?.onCancel();
      }}
      onCancel={(event) => {
        event.preventDefault();
        choice?.onCancel();
      }}
    >
      {choice && (
        <div
          className={s.modeScreen}
          data-mode-count={choice.count}
          onClick={(event) => {
            if (event.target === event.currentTarget) choice.onCancel();
          }}
        >
          <h1 className={s.modeHeading}>{heading}</h1>
          <div className={s.modeFaces}>
            {choice.hasPrintedRegions &&
            choice.face.src &&
            choice.face.printed ? (
              <PrintedModePicker
                image={{
                  src: choice.face.src,
                  name: choice.face.name,
                  width: choice.face.printed.width,
                  height: choice.face.printed.height,
                }}
                modes={choice.modes as readonly PrintedMode[]}
                faceWidth={layout.width}
                columns={layout.columns}
                gap={gap}
                choice={
                  choice.next
                    ? {
                        kind: "multiple",
                        count: choice.count,
                        selected: choice.selected,
                        // The picker reports the whole set; one mode differs.
                        onChange: (ids) => {
                          const changed =
                            ids.find((id) => !choice.selected.includes(id)) ??
                            choice.selected.find((id) => !ids.includes(id));
                          if (changed !== undefined) choice.onChoose(changed);
                        },
                      }
                    : { kind: "one", onChoose: choice.onChoose }
                }
              />
            ) : (
              <div
                className={sheet.fallbackModeCard}
                role="group"
                aria-label={heading}
              >
                <p className={sheet.fallbackModeCardTitle}>
                  {choice.face.name}
                </p>
                <div className={sheet.optionList}>
                  {choice.modes.map((mode) => {
                    const isSelected = choice.selected.includes(mode.id);
                    const disabled =
                      Boolean(mode.unavailableReason) ||
                      (!isSelected &&
                        choice.next !== null &&
                        choice.selected.length >= choice.count);
                    return (
                      <button
                        key={mode.id}
                        type="button"
                        className={sheet.optionButton}
                        data-selected={isSelected ? "true" : undefined}
                        disabled={disabled}
                        onClick={() => choice.onChoose(mode.id)}
                      >
                        <span>{mode.label}</span>
                        {mode.unavailableReason && (
                          <span className={sheet.fallbackModeReason}>
                            {mode.unavailableReason}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
          <div className={s.modeFooter}>
            {choice.next?.enabled ? (
              <ActionButton
                className={s.modeNext}
                onClick={choice.next.onActivate}
              >
                Confirm
              </ActionButton>
            ) : (
              <ActionButton onClick={choice.onCancel}>Cancel</ActionButton>
            )}
          </div>
        </div>
      )}
    </dialog>
  );
}

/** The face beside the table, in the pile's own design pixels. */
const FACE = { width: 230, height: (230 * 680) / 488 };

/**
 * The spell being cast on its complete face, gliding smoothly from where it
 * was dragged to the edge of the stack with a live cursor and locked-in
 * target arrows that track every 3D camera frame.
 */
export function CastSource({
  view,
  stackCount,
  fastMode = false,
  showCursorArrow = false,
  lockedTargets = [],
  castOrigin = null,
  follow,
  clearBottom = 0,
}: {
  view: CastSourceView | null;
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
  const alone = usePilePlace(
    root,
    1,
    clearBottom,
    FACE,
    stackCount > 0 ? "left-upper" : "left",
  );
  const pile = useStackPlace(root, Math.max(stackCount, 1), clearBottom, true);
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
    `${String(follow)}:${alone?.x}:${alone?.y}:${alone?.scale}:${stackCount}:${pile?.x}:${pile?.scale}`,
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

  let place = alone;
  if (alone && pile && stackCount > 0 && !alone.apart) {
    const edge = pile.x - 16;
    const scale = Math.min(alone.scale, Math.max(0.3, (edge - 8) / FACE.width));
    place = {
      scale,
      x: Math.max(8, edge - FACE.width * scale),
      y: alone.y + (alone.scale - scale) * FACE.height,
    };
  }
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
    <div ref={root} className={s.sourceLayer} aria-hidden="true">
      {(lockedArrows.length > 0 || liveArrow) && (
        <TargetArrows links={lockedArrows} cursor={liveArrow} />
      )}
      <AnimatePresence>
        {shown && (
          <motion.div
            key={shown.view.source}
            className={s.sourceFace}
            data-cast-source={shown.view.face.name}
            data-cast-handle={shown.view.source}
            onUpdate={({ x, y }) => {
              if (reduced || typeof x !== "number" || typeof y !== "number") return;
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
              transition: { duration: reduced ? 0 : controlMotion.feedback },
            }}
            transition={
              reduced
                ? { duration: 0 }
                : {
                    type: "spring",
                    stiffness: 230,
                    damping: 25,
                    mass: 0.95,
                  }
            }
          >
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

const SYMBOL_NAMES: Record<string, string> = {
  W: "white",
  U: "blue",
  B: "black",
  R: "red",
  G: "green",
  C: "colourless",
};
const symbolName = (symbol: string): string =>
  SYMBOL_NAMES[symbol]
    ? `one ${SYMBOL_NAMES[symbol]} mana`
    : /^\d+$/.test(symbol)
      ? `${symbol} generic mana`
      : `${symbol} mana`;

/**
 * What the draft waits for, over the table: the target asked for and which
 * of several it is, how much of a divided amount is given out, or Pay with
 * the cost. It names the step only; the cards and portraits carry the choices.
 */
export function CastPrompt({
  prompt,
}: {
  prompt: Casting["prompt"];
}): ReactElement {
  const reduced = useReducedMotion();
  // Target choices communicate directly through the hovering spell card, live cursor arrow,
  // and teal rims with zero text banner clutter. Only explicit mana payments show symbols.
  const paymentPrompt = prompt?.kind === "payment" ? prompt : null;
  return (
    <AnimatePresence mode="wait">
      {paymentPrompt && (
        <motion.div
          key="payment"
          className={s.castPrompt}
          data-cast-prompt="payment"
          initial={reduced ? false : { opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0 }}
          transition={{
            duration: reduced ? 0 : 0.22,
            ease: [0.22, 1, 0.36, 1],
          }}
        >
          <ManaCost
            label="Pay"
            size="payment"
            symbols={costSymbols(paymentPrompt.cost).map((symbol) => ({
              name: symbolName(symbol),
              src: manaSymbolUrl(symbol),
            }))}
          />
        </motion.div>
      )}
    </AnimatePresence>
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
