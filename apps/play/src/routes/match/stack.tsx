import {
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { motion, useReducedMotion } from "motion/react";
import { ChevronDown, ChevronUp } from "@spellwake/ui/icons";
import { controlMotion } from "@spellwake/ui/motion";
import { controlTokens as t } from "@spellwake/ui/tokens";
import {
  clampPhysicalStackScroll,
  maxPhysicalStackScroll,
  resolveCardCursor,
} from "@spellwake/game-scene";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import {
  publicStackEffect,
  stackFaceHandle,
  stackIdentity,
  stackTag,
  stackColumn,
  STACK_CARD as CARD,
  STACK_PEEK as PEEK,
  stackLink,
  type PendingSpell,
} from "../../match/stack-layout";
import { dockedHandHeight, handShownHeight } from "../../match/table-model";
import { useAnchors } from "./anchors";
import { currentObject } from "../../match/automatic-payment";
import type { ReconciledMovementFrame } from "../../match/movement-reconciler";
import { buildCurvedArrow, resolveAnchorTargetPoint } from "./arrows";
import { TargetArrows } from "./TargetArrows";
import type { CardMark, SeatMark } from "./combat";
import * as hud from "./match-hud.css";
import * as s from "./match-table.css";

type WireEntry = PlayerSnapshot["stack"][number];
const STACK_VALUE_SPACE = 122;

const nameOf = (object: PlayerObject | undefined): string | null =>
  object?.identity.kind === "known"
    ? object.identity.characteristics.name
    : null;

/**
 * Which stack item is being read, and what that marks on the table: the
 * player or card it targets. Reading never casts, retargets or passes.
 * Tracks selection and top-of-stack changes by `VisualCardId` when available
 * so opaque handle rotations never drop selection.
 */
export function useStackReading(
  snapshot: PlayerSnapshot,
  movementFrame?: ReconciledMovementFrame | null,
): {
  selectedId: string | null;
  select: (id: string | null) => void;
  marks: ReadonlyMap<string, CardMark>;
  seatMarks: ReadonlyMap<string, SeatMark>;
} {
  const [chosenKey, setChosenKey] = useState<string | null>(null);
  const stackKeyOf = useCallback(
    (entry: WireEntry): string =>
      movementFrame?.stackVisualIds.get(entry.handle) ?? entry.handle,
    [movementFrame],
  );
  const topEntry = snapshot.stack.findLast((entry) => !entry.awaitingPayment);
  const topKey = topEntry ? stackKeyOf(topEntry) : undefined;
  // A new response always comes forward, even when we were reading an older spell.
  useLayoutEffect(() => setChosenKey(null), [topKey]);
  const select = useCallback(
    (handle: string | null) => {
      if (!handle) {
        setChosenKey(null);
        return;
      }
      const entry = snapshot.stack.find(
        (item) => !item.awaitingPayment && item.handle === handle,
      );
      setChosenKey(entry ? stackKeyOf(entry) : handle);
    },
    [snapshot.stack, stackKeyOf],
  );
  const selected = snapshot.stack.find(
    (entry) =>
      !entry.awaitingPayment &&
      (entry.handle === chosenKey || stackKeyOf(entry) === chosenKey),
  );
  return useMemo(
    () => ({
      selectedId: selected?.handle ?? null,
      select,
      marks: new Map(
        (selected?.targets ?? []).flatMap((entry) =>
          entry.kind === "object" ? [[entry.handle, "linked"] as const] : [],
        ),
      ),
      seatMarks: new Map(
        (selected?.targets ?? []).flatMap((target) =>
          target.kind === "seat" ? [[target.seatId, "marked"] as const] : [],
        ),
      ),
    }),
    [selected, select],
  );
}

/** Both the draft and the committed pile read the same turn dock and card geometry. */
export function useStackColumn(
  host: RefObject<HTMLDivElement | null>,
  count: number,
  clearBottom: number,
  casting: boolean,
) {
  type Bounds = Omit<Parameters<typeof stackColumn>[0], "count" | "casting">;
  const [bounds, setBounds] = useState<Bounds | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const stage = host.current?.parentElement?.getBoundingClientRect();
      if (!stage || stage.width === 0) return;
      const rect = (name: string) =>
        document
          .querySelector(`[data-frame="${name}"]`)
          ?.getBoundingClientRect();
      const side = rect("hud-side");
      const players = rect("hud-players");
      const portrait = !!side && side.width > stage.width * 0.6;
      const upperDock = !!side && side.top - stage.top < stage.height * 0.45;
      const lowerEdge =
        side && !upperDock
          ? side.top - stage.top - 14
          : stage.height - clearBottom - 12;
      // A short landscape viewport docks the turn controls at the upper right.
      // Place the column against their inner edge, clear of both player portraits.
      const adjacent =
        side && upperDock && lowerEdge - (side.bottom - stage.top) < 260;
      const floor =
        lowerEdge -
        (portrait
          ? dockedHandHeight(stage)
          : adjacent
            ? handShownHeight(stage)
            : 0);
      const top =
        upperDock && !adjacent
          ? side.bottom - stage.top
          : portrait || adjacent
            ? (players?.bottom ?? stage.top) - stage.top
            : Math.min(68, stage.height * 0.1);
      const compact = portrait && stage.width <= 660;
      const availableWidth =
        portrait || !side ? stage.width * 0.29 : side.width * 0.92;
      const anchor =
        !side || portrait
          ? { right: stage.width - 12 }
          : adjacent
            ? { right: side.left - stage.left - 10 }
            : { center: side.left - stage.left + side.width / 2 };
      setBounds({
        width: stage.width,
        height: stage.height,
        anchor,
        availableWidth,
        ceiling: top,
        floor,
        compact,
      });
    };
    measure();
    const observer = new ResizeObserver(measure);
    const side = document.querySelector('[data-frame="hud-side"]');
    if (side) observer.observe(side);
    // A resource strip can appear or wrap without a viewport or dock resize.
    const players = document.querySelector('[data-frame="hud-players"]');
    if (players) observer.observe(players);
    if (host.current?.parentElement) observer.observe(host.current.parentElement);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [host, clearBottom]);
  return useMemo(
    () =>
      bounds &&
      stackColumn({
        ...bounds,
        count,
        casting,
        ceiling:
          bounds.ceiling +
          (bounds.compact && !casting ? 46 : bounds.height < 540 ? 22 : 34),
      }),
    [bounds, count, casting],
  );
}

/**
 * Lightweight zero-card-rendering HTML chrome paired with the live persistent
 * 3D Stack actors rendered in Foreground space by `live-match-scene.ts`.
 *
 * Owns ONLY:
 * - The "Stack" caption & compact-portrait fold button
 * - Transparent accessible hit strips aligned 1:1 over the 3D stack actors
 *   (hover elevates the actual 3D stack actor; click targets or lifts into
 *   physical 3D inspection)
 * - Target arrows and mana-payment flight arcs
 *
 * ZERO `CompactSpellStack`, ZERO `OriginalCardFace`, ZERO HTML hover preview `<img>`,
 * ZERO WAAPI/Motion entrance overrides.
 */
export function MatchStack({
  snapshot,
  movementFrame = null,
  seatNames,
  isMultiFace,
  selectedId,
  onSelect,
  onInspect,
  place: providedPlace,
  inspectedStackHandle = null,
  scrollOffset = 0,
  onScrollOffsetChange,
  onHoverStackItem,
  folded: providedFolded,
  onExpandedChange,
  pending = null,
  targets = null,
  locked = false,
  suspended = false,
  casting = false,
  activationPayment,
  previewTargets,
  fastMode = false,
  follow,
  clearBottom = 0,
}: {
  snapshot: PlayerSnapshot;
  movementFrame?: ReconciledMovementFrame | null | undefined;
  seatNames: ReadonlyMap<string, string>;
  isMultiFace?: (object: PlayerObject) => boolean;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  onInspect: (handle: string, rect: DOMRect) => void;
  place?: ReturnType<typeof stackColumn>["stack"] | null | undefined;
  inspectedStackHandle?: string | null | undefined;
  scrollOffset?: number | undefined;
  onScrollOffsetChange?: ((next: number) => void) | undefined;
  onHoverStackItem?: ((handle: string | null) => void) | undefined;
  folded?: boolean | undefined;
  onExpandedChange?: ((expanded: boolean) => void) | undefined;
  pending?: PendingSpell | null;
  targets?: {
    ids: ReadonlySet<string>;
    choose: (handle: string) => void;
  } | null;
  locked?: boolean;
  suspended?: boolean;
  casting?: boolean;
  previewTargets?: {
    source: string | undefined;
    targets: WireEntry["targets"];
  } | undefined;
  activationPayment?: { source: string; paySources: readonly string[] } | null;
  fastMode?: boolean;
  follow: unknown;
  clearBottom?: number;
}): ReactElement {
  const objects = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const stackZone = snapshot.zones.find((zone) => zone.zoneType === "stack");
  const spells = useMemo(
    () => new Set(stackZone?.visibility === "visible" ? stackZone.objects : []),
    [stackZone],
  );

  const listboxRef = useRef<HTMLDivElement>(null);
  const arrowLayer = useRef<HTMLDivElement>(null);
  const optPrefix = useId();
  const prefersReduced = useReducedMotion();
  const reduced = fastMode || prefersReduced;
  const entries = useMemo(
    () => snapshot.stack.filter((entry) => !entry.awaitingPayment),
    [snapshot.stack],
  );
  const measuredPlace = useStackColumn(
    arrowLayer,
    entries.length,
    clearBottom,
    casting,
  )?.stack;
  const place = providedPlace ?? measuredPlace;

  const [localExpanded, setLocalExpanded] = useState(false);
  const compact = Boolean(place?.compactStack && !pending && !targets && !locked);
  const folded = providedFolded ?? (compact && !localExpanded);
  useLayoutEffect(() => {
    if (!entries.length || !compact) {
      setLocalExpanded(false);
      onExpandedChange?.(false);
    }
  }, [entries.length, compact, onExpandedChange]);

  const [hoveredHandle, setHoveredHandle] = useState<string | null>(null);
  const setHover = (next: string | null) => {
    setHoveredHandle((prev) => (prev === next ? prev : next));
    onHoverStackItem?.(next);
  };
  useLayoutEffect(() => {
    if (folded || suspended || locked || pending || Boolean(inspectedStackHandle)) {
      setHover(null);
    }
  }, [folded, suspended, locked, pending, inspectedStackHandle]);

  const reading = pending || folded ? null : selectedId;
  const committed =
    entries.find((entry) => entry.handle === (hoveredHandle ?? reading)) ??
    entries.at(-1);
  const active = useMemo(() => {
    const affected =
      previewTargets &&
      entries.find((entry) => entry.handle === previewTargets.source);
    return affected && previewTargets
      ? { ...affected, targets: previewTargets.targets }
      : committed;
  }, [committed, entries, previewTargets]);

  const targetAnchors = useMemo(() => {
    const names = new Set<string>();
    if (active?.targets.length) {
      names.add(`stack:${active.handle}`);
      for (const target of active.targets) {
        if (target.kind === "seat") {
          names.add(`seat-board:${target.seatId}`);
          names.add(`seat:${target.seatId}`);
        } else {
          names.add(
            `${target.kind === "object" ? "card" : "stack"}:${target.handle}`,
          );
        }
      }
    }
    return [...names];
  }, [active]);

  const { rects, width, height } = useAnchors(
    arrowLayer,
    targetAnchors,
    `${String(follow)}:${place?.x}:${place?.y}:${place?.scale}:${folded}:${reading}:${hoveredHandle}:${scrollOffset}`,
  );

  const arrows = useMemo(() => {
    if (!active) return [];
    const source = rects.get(`stack:${active.handle}`);
    if (!source) return [];
    const from = {
      x: source.left + source.width / 2,
      y: source.top + source.height / 2,
    };
    return active.targets.flatMap((target, index) => {
      const key =
        target.kind === "seat"
          ? `seat:${target.seatId}`
          : `${target.kind === "object" ? "card" : "stack"}:${target.handle}`;
      const stackTarget = target.kind === "stack" && rects.get(key);
      const to = resolveAnchorTargetPoint(rects, width, height, key);
      const geom = stackTarget
        ? stackLink(source, stackTarget)
        : to
          ? buildCurvedArrow(from, to)
          : null;
      return geom ? [{ id: `${active.handle}:${index}:${key}`, geom }] : [];
    });
  }, [active, rects, width, height]);

  // Mana-payment energy arcs from tapped mana sources to the newly committed 3D stack card.
  const previous = useRef<{
    pending: PendingSpell | null;
    snapshot: PlayerSnapshot;
    movementFrame: ReconciledMovementFrame | null;
  }>({ pending: null, snapshot, movementFrame });
  const paymentStart = useRef<{
    snapshot: PlayerSnapshot;
    objectVisualIds: ReadonlyMap<string, string> | undefined;
  } | null>(null);
  const [payment, setPayment] = useState<{
    key: string;
    paths: string[];
  } | null>(null);
  const stackKeyOf = useCallback(
    (entry: { handle: string }): string =>
      movementFrame?.stackVisualIds.get(entry.handle) ?? entry.handle,
    [movementFrame],
  );
  useLayoutEffect(() => {
    const prior = previous.current;
    if ((pending || activationPayment) && !paymentStart.current) {
      paymentStart.current = {
        snapshot: prior.snapshot,
        objectVisualIds: prior.movementFrame?.objectVisualIds,
      };
    }
    const before = paymentStart.current?.snapshot ?? prior.snapshot;
    const beforeVisualIds =
      paymentStart.current?.objectVisualIds ?? prior.movementFrame?.objectVisualIds;
    if (!pending && !activationPayment) paymentStart.current = null;
    previous.current = { pending, snapshot, movementFrame };

    if (
      movementFrame &&
      (movementFrame.continuityMode === "snapshot-reset" ||
        movementFrame.continuityMode === "replay-seek")
    ) {
      setPayment(null);
      return;
    }

    const stage = arrowLayer.current?.getBoundingClientRect();
    if (!stage || !place || reduced) return;
    const top = entries.at(-1);
    if (!top) {
      setPayment(null);
      return;
    }
    const topEnteredViaMovements = (() => {
      if (movementFrame) {
        if (movementFrame.continuityMode !== "forward") return false;
        const enteredEvent = movementFrame.events.some(
          (ev) =>
            (ev.reason === "cast-commit" ||
              ev.reason === "cast-announce" ||
              ev.reason === "spell-copy-created") &&
            ev.destinations.some(
              (dst) =>
                dst.zone === "stack" &&
                (dst.stackHandle === top.handle ||
                  (top.sourceObject && dst.handle === top.sourceObject)),
            ),
        );
        if (enteredEvent) return true;
        const topVid = movementFrame.stackVisualIds.get(top.handle);
        if (topVid && prior.movementFrame) {
          for (const vid of prior.movementFrame.stackVisualIds.values()) {
            if (vid === topVid) return false;
          }
          return true;
        }
        return false;
      }
      const priorCount = prior.snapshot.stack.filter(
        (entry) => !entry.awaitingPayment,
      ).length;
      return entries.length > priorCount;
    })();
    const accepted =
      !entries.some((entry) => entry.newest && entry !== top) &&
      !pending &&
      top.controllerSeatId === snapshot.viewerSeatId &&
      top.sourceObject &&
      topEnteredViaMovements;
    if (!accepted) {
      setPayment((curr) => {
        if (!curr) return null;
        return entries.some((entry) => stackKeyOf(entry) === curr.key) ? curr : null;
      });
      return;
    }

    const peeks = Math.min(Math.max(entries.length - 1, 0), PEEK.most);
    const x = place.x + (CARD.width / 2) * place.scale;
    const y = place.y + (peeks * PEEK.y + CARD.height / 2) * place.scale;

    const seat = snapshot.viewerSeatId;
    const pool = (view: PlayerSnapshot) =>
      view.players.find((player) => player.seatId === seat)?.manaPool ?? [];
    const remaining = pool(snapshot);
    const spent = pool(before).some(
      (mana) =>
        Number(mana.amount) >
        Number(
          remaining.find((entry) => entry.color === mana.color)?.amount ?? 0,
        ),
    );
    const sources =
      prior.pending?.paySources ?? activationPayment?.paySources ?? [];
    const anchors = sources.flatMap((id) => {
      const obj =
        currentObject(before, snapshot, id, false, {
          before: beforeVisualIds,
          now: movementFrame?.objectVisualIds,
        }) ??
        currentObject(prior.snapshot, snapshot, id, false, {
          before: prior.movementFrame?.objectVisualIds,
          now: movementFrame?.objectVisualIds,
        });
      return obj ? ["card:" + obj.handle] : [];
    });
    if (spent) anchors.push("seat-board:" + seat);
    const paths = anchors.flatMap((anchor) => {
      const rect = document
        .querySelector(`[data-anchor="${CSS.escape(anchor)}"]`)
        ?.getBoundingClientRect();
      if (!rect) return [];
      const sx = rect.left - stage.left + rect.width / 2;
      const sy = rect.top - stage.top + rect.height / 2;
      if (sx < 0 || sx > stage.width || sy < 0 || sy > stage.height) return [];
      return [
        `M${sx} ${sy} Q${(sx + x) / 2} ${Math.min(y, sy) - 40} ${x} ${y}`,
      ];
    });
    if (paths.length) setPayment({ key: stackKeyOf(top), paths });
  }, [snapshot, movementFrame, entries, pending, activationPayment, place, reduced, stackKeyOf]);

  const maxScroll = maxPhysicalStackScroll(entries.length, PEEK.most);
  const clampedScroll = clampPhysicalStackScroll(
    scrollOffset,
    entries.length,
    PEEK.most,
  );
  const visibleCount = Math.min(entries.length, PEEK.most + 1);
  const visibleEntries = entries.slice(
    clampedScroll,
    clampedScroll + visibleCount,
  );

  const itemMetadata = useMemo(
    () =>
      entries.map((entry) => {
        const faceHandle = stackFaceHandle(entries, entry);
        const source = faceHandle ? objects.get(faceHandle) : undefined;
        const name = nameOf(source);
        const controllerName = seatNames.get(entry.controllerSeatId) ?? "";
        const isSpell =
          !entry.oracleText && faceHandle !== null && spells.has(faceHandle);
        const spellFace =
          source &&
          name &&
          isSpell &&
          isMultiFace?.(source) &&
          !name.includes("//")
            ? name
            : undefined;
        const tag = stackTag(entry, source) ?? spellFace;
        const displayTitle = name ?? entry.label;
        const effect = isSpell ? "" : publicStackEffect(entry, source);
        return {
          entry,
          isSpell,
          title: tag ? `${displayTitle}, ${tag}` : displayTitle,
          tag,
          controllerName,
          effect,
        };
      }),
    [entries, objects, seatNames, spells, isMultiFace],
  );
  const metaByHandle = useMemo(
    () => new Map(itemMetadata.map((m) => [m.entry.handle, m] as const)),
    [itemMetadata],
  );

  const topMeta = itemMetadata.at(-1);
  const topName = topMeta
    ? topMeta.tag === undefined
      ? topMeta.title
      : `${topMeta.tag} · ${topMeta.title.replace(`, ${topMeta.tag}`, "")}`
    : "";
  const activeTargets =
    active?.targets.flatMap((target) => {
      if (target.kind === "seat") return seatNames.get(target.seatId) ?? [];
      if (target.kind === "object")
        return nameOf(objects.get(target.handle)) ?? [];
      return stackIdentity(entries, target.handle, objects) ?? [];
    }) ?? [];

  const selectedIndex = reading
    ? entries.findIndex((entry) => entry.handle === reading)
    : -1;
  const currentEntry =
    (selectedIndex >= 0 ? entries[selectedIndex] : entries.at(-1)) ?? null;

  const stepSelection = (delta: number) => {
    if (!entries.length) return;
    const base = selectedIndex < 0 ? entries.length - 1 : selectedIndex;
    const nextIdx = Math.max(0, Math.min(entries.length - 1, base + delta));
    const nextEntry = entries[nextIdx]!;
    onSelect(nextEntry.handle);
    if (maxScroll > 0 && onScrollOffsetChange) {
      if (nextIdx < clampedScroll) onScrollOffsetChange(nextIdx);
      else if (nextIdx >= clampedScroll + visibleCount) {
        onScrollOffsetChange(nextIdx - visibleCount + 1);
      }
    }
  };

  const activateHandle = (
    handle: string,
    node: HTMLElement | null,
    inspectOnly = false,
  ) => {
    setHover(null);
    const rect = node?.getBoundingClientRect() ?? new DOMRect();
    if (!inspectOnly && targets?.ids.has(handle)) {
      targets.choose(handle);
    } else {
      onInspect(handle, rect);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!entries.length) return;
    switch (event.key) {
      case "PageUp":
        stepSelection(-PEEK.most);
        break;
      case "PageDown":
        stepSelection(PEEK.most);
        break;
      case "ArrowLeft":
      case "ArrowUp":
        stepSelection(-1);
        break;
      case "ArrowRight":
      case "ArrowDown":
        stepSelection(1);
        break;
      case "Home":
        onSelect(entries[0]!.handle);
        if (maxScroll > 0) onScrollOffsetChange?.(0);
        break;
      case "End":
        onSelect(entries[entries.length - 1]!.handle);
        if (maxScroll > 0) onScrollOffsetChange?.(maxScroll);
        break;
      case "Enter":
      case " ": {
        if (currentEntry && !event.repeat) {
          const node = document.getElementById(
            `${optPrefix}-${currentEntry.handle}`,
          );
          activateHandle(currentEntry.handle, node);
        }
        break;
      }
      case "Escape":
        onSelect(null);
        break;
      default:
        return;
    }
    event.preventDefault();
    event.stopPropagation();
  };

  const cardWidth = place ? CARD.width * place.scale : CARD.width;
  const cardHeight = place ? CARD.height * place.scale : CARD.height;
  const stepPx = place ? PEEK.y * place.scale : PEEK.y;
  const listHeight =
    cardHeight + Math.max(0, visibleEntries.length - 1) * stepPx;

  return (
    <>
      <div
        ref={arrowLayer}
        className={s.sourceLayer}
        aria-hidden="true"
        style={
          active?.targets.some((target) => target.kind === "stack")
            ? { zIndex: 5 }
            : undefined
        }
      >
        {arrows.length > 0 && active && (
          <TargetArrows
            links={arrows}
            stack
            source={rects.get(`stack:${active.handle}`)}
          />
        )}
        {payment && !reduced && active && payment.key === stackKeyOf(active) && (
          <svg width="100%" height="100%">
            {payment.paths.map((path, i) => (
              <motion.path
                key={payment.key + i}
                d={path}
                stroke={t.ink.goldBright}
                strokeWidth={4}
                strokeLinecap="round"
                fill="none"
                initial={{ pathLength: 0, pathOffset: 0, opacity: 0 }}
                animate={{
                  pathLength: [0, 0.25, 0],
                  pathOffset: [0, 0.4, 1],
                  opacity: [0, 1, 0],
                }}
                transition={{
                  duration: controlMotion.settle * 2,
                  delay: Math.min(i, 6) * 0.04,
                }}
                onAnimationComplete={() => {
                  if (i === payment.paths.length - 1) {
                    setPayment((p) => (p === payment ? null : p));
                  }
                }}
              />
            ))}
          </svg>
        )}
      </div>

      {entries.length > 0 && place && (
        <div
          inert={suspended}
          className={s.pileHost}
          data-physical-stack={entries.length}
          data-stack-placement="side"
          data-pending-spell={pending?.entry.sourceObject ?? undefined}
          role="group"
          aria-label={
            activeTargets.length
              ? `Stack, targeting ${activeTargets.join(", ")}`
              : "Stack"
          }
          style={
            folded && place.compactStack
              ? {
                  left: place.compactStack.x,
                  top: place.compactStack.y,
                  zIndex: 5,
                }
              : { left: place.x, top: place.y }
          }
        >
          <div
            className={hud.stackPile}
            data-folded={folded || undefined}
            style={
              {
                "--stack-value-space": `${STACK_VALUE_SPACE}px`,
              } as CSSProperties
            }
          >
            {compact ? (
              <div className={hud.stackHeading}>
                {!folded && <span className={hud.stackCount}>Stack</span>}
                <button
                  type="button"
                  data-item={folded ? entries.at(-1)?.handle : undefined}
                  className={hud.stackExpand}
                  aria-label={
                    folded
                      ? `Expand stack (${entries.length}), ${topName}`
                      : "Collapse stack"
                  }
                  aria-expanded={!folded}
                  onClick={() => {
                    const next = !localExpanded;
                    setLocalExpanded(next);
                    onExpandedChange?.(next);
                  }}
                >
                  {folded ? (
                    <>
                      <span>Stack</span>
                      <ChevronDown size={15} />
                      <small>{topName}</small>
                    </>
                  ) : (
                    <ChevronUp size={17} />
                  )}
                </button>
              </div>
            ) : (
              <div className={hud.cardCaption}>Stack</div>
            )}

            {!folded && (
              <div
                ref={listboxRef}
                role="listbox"
                aria-label="Inspect stack"
                tabIndex={0}
                className={hud.physicalStackListbox}
                aria-activedescendant={
                  currentEntry ? `${optPrefix}-${currentEntry.handle}` : undefined
                }
                style={{ width: cardWidth, height: listHeight }}
                onWheel={(event) => {
                  if (maxScroll <= 0 || !onScrollOffsetChange || event.ctrlKey) return;
                  if (Math.abs(event.deltaY) < 2) return;
                  event.preventDefault();
                  event.stopPropagation();
                  const dir = event.deltaY > 0 ? 1 : -1;
                  onScrollOffsetChange(
                    clampPhysicalStackScroll(
                      clampedScroll + dir,
                      entries.length,
                      PEEK.most,
                    ),
                  );
                }}
                onPointerLeave={() => setHover(null)}
                onPointerDownCapture={() => setHover(null)}
                onKeyDown={handleKeyDown}
              >
                {visibleEntries.map((entry, windowIdx) => {
                  const globalIdx = clampedScroll + windowIdx;
                  const isFront = globalIdx === entries.length - 1;
                  const isWindowBottom = windowIdx === visibleEntries.length - 1;
                  const isOffered = Boolean(targets?.ids.has(entry.handle));
                  const isSelected = reading === entry.handle;
                  const isReserved = inspectedStackHandle === entry.handle;
                  const meta = metaByHandle.get(entry.handle);
                  const cursor = resolveCardCursor({
                    targetKind: "card",
                    targetingActive: Boolean(targets),
                    targetable: isOffered,
                    interactive: !isReserved,
                    disabled: isReserved,
                  });
                  return (
                    <button
                      key={entry.handle}
                      id={`${optPrefix}-${entry.handle}`}
                      type="button"
                      role="option"
                      aria-selected={isSelected}
                      aria-posinset={globalIdx + 1}
                      aria-setsize={entries.length}
                      aria-description={
                        meta && !meta.isSpell && meta.effect
                          ? `${entry.label}. ${meta.effect}`
                          : undefined
                      }
                      aria-label={`${meta?.title ?? entry.label}, ${meta?.controllerName ?? ""}${isOffered ? ", available target" : ""}`}
                      data-item={entry.handle}
                      data-front={isFront || undefined}
                      data-ability={!meta?.isSpell || undefined}
                      data-chosen-x={entry.chosenX}
                      data-stack-tag={meta?.tag}
                      data-offered={isOffered || undefined}
                      data-reserved-slot={isReserved ? "true" : undefined}
                      data-card-cursor={cursor}
                      className={hud.physicalStackHit}
                      style={{
                        top: windowIdx * stepPx,
                        height: isWindowBottom ? cardHeight : stepPx,
                        zIndex: windowIdx + 1,
                      }}
                      onPointerEnter={(event) => {
                        if (
                          event.pointerType !== "mouse" ||
                          event.buttons ||
                          locked ||
                          pending ||
                          Boolean(inspectedStackHandle)
                        ) {
                          return;
                        }
                        setHover(entry.handle);
                      }}
                      onClick={(event) =>
                        activateHandle(entry.handle, event.currentTarget)
                      }
                      onContextMenu={(event) => {
                        event.preventDefault();
                        event.stopPropagation();
                        activateHandle(entry.handle, event.currentTarget, true);
                      }}
                    />
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );
}
