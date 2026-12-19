import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { ChevronDown, ChevronUp } from "@spellwake/ui/icons";
import { controlMotion } from "@spellwake/ui/motion";
import { controlTokens as t } from "@spellwake/ui/tokens";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import {
  resolveFramePalette,
  type CardFrameAccent,
} from "@spellwake/card-renderer";
import {
  CompactSpellStack,
  type StackEntry,
} from "@spellwake/ui";
import {
  PENDING_STACK_HANDLE,
  stackLink,
  type CastOrigin,
  type PendingSpell,
} from "../../match/stack-layout";
import { useAnchors } from "./anchors";
import { currentObject } from "../../match/automatic-payment";
import { buildCurvedArrow, resolveAnchorTargetPoint } from "./arrows";
import { TargetArrows } from "./TargetArrows";
import { toArtCropUrl } from "../../data/scryfall-images";
import {
  CompositedTriggerCard,
  type CompositedTriggerCardSpec,
} from "./CompositedTriggerCard";
import type { CardMark, SeatMark } from "./combat";
import * as hud from "./match-hud.css";
import * as s from "./match-table.css";

type WireEntry = PlayerSnapshot["stack"][number];
const PENDING = PENDING_STACK_HANDLE;

/** The pile's own card size at true 63:88 MTG aspect ratio. */
const CARD = { width: 178, height: 249 };
/** Outer dimensions of the right-edge Stack frame (padding + watermark header + card). */
const SIDE_STACK_FRAME = { width: CARD.width + 34, height: CARD.height + 64 };
/** Keep up to five title bars visible above the current spell. */
const PEEK = { y: 34, most: 5 };

/** Map a known object's printed characteristics to a stack trigger frame accent. */
function stackFrameAccent(
  characteristics:
    | {
        name: string;
        typeLine: string;
        rulesText: string;
        manaCost: string | null;
      }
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
  const top = snapshot.stack.at(-1)?.handle;
  // A new response always comes forward, even when we were reading an older spell.
  useLayoutEffect(() => select(null), [top]);
  const selected = snapshot.stack.find((entry) => entry.handle === chosen);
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
    [selected],
  );
}

interface Place {
  x: number;
  y: number;
  scale: number;
  /** Placed at the left edge, away from the turn panel and the pile. */
  apart?: boolean;
  compactStack?: { x: number; y: number };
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
  /** What is being placed, in the pile's design pixels. */
  card: { width: number; height: number },
  /**
   * Where it goes with no room under the turn panel, as on a phone held
   * sideways: beside the panel, or at the table's left edge, clear of the
   * cards. Two things share that edge as its upper and lower parts.
   */
  crowded: "beside" | "left" | "left-upper" | "left-lower",
): Place | null {
  const [place, setPlace] = useState<Place | null>(null);
  const stackFrame = card === SIDE_STACK_FRAME;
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
      const frameW = card.width;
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
          y: top,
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
            x: 12,
            y: floor - tall * scale,
            apart: true,
          };
        }
        return { ...fit(top, 0, density), x: 12, apart: true };
      };
      const bottomDockedDesktop =
        Boolean(side) &&
        side!.width < stage.width * 0.5 &&
        side!.top - stage.top > stage.height * 0.45;
      const phoneDocked =
        !side ||
        (side.width >= stage.width * 0.5 &&
          side.top - stage.top > stage.height * 0.45);
      let next: Place;
      if (bottomDockedDesktop && side) {
        // Anchor the stack under the seats so adding a card doesn't move its header.
        const ceiling = under + (stackFrame ? 24 : 18);
        const dockTop = Math.max(ceiling + 90, side.top - stage.top - 18);
        const availH = Math.max(80, dockTop - ceiling);
        const tall = card.height + peeks * PEEK.y;
        const scale = Math.max(
          0.3,
          Math.min(
            stackFrame ? Math.min(1.15, density * 1.6) : density * 1.25,
            availH / tall,
            (stage.height * (stackFrame ? 0.58 : 0.5)) / tall,
            (stage.width * 0.37) / frameW,
          ),
        );
        const rightEdge = stackFrame ? stage.width - 14 : side.right - stage.left - 12;
        next = {
          scale,
          x: rightEdge - frameW * scale,
          y: stackFrame ? ceiling : Math.max(
            ceiling,
            Math.min(dockTop - tall * scale, (stage.height - tall * scale) / 2),
          ),
        };
      } else if (phoneDocked) {
        // A phone: small, along the right edge under the players.
        const most = Math.min(density, (stage.width * 0.34) / frameW);
        next = fit(under + 14, stage.width - 14, most);
        if (stackFrame && stage.width <= 660) {
          next.compactStack = {
            x: stage.width - 8 - Math.min(112, stage.width * 0.31),
            y: (players?.top ?? stage.top) - stage.top + 4,
          };
        }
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
        current.compactStack?.x === next.compactStack?.x &&
        current.compactStack?.y === next.compactStack?.y &&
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
  }, [host, count, clearBottom, card.width, card.height, crowded, stackFrame]);
  return place;
}

/** Share the exact same frame bounds with the face waiting for targets. */
export function useStackPlace(
  host: RefObject<HTMLDivElement | null>,
  count: number,
  clearBottom: number,
  aside: boolean,
): Place | null {
  return usePilePlace(
    host,
    count,
    clearBottom,
    SIDE_STACK_FRAME,
    aside ? "left-lower" : "beside",
  );
}

/** Show the next response over what it answers, in resolution order on either turn. */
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
  suspended = false,
  aside = false,
  castOrigin = null,
  activationPayment,
  fastMode = false,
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
  pending?: PendingSpell | null;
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
  /** A held card or source picker owns the pointer over this pile. */
  suspended?: boolean;
  /**
   * The spell being cast stands on its own face: where there is no room
   * beside the turn panel, the pile shares the left edge with it.
   */
  aside?: boolean;
  castOrigin?: CastOrigin | null;
  activationPayment?: { source: string; paySources: readonly string[] } | null;
  fastMode?: boolean;
  /** Changes whenever the cards may have moved. */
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

  const host = useRef<HTMLDivElement>(null);
  const arrowLayer = useRef<HTMLDivElement>(null);
  const prefersReduced = useReducedMotion();
  const reduced = fastMode || prefersReduced;
  const entries = useMemo(
    () => (pending ? [...snapshot.stack, pending.entry] : snapshot.stack),
    [pending, snapshot.stack],
  );
  const peeks = Math.min(Math.max(entries.length - 1, 0), PEEK.most);
  const place = useStackPlace(arrowLayer, entries.length, clearBottom, aside);
  // Keep the opponent's cards reachable in portrait. Casts and explicit
  // stack targeting need their faces and selectable anchors immediately.
  const [expanded, setExpanded] = useState(false);
  const compact = place?.compactStack && !pending && !targets;
  const folded = compact && !expanded;
  useLayoutEffect(() => {
    if (!entries.length || !compact) setExpanded(false);
  }, [entries.length, compact]);
  // The listbox uses selection for wheel, arrow and pointer navigation.
  // Browsing cannot commit a target. Only a click, Enter or Space can do so.
  const [browsing, setBrowsing] = useState<string | null>(null);
  useLayoutEffect(() => setBrowsing(null), [targets?.ids]);
  const reading = targets ? browsing : locked || pending || folded ? null : selectedId;
  const active =
    entries.find((entry) => entry.handle === reading) ?? entries.at(-1);
  const targetAnchors = useMemo(() => {
    const names = new Set<string>();
    if (active?.targets.length) {
      names.add(`stack:${active.handle}`);
      for (const target of active.targets) {
        if (target.kind === "seat") {
          names.add(`seat-board:${target.seatId}`);
          names.add(`seat:${target.seatId}`);
        } else
          names.add(
            `${target.kind === "object" ? "card" : "stack"}:${target.handle}`,
          );
      }
    }
    return [...names];
  }, [active]);
  const { rects, width, height } = useAnchors(
    arrowLayer,
    targetAnchors,
    `${String(follow)}:${place?.x}:${place?.y}:${place?.scale}:${folded}:${reading}`,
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

  const colorMap: Record<string, "W" | "U" | "B" | "R" | "G"> = {
    white: "W",
    blue: "U",
    black: "B",
    red: "R",
    green: "G",
  };
  const abilitySpecs = new Map<string, CompositedTriggerCardSpec>();
  const items = entries.map((entry: WireEntry): StackEntry => {
    const source = entry.sourceObject
      ? objects.get(entry.sourceObject)
      : undefined;
    const face = source ? faceOf(source) : undefined;
    const name = nameOf(source);
    const controllerName = seatNames.get(entry.controllerSeatId) ?? "";
    const base = {
      id: entry.handle,
      controller: controllerName,
      portrait: null,
    };
    const isSpell =
      entry.handle === PENDING ||
      (!entry.oracleText && entry.sourceObject !== null && spells.has(entry.sourceObject));
    if (isSpell && face && name) {
      return {
        ...base,
        kind: "spell",
        image: { src: face, name, width: 500, height: 700 },
      };
    }
    const known = source?.identity.kind === "known" ? source.identity : null;
    const frameAccent = stackFrameAccent(known?.characteristics);
    const wubrg = (source?.publicProperties?.colors ?? [])
      .map((c) => colorMap[c])
      .filter((c): c is "W" | "U" | "B" | "R" | "G" => Boolean(c));
    const artCropUrl = face ? (toArtCropUrl(face) ?? face) : undefined;
    if (isSpell && known) {
      // A spell with no picture: its printed words on the unified stack frame.
      abilitySpecs.set(entry.handle, {
        name: known.characteristics.name,
        typeLine: known.characteristics.typeLine,
        oracleText: known.characteristics.rulesText,
        artUrl: artCropUrl,
        frameAccent,
        ...(wubrg.length ? { colorIndicator: wubrg } : {}),
      });
      return {
        ...base,
        kind: "ability",
        name: known.characteristics.name,
        typeLabel: known.characteristics.typeLine,
        effect: known.characteristics.rulesText,
        frameAccent,
      };
    }
    const typeLabel = entry.label;
    const resolvedTypeLine = !name && controllerName ? controllerName : typeLabel;
    abilitySpecs.set(entry.handle, {
      name: name ?? entry.label,
      typeLine: resolvedTypeLine,
      oracleText: entry.oracleText ?? "",
      artUrl: artCropUrl,
      frameAccent,
      ...(wubrg.length ? { colorIndicator: wubrg } : {}),
    });
    return {
      ...base,
      kind: "ability",
      // A sacrifice can leave the public stack entry without a source.
      // Show its controller instead of repeating the ability type twice.
      name: name ?? entry.label,
      ...(face ? { artUrl: face, artSourceKind: "full_card" as const } : {}),
      frameAccent,
      typeLabel: resolvedTypeLine,
      effect: entry.oracleText ?? "",
    };
  });
  const renderStackAbility = (
    item: Extract<StackEntry, { kind: "ability" }>,
  ) => {
    const spec = abilitySpecs.get(item.id);
    return (
      <CompositedTriggerCard
        spec={
          spec ?? {
            name: item.name,
            typeLine: item.typeLabel,
            oracleText: item.effect,
            artUrl: item.artUrl ? (toArtCropUrl(item.artUrl) ?? item.artUrl) : undefined,
            frameAccent: item.frameAccent,
          }
        }
      />
    );
  };

  const topItem = items.at(-1);
  // Preview separately so moving across exposed title bars never reorders
  // the hit targets, changes a pinned read or chooses a spell to counter.
  const [hover, setHover] = useState<{ id: string; top: string } | null>(null);
  const preview = !folded && !suspended && !locked && !targets && !pending &&
    hover && hover.top === topItem?.id && place && place.x > CARD.width
    ? items.find((item) => item.id === hover.id)
    : undefined;
  const topName = topItem?.kind === "spell" ? topItem.image.name : topItem?.name;
  const activeTargets =
    active?.targets.flatMap((target) => {
      if (target.kind === "seat") return seatNames.get(target.seatId) ?? [];
      if (target.kind === "object")
        return nameOf(objects.get(target.handle)) ?? [];
      const item = items.find((entry) => entry.id === target.handle);
      return item ? (item.kind === "spell" ? item.image.name : item.name) : [];
    }) ?? [];

  // Only the submitted face travels from the hand. Moving the frame would
  // also pull every older spell along with it. Interrupt on a new view.
  const previous = useRef<{
    pending: PendingSpell | null;
    snapshot: PlayerSnapshot;
  }>({ pending: null, snapshot });
  const paymentStart = useRef<PlayerSnapshot | null>(null);
  const [payment, setPayment] = useState<{
    handle: string;
    paths: string[];
  } | null>(null);
  useLayoutEffect(() => {
    const prior = previous.current;
    if ((pending || activationPayment) && !paymentStart.current) paymentStart.current = prior.snapshot;
    const before = paymentStart.current ?? prior.snapshot;
    if (!pending && !activationPayment) paymentStart.current = null;
    previous.current = { pending, snapshot };
    const front = host.current?.querySelector<HTMLElement>("[data-front]");
    const stage = arrowLayer.current?.getBoundingClientRect();
    if (!front || !stage || !place) return;
    const top = snapshot.stack.at(-1);
    const accepted =
      !pending &&
      top &&
      top.controllerSeatId === snapshot.viewerSeatId &&
      top.sourceObject &&
      snapshot.stack.length > prior.snapshot.stack.length;
    if (!pending && !accepted) return;
    const x = place.x + (SIDE_STACK_FRAME.width / 2) * place.scale;
    const y = place.y + (47 + peeks * PEEK.y + CARD.height / 2) * place.scale;
    // Replace the shared stack's generic entrance for a local cast. The new
    // authoritative handle must not replay the entrance from zero opacity.
    if ((pending && !prior.pending) || accepted) {
      // A targeted spell has already travelled from hand. Continue from its
      // exiting draft face instead of replaying that part of the movement.
      const draft =
        pending && !pending.direct && pending.entry.sourceObject
          ? arrowLayer.current?.parentElement
              ?.querySelector(
                `[data-cast-handle="${CSS.escape(pending.entry.sourceObject)}"]`,
              )
              ?.getBoundingClientRect()
          : null;
      const abilitySource = accepted && top.sourceObject && !spells.has(top.sourceObject)
        ? document.querySelector(`[data-anchor="card:${CSS.escape(top.sourceObject)}"]`)?.getBoundingClientRect()
        : null;
      const start = draft ?? abilitySource;
      const release = start
        ? {
            x: start.left - stage.left + start.width / 2,
            y: start.top - stage.top + start.height / 2,
            width: start.width,
          }
        : pending?.direct
          ? castOrigin
          : null;
      const dx = release ? (release.x - x) / place.scale : 0;
      const dy = release ? (release.y - y) / place.scale : 0;
      const startScale = abilitySource ? 0.24 :
        release?.width ? release.width / (CARD.width * place.scale) : 1;
      // Motion also drives the shared stack's initial fade. Keep this face
      // opaque until the shared entrance has finished, including its first paint.
      front.dataset.travelling = "true";
      const flight = front.animate(
        [
          {
            transform: reduced ? "none" : `translate(${dx}px, ${dy}px) scale(${startScale})`,
            opacity: 1,
          },
          { transform: "none", opacity: 1 },
        ],
        {
          duration: (controlMotion.settle + controlMotion.feedback) * 1000,
          easing: `cubic-bezier(${controlMotion.ease.join(",")})`,
        },
      );
      const releaseOpacity = () => { delete front.dataset.travelling; };
      flight.onfinish = flight.oncancel = releaseOpacity;
    }
    if (!accepted || reduced) return;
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
    const sources = prior.pending?.paySources ?? activationPayment?.paySources ?? [];
    const anchors = sources.flatMap((id) => {
      const obj = currentObject(before, snapshot, id) ?? currentObject(prior.snapshot, snapshot, id);
      return obj ? ["card:" + obj.handle] : [];
    });
    if (spent) anchors.push("seat-board:" + seat);
    const paths = anchors.flatMap((anchor) => {
      const rect = document.querySelector(`[data-anchor="${CSS.escape(anchor)}"]`)?.getBoundingClientRect();
      if (!rect) return [];
      const sx = rect.left - stage.left + rect.width / 2;
      const sy = rect.top - stage.top + rect.height / 2;
      if (sx < 0 || sx > stage.width || sy < 0 || sy > stage.height) return [];
      return [`M${sx} ${sy} Q${(sx + x) / 2} ${Math.min(y, sy) - 40} ${x} ${y}`];
    });
    if (paths.length) setPayment({ handle: top.handle, paths });
  }, [snapshot, pending, castOrigin, activationPayment, place, reduced, peeks, spells]);

  return (
    <>
      <div ref={arrowLayer} className={s.sourceLayer} aria-hidden="true">
        {arrows.length > 0 && <TargetArrows links={arrows} stack />}
        {payment && !reduced && payment.handle === active?.handle && (
          <svg width="100%" height="100%">
            {payment.paths.map((path, i) => <motion.path
              key={payment.handle + i}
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
              transition={{ duration: controlMotion.settle * 2, delay: Math.min(i, 6) * .04 }}
              onAnimationComplete={() => {
                if (i === payment.paths.length - 1) setPayment((p) => p === payment ? null : p);
              }}
            />)}
          </svg>
        )}
      </div>
      {place && preview && (
        <div
          className={hud.stackPreview}
          data-stack-preview={preview.id}
          inert
          aria-hidden="true"
          style={{
            left: place.x - 14,
            top: place.y,
            transform: `translateX(-100%) scale(${Math.min(1.8, place.scale * 1.75, (place.x - 24) / CARD.width)})`,
          }}
        >
          <CompactSpellStack items={[preview]} selectedId={null} onSelect={() => {}} titleStep={PEEK.y} renderAbility={renderStackAbility} />
        </div>
      )}
      <AnimatePresence>
        {entries.length > 0 && place && (
          <motion.div
            ref={host}
            inert={suspended}
            key="stack"
            className={s.pileHost}
            data-match-stack={entries.length}
            data-stack-placement="side"
            data-pending-spell={pending?.entry.sourceObject ?? undefined}
            role="group"
            aria-label={
              activeTargets.length
                ? `Stack, targeting ${activeTargets.join(", ")}`
                : "Stack"
            }
            style={folded && place.compactStack
              ? { ...place.compactStack, scale: 1, zIndex: 5 }
              : { x: place.x, y: place.y, scale: place.scale }}
            initial={false}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: reduced ? 0 : controlMotion.feedback }}
          >
            <div className={hud.stackFrame} data-folded={folded || undefined}>
              {compact ? (
                <div className={hud.stackHeading} style={{ zoom: folded ? 1 : 1 / place.scale }}>
                  {!folded && (
                    <button type="button" className={hud.stackInspect} onClick={onInspectStack}
                      aria-label={`Inspect stack (${entries.length})`}>Stack {entries.length}</button>
                  )}
                  <button
                    key="fold"
                    type="button"
                    data-item={folded ? topItem?.id : undefined}
                    className={hud.stackExpand}
                    aria-label={folded ? `Expand stack (${entries.length}), ${topName}` : "Collapse stack"}
                    aria-expanded={!folded}
                    onClick={() => setExpanded(!expanded)}
                  >
                    {folded ? <><span>Stack {entries.length}</span><ChevronDown size={15} /><small>{topName}</small></> : <ChevronUp size={17} />}
                  </button>
                </div>
              ) : (
              <button
                type="button"
                className={hud.stackWatermarkBtn}
                aria-label={
                  snapshot.stack.length
                    ? `Inspect stack (${snapshot.stack.length})`
                    : "Casting"
                }
                disabled={!snapshot.stack.length || !onInspectStack}
                onClick={onInspectStack}
              >
                Stack{entries.length > PEEK.most + 1 ? ` ${entries.length}` : ""}
              </button>
              )}
              {!folded && <div
                style={{
                  paddingTop: peeks * PEEK.y,
                }}
                onPointerMove={(event) => {
                  if (event.pointerType !== "mouse" || !topItem || event.buttons || locked || targets || pending) return;
                  const id = event.target instanceof Element
                    ? event.target.closest<HTMLElement>("[data-item]")?.dataset.item
                    : null;
                  if (id !== hover?.id || hover?.top !== topItem.id)
                    setHover(id ? { id, top: topItem.id } : null);
                }}
                onPointerLeave={() => setHover(null)}
                onPointerDownCapture={() => setHover(null)}
                onWheelCapture={() => setHover(null)}
                onKeyDown={() => setHover(null)}
                onClickCapture={(event) => {
                  if (!targets || !(event.target instanceof Element)) return;
                  const item = event.target.closest<HTMLElement>("[data-item]");
                  const handle = item?.dataset.item;
                  if (!item || !handle || !targets.ids.has(handle)) return;
                  event.stopPropagation();
                  item
                    .closest<HTMLElement>('[role="listbox"]')
                    ?.focus({ preventScroll: true });
                  targets.choose(handle);
                }}
                onKeyDownCapture={(event) => {
                  if (!targets || (event.key !== "Enter" && event.key !== " "))
                    return;
                  event.preventDefault();
                  event.stopPropagation();
                  if (!event.repeat && active && targets.ids.has(active.handle))
                    targets.choose(active.handle);
                }}
              >
                <CompactSpellStack
                  items={items}
                  titleStep={PEEK.y}
                  selectedId={reading}
                  offeredIds={targets ? [...targets.ids] : []}
                  renderAbility={renderStackAbility}
                  onSelect={(id) => {
                    if (targets) setBrowsing(id);
                    else if (!pending && !locked && id !== PENDING)
                      onSelect(id);
                  }}
                />
              </div>}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
