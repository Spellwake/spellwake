import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import {
  CompactSpellStack,
  resolveFramePalette,
  type CardFrameAccent,
  type StackEntry,
} from "@spellwake/ui";
import {
  PENDING_STACK_HANDLE,
  partitionStackEntries,
} from "../../match/stack-layout";
import { useAnchors } from "./anchors";
import { buildCurvedArrow, resolveAnchorTargetPoint } from "./arrows";
import type { CardMark, SeatMark } from "./combat";
import * as hud from "./match-hud.css";
import * as s from "./match-table.css";

type WireEntry = PlayerSnapshot["stack"][number];
type StackTargetValue = WireEntry["targets"][number];
const PENDING = PENDING_STACK_HANDLE;

/** The pile's own card size at true 63:88 MTG aspect ratio. */
const CARD = { width: 178, height: 249 };
/** Outer dimensions of the right-edge Stack frame (padding + watermark header + card). */
const SIDE_STACK_FRAME = { width: CARD.width + 24, height: CARD.height + 46 };
/** Card top-left offset inside the Stack frame (10px padding + border + watermark + gap). */
const SIDE_FRAME_CARD_OFFSET = { x: 12, y: 34 };
/** How far each older card shows above and to the left of the one in front. */
const PEEK = { x: 21, y: 20, most: 5 };
/** Extra leftward allowance per peek inside the frame to clear CompactSpellStack's -7deg card tilt. */
const SIDE_PEEK_X = 38;

/** Map a known object's printed characteristics to a stack trigger frame accent. */
function stackFrameAccent(
  characteristics:
    | { name: string; typeLine: string; rulesText: string; manaCost: string | null }
    | undefined,
): CardFrameAccent {
  if (!characteristics) return "gold";
  const key = resolveFramePalette(
    {
      name: characteristics.name,
      typeLine: characteristics.typeLine,
      oracleText: characteristics.rulesText,
      manaCost: characteristics.manaCost,
    },
    "auto",
  ).key;
  if (
    key === "W" ||
    key === "U" ||
    key === "B" ||
    key === "R" ||
    key === "G" ||
    key === "gold" ||
    key === "artifact" ||
    key === "colorless" ||
    key === "land"
  ) {
    return key;
  }
  return "gold";
}

const nameOf = (object: PlayerObject | undefined): string | null =>
  object?.identity.kind === "known"
    ? object.identity.characteristics.name
    : null;

/** A spell is its own card on the stack; anything else is an ability of its source. */
function abilityType(label: string): string {
  if (/trigger/i.test(label)) return "Triggered ability";
  if (/activat/i.test(label)) return "Activated ability";
  return "Ability";
}

/**
 * Which stack item is being read, and what that marks on the table: the
 * player or card it targets. Reading never casts, retargets or passes.
 */
export function useStackReading(snapshot: PlayerSnapshot): {
  selectedId: string | null;
  select: (id: string | null) => void;
  marks: ReadonlyMap<string, CardMark>;
  seatMarks: ReadonlyMap<string, SeatMark>;
} {
  const [chosen, select] = useState<string | null>(null);
  // An item that has left the stack is no longer being read.
  const selected = snapshot.stack.find((entry) => entry.handle === chosen);
  const target = selected?.targets[0];
  return useMemo(
    () => ({
      selectedId: selected?.handle ?? null,
      select,
      marks:
        target?.kind === "object"
          ? new Map([[target.handle, "ivory" as const]])
          : new Map(),
      seatMarks:
        target?.kind === "seat"
          ? new Map([[target.seatId, "marked" as const]])
          : new Map(),
    }),
    [selected, target],
  );
}

interface Place {
  x: number;
  y: number;
  scale: number;
  /** Placed at the left edge, away from the turn panel and the pile. */
  apart?: boolean;
}

/**
 * Where the pile sits: under the turn panel on a wide screen, and under the
 * players along the right edge when the panel is docked below. It keeps clear
 * of the hand and shrinks before it would leave the table.
 */
export function usePilePlace(
  host: RefObject<HTMLDivElement | null>,
  count: number,
  clearBottom: number,
  /** What is being placed, in the pile's design pixels: the pile's own card when absent. */
  card: { width: number; height: number } = CARD,
  /**
   * Where it goes with no room under the turn panel, as on a phone held
   * sideways: beside the panel, or at the table's left edge, clear of the
   * cards. Two things share that edge as its upper and lower parts.
   */
  crowded: "beside" | "left" | "left-upper" | "left-lower" = "beside",
  /** True when the pile is wrapped in the Stack frame that already reserves peek padding internally. */
  framed = false,
): Place | null {
  const [place, setPlace] = useState<Place | null>(null);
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
      const density =
        parseFloat(getComputedStyle(document.documentElement).fontSize) / 16;
      const peeks = Math.min(Math.max(count - 1, 0), PEEK.most);
      const peekX = framed ? SIDE_PEEK_X : PEEK.x;
      const frameW = card.width + (framed ? peeks * peekX : 0);
      const under = (players?.bottom ?? stage.top) - stage.top;
      const floor = stage.height - clearBottom - 10;
      const fit = (top: number, right: number, most: number): Place => {
        // The oldest card peeks above the front one, so the room is shared.
        const room = Math.max(floor - top, 60);
        // On a short screen the pile never takes more than half the height.
        const tall = card.height + peeks * PEEK.y;
        const scale = Math.max(
          0.42,
          Math.min(most, room / tall, (stage.height * 0.5) / tall),
        );
        return {
          scale,
          x: right - frameW * scale,
          y: framed ? top : top + peeks * PEEK.y * scale,
        };
      };
      const aside = (top: number): Place => {
        const column = Math.max(floor - top, 60);
        const tall = card.height + peeks * PEEK.y;
        if (crowded === "left-upper") {
          const scale = Math.min(density, (column * 0.56) / tall);
          return { scale, x: 12, y: top, apart: true };
        }
        if (crowded === "left-lower") {
          const scale = Math.min(density, (column * 0.4) / tall);
          return {
            scale,
            // Room for the older cards, which show more while offered as targets.
            x: 12 + (peeks > 0 ? Math.max(peeks * PEEK.x, 50) : 0) * scale,
            y: floor - card.height * scale,
            apart: true,
          };
        }
        return { ...fit(top, 0, density), x: 12, apart: true };
      };
      const bottomDockedDesktop =
        Boolean(side) &&
        side!.width < stage.width * 0.5 &&
        side!.top - stage.top > stage.height * 0.45;
      const phoneDocked = !side || (side.width >= stage.width * 0.5 && side.top - stage.top > stage.height * 0.45);
      let next: Place;
      if (bottomDockedDesktop && side) {
        // Desktop Rev 2: stack cascades cleanly directly ABOVE the bottom-right Turn/Phase dock.
        const ceiling = under + 18;
        const dockTop = Math.max(ceiling + 90, side.top - stage.top - 18);
        const availH = Math.max(80, dockTop - ceiling);
        const tall = card.height + peeks * PEEK.y;
        const scale = Math.max(
          0.52,
          Math.min(density, availH / tall, (stage.height * 0.44) / tall),
        );
        const rightEdge = side.right - stage.left - 12;
        next = {
          scale,
          x: rightEdge - frameW * scale,
          y: dockTop - tall * scale,
        };
      } else if (phoneDocked) {
        // A phone: small, along the right edge under the players.
        const most = Math.min(density, (stage.width * 0.27) / card.width);
        next = fit(under + 14, stage.width - 14, most);
      } else if (side) {
        const below = fit(
          side.bottom - stage.top + 28 * density,
          side.right - stage.left - 46 * density,
          density,
        );
        // With no room under the panel, the pile stands beside it instead.
        next =
          below.scale >= density * 0.8
            ? below
            : crowded === "beside"
              ? fit(under + 16, side.left - stage.left - 20, density)
              : aside(under + 12);
      } else {
        next = fit(under + 14, stage.width - 14, density);
      }
      setPlace((current) =>
        current &&
        Math.abs(current.x - next.x) < 0.5 &&
        Math.abs(current.y - next.y) < 0.5 &&
        Math.abs(current.scale - next.scale) < 0.005 &&
        current.apart === next.apart
          ? current
          : next,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    const side = document.querySelector('[data-frame="hud-side"]');
    if (side) observer.observe(side);
    // A resource strip can appear or wrap without a viewport or dock resize.
    const players = document.querySelector('[data-frame="hud-players"]');
    if (players) observer.observe(players);
    if (host.current?.parentElement)
      observer.observe(host.current.parentElement);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [host, count, clearBottom, card.width, card.height, crowded, framed]);
  return place;
}

/**
 * Centered front-of-you placement above the viewer's hand for spells on your turn,
 * aligned with the pending cast hover position so cast cards never jump to the side.
 */
export function useFrontPilePlace(
  host: RefObject<HTMLDivElement | null>,
  count: number,
  clearBottom: number,
  card: { width: number; height: number } = CARD,
): Place | null {
  const [place, setPlace] = useState<Place | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const stage = host.current?.parentElement?.getBoundingClientRect();
      if (!stage || stage.width === 0) return;
      const players = document
        .querySelector('[data-frame="hud-players"]')
        ?.getBoundingClientRect();
      const peeks = Math.min(Math.max(count - 1, 0), PEEK.most);
      const ceiling = (players?.bottom ?? stage.top) - stage.top + 18;
      const bottomClear = Math.max(
        clearBottom + 24,
        stage.height <= 700 ? 136 : Math.min(220, stage.height * 0.2),
      );
      const floor = stage.height - bottomClear;
      const availH = Math.max(110, floor - ceiling);
      const tall = card.height + peeks * PEEK.y;
      // Balanced viewport-proportional card height: readable without crowding the board.
      const desiredCardH = Math.min(Math.max(stage.height * 0.27, 200), 335);
      const targetScale = desiredCardH / card.height;
      const scale = Math.max(
        0.54,
        Math.min(
          targetScale,
          availH / tall,
          (stage.height * 0.38) / tall,
          (stage.width * 0.22) / card.width,
        ),
      );
      const next: Place = {
        scale,
        x: (stage.width - card.width * scale) / 2,
        y: Math.max(
          ceiling + peeks * PEEK.y * scale,
          floor - card.height * scale,
        ),
      };
      setPlace((current) =>
        current &&
        Math.abs(current.x - next.x) < 0.5 &&
        Math.abs(current.y - next.y) < 0.5 &&
        Math.abs(current.scale - next.scale) < 0.005
          ? current
          : next,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (host.current?.parentElement) {
      observer.observe(host.current.parentElement);
    }
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [host, count, clearBottom, card.width, card.height]);
  return place;
}

function StackPile({
  placement,
  entries,
  objects,
  spells,
  seatNames,
  faceOf,
  reading,
  onSelect,
  onInspectStack,
  pending,
  targets,
  locked,
  aside,
  follow,
  clearBottom,
}: {
  placement: "front" | "side";
  entries: readonly WireEntry[];
  objects: ReadonlyMap<string, PlayerObject>;
  spells: ReadonlySet<string>;
  seatNames: ReadonlyMap<string, string>;
  faceOf: (object: PlayerObject) => string | undefined;
  reading: string | null;
  onSelect: (id: string | null) => void;
  onInspectStack?: (() => void) | undefined;
  pending: { object: PlayerObject; target: StackTargetValue | null } | null;
  targets: {
    ids: ReadonlySet<string>;
    choose: (handle: string) => void;
  } | null;
  locked: boolean;
  aside: boolean;
  follow: unknown;
  clearBottom: number;
}): ReactElement {
  const host = useRef<HTMLDivElement>(null);
  const reduced = useReducedMotion();
  // The pile fades out with what it last held.
  const last = useRef(entries);
  useEffect(() => {
    if (entries.length > 0) last.current = entries;
  }, [entries]);
  const shown = entries.length > 0 ? entries : last.current;
  const sidePlace = usePilePlace(
    host,
    shown.length,
    clearBottom,
    SIDE_STACK_FRAME,
    aside ? "left-lower" : "beside",
    true,
  );
  const frontPlace = useFrontPilePlace(host, shown.length, clearBottom, CARD);
  const place = placement === "front" ? frontPlace : sidePlace;

  const arrowLayerRef = useRef<HTMLDivElement>(null);
  // Show luminous center-to-center arrows for the currently read stack item, or
  // automatically for the top spell waiting on the stack so multi-target spells
  // like Common Bond and Arc Lightning never lose their target arrows on cast.
  const activeArrowEntry =
    entries.length > 0
      ? (shown.find((entry) => entry.handle === reading) ?? shown.at(-1))
      : undefined;
  const externalTargets = useMemo(
    () =>
      (activeArrowEntry?.targets ?? []).filter(
        (t) =>
          !(t.kind === "stack" && shown.some((entry) => entry.handle === t.handle)),
      ),
    [activeArrowEntry, shown],
  );
  const targetAnchorNames = useMemo(() => {
    const names = new Set<string>();
    for (const t of externalTargets) {
      if (t.kind === "seat") {
        names.add(`seat:${t.seatId}`);
        names.add(`seat-board:${t.seatId}`);
      } else if (t.kind === "object") {
        names.add(`card:${t.handle}`);
      } else if (t.kind === "stack") {
        names.add(`stack:${t.handle}`);
      }
    }
    return [...names];
  }, [externalTargets]);
  const { rects, width: stageW, height: stageH } = useAnchors(
    arrowLayerRef,
    targetAnchorNames,
    `${String(follow)}:${place?.x}:${place?.y}:${place?.scale}:${placement}:${activeArrowEntry?.handle ?? ""}`,
  );

  const stackArrows = useMemo(() => {
    if (!place || !activeArrowEntry || externalTargets.length === 0 || stageW <= 0) {
      return [];
    }
    const peeks = Math.min(Math.max(shown.length - 1, 0), PEEK.most);
    const offset =
      placement === "side"
        ? {
            x: SIDE_FRAME_CARD_OFFSET.x + peeks * SIDE_PEEK_X,
            y: SIDE_FRAME_CARD_OFFSET.y + peeks * PEEK.y,
          }
        : { x: 0, y: 0 };
    const from = {
      x: place.x + (offset.x + CARD.width / 2) * place.scale,
      y: place.y + (offset.y + CARD.height / 2) * place.scale,
    };
    return externalTargets.flatMap((t, idx) => {
      const anchor =
        t.kind === "seat"
          ? `seat:${t.seatId}`
          : t.kind === "object"
            ? `card:${t.handle}`
            : `stack:${t.handle}`;
      const to = resolveAnchorTargetPoint(rects, stageW, stageH, anchor);
      if (!to) return [];
      const geom = buildCurvedArrow(from, to);
      return geom ? [{ id: `${activeArrowEntry.handle}:${idx}:${anchor}`, geom }] : [];
    });
  }, [place, placement, shown.length, activeArrowEntry, externalTargets, rects, stageW, stageH]);

  const items = shown.map((entry: WireEntry): StackEntry => {
    const source = entry.sourceObject
      ? objects.get(entry.sourceObject)
      : undefined;
    const face = source ? faceOf(source) : undefined;
    const name = nameOf(source);
    const first = entry.targets[0];
    // Intra-stack counterspell arrows stay inside CompactSpellStack; board/seat
    // target arrows render through our unified center-to-center luminous blue SVG layer.
    const targeted: StackEntry["target"] =
      entry.handle === reading &&
      first?.kind === "stack" &&
      shown.some((candidate) => candidate.handle === first.handle)
        ? { kind: "item", id: first.handle }
        : undefined;
    const controllerName = seatNames.get(entry.controllerSeatId) ?? "";
    const base = {
      id: entry.handle,
      controller: controllerName,
      portrait: null,
      ...(targeted ? { target: targeted } : {}),
    };
    const isSpell =
      entry.handle === PENDING ||
      (entry.sourceObject !== null && spells.has(entry.sourceObject));
    if (isSpell && face && name) {
      return {
        ...base,
        kind: "spell",
        image: { src: face, name, width: 500, height: 700 },
      };
    }
    const known = source?.identity.kind === "known" ? source.identity : null;
    const frameAccent = stackFrameAccent(known?.characteristics);
    if (isSpell && known) {
      // A spell with no picture: its printed words on the unified stack frame.
      return {
        ...base,
        kind: "ability",
        name: known.characteristics.name,
        typeLabel: known.characteristics.typeLine,
        effect: known.characteristics.rulesText,
        frameAccent,
      };
    }
    const typeLabel = abilityType(entry.label);
    return {
      ...base,
      kind: "ability",
      name: name ?? entry.label,
      ...(face ? { artUrl: face, artSourceKind: "full_card" as const } : {}),
      frameAccent,
      typeLabel,
      effect: entry.label === typeLabel ? "" : entry.label,
    };
  });

  return (
    <>
      <div
        ref={arrowLayerRef}
        className={s.sourceLayer}
        aria-hidden="true"
      >
        {stackArrows.length > 0 && (
          <svg className={s.pendingCastArrowSvg} focusable="false">
            {stackArrows.map(({ id, geom }) => (
              <g key={id} data-stack-target-arrow={id}>
                <path d={geom.path} className={s.pendingCastArrowGlow} />
                <path d={geom.path} className={s.pendingCastArrowPath} />
                <polygon
                  points={geom.head}
                  className={s.pendingCastArrowHead}
                />
              </g>
            ))}
          </svg>
        )}
      </div>
      <AnimatePresence>
        {entries.length > 0 && (
          <motion.div
            ref={host}
            key={`pile-${placement}`}
            className={s.pileHost}
            data-match-stack={entries.length}
            data-stack-placement={placement}
            style={{
              x: place?.x ?? 0,
              y: place?.y ?? 0,
              scale: place?.scale ?? 1,
              visibility: place ? "visible" : "hidden",
            }}
            initial={reduced ? false : { opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{
              duration: reduced ? 0 : 0.24,
              ease: [0.22, 1, 0.36, 1],
            }}
          >
            {placement === "side" ? (
              <div className={hud.stackFrame}>
                <button
                  type="button"
                  className={hud.stackWatermarkBtn}
                  aria-label={`Inspect stack (${entries.length})`}
                  onClick={() => onInspectStack?.()}
                >
                  Stack
                </button>
                <div
                  style={{
                    paddingTop: `${Math.min(Math.max(shown.length - 1, 0), PEEK.most) * PEEK.y}px`,
                    paddingLeft: `${Math.min(Math.max(shown.length - 1, 0), PEEK.most) * SIDE_PEEK_X}px`,
                  }}
                >
                  <CompactSpellStack
                    items={items}
                    selectedId={
                      shown.some((e) => e.handle === reading) ? reading : null
                    }
                    offeredIds={targets ? [...targets.ids] : []}
                    onSelect={(id) => {
                      if (id !== null && targets?.ids.has(id)) targets.choose(id);
                      else if (!pending && !locked && id !== PENDING) onSelect(id);
                    }}
                  />
                </div>
              </div>
            ) : (
              <CompactSpellStack
                items={items}
                selectedId={
                  shown.some((e) => e.handle === reading) ? reading : null
                }
                offeredIds={targets ? [...targets.ids] : []}
                // Choosing a target comes before reading; the pending spell is
                // not a stack item to read or put back. Clicking a lone front-center
                // spell should not highlight it blue like a stuck draft.
                onSelect={(id) => {
                  if (id !== null && targets?.ids.has(id)) targets.choose(id);
                  else if (placement === "front" && shown.length === 1) return;
                  else if (!pending && !locked && id !== PENDING) onSelect(id);
                }}
              />
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

/**
 * The spells and abilities waiting to resolve:
 * - On your turn, spells surface centered in front of you while triggered and
 *   activated abilities stay cleanly on the right side.
 * - On an opponent's turn, all spells and abilities stack on the right side.
 */
export function MatchStack({
  snapshot,
  seatNames,
  faceOf,
  selectedId,
  onSelect,
  onInspectStack,
  pending = null,
  targets = null,
  locked = false,
  aside = false,
  isViewerTurn = false,
  follow,
  clearBottom = 0,
}: {
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  faceOf: (object: PlayerObject) => string | undefined;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  /** Optional handler to open the shared stack browser when clicking the Stack watermark. */
  onInspectStack?: (() => void) | undefined;
  /**
   * A spell being cast: shown in front of the pile until the game accepts
   * it, with a line to its target once one is chosen. It is not on the stack.
   */
  pending?: { object: PlayerObject; target: StackTargetValue | null } | null;
  /**
   * While a spell being cast may target a spell here: pressing an offered
   * item chooses it as that target instead of reading it.
   */
  targets?: {
    ids: ReadonlySet<string>;
    choose: (handle: string) => void;
  } | null;
  /** A cast is being drafted: the pile is not read until it ends. */
  locked?: boolean;
  /**
   * The spell being cast stands on its own face: where there is no room
   * beside the turn panel, the pile shares the left edge with it.
   */
  aside?: boolean;
  /** True on the viewer's turn: spells surface in front of the viewer instead of the side. */
  isViewerTurn?: boolean;
  /** Changes whenever the cards may have moved. */
  follow: unknown;
  clearBottom?: number;
}): ReactElement {
  const stack = useMemo((): readonly WireEntry[] => {
    if (!pending) return snapshot.stack;
    return [
      ...snapshot.stack,
      {
        handle: PENDING,
        controllerSeatId: snapshot.viewerSeatId,
        sourceObject: pending.object.handle,
        label: nameOf(pending.object) ?? "Spell",
        targets: pending.target ? [pending.target] : [],
        unavailableTargets: "0",
      },
    ];
  }, [snapshot.stack, snapshot.viewerSeatId, pending]);

  // A pending spell with its target chosen is read as a matter of course.
  const reading = pending?.target ? PENDING : locked ? null : selectedId;

  const objects = useMemo(
    () => new Map(snapshot.visibleObjects.map((o) => [o.handle, o] as const)),
    [snapshot.visibleObjects],
  );
  const stackZone = snapshot.zones.find((zone) => zone.zoneType === "stack");
  const spells = useMemo(
    () =>
      new Set(stackZone?.visibility === "visible" ? stackZone.objects : []),
    [stackZone],
  );

  const { front, side } = useMemo(
    () => partitionStackEntries(stack, spells, isViewerTurn),
    [stack, spells, isViewerTurn],
  );

  return (
    <>
      <StackPile
        placement="front"
        entries={front}
        objects={objects}
        spells={spells}
        seatNames={seatNames}
        faceOf={faceOf}
        reading={reading}
        onSelect={onSelect}
        pending={pending}
        targets={targets}
        locked={locked}
        aside={false}
        follow={follow}
        clearBottom={clearBottom}
      />
      <StackPile
        placement="side"
        entries={side}
        objects={objects}
        spells={spells}
        seatNames={seatNames}
        faceOf={faceOf}
        reading={reading}
        onSelect={onSelect}
        onInspectStack={onInspectStack}
        pending={pending}
        targets={targets}
        locked={locked}
        aside={aside}
        follow={follow}
        clearBottom={clearBottom}
      />
    </>
  );
}
