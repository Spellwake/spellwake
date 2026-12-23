import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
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
  OriginalCardFace,
  type StackEntry,
} from "@spellwake/ui";
import {
  publicStackEffect,
  stackFaceHandle,
  stackIdentity,
  stackTag,
  stackColumn,
  STACK_CARD as CARD,
  STACK_PEEK as PEEK,
  stackLink,
  type CastOrigin,
  type PendingSpell,
} from "../../match/stack-layout";
import { dockedHandHeight, handShownHeight } from "../../match/table-model";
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
const STACK_VALUE_SPACE = 122;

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
  const top = snapshot.stack.findLast(entry => !entry.awaitingPayment)?.handle;
  // A new response always comes forward, even when we were reading an older spell.
  useLayoutEffect(() => select(null), [top]);
  const selected = snapshot.stack.find((entry) => !entry.awaitingPayment && entry.handle === chosen);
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

/** Both the draft and the committed pile read the same turn dock and card geometry. */
export function useStackColumn(
  host: RefObject<HTMLDivElement | null>,
  count: number,
  clearBottom: number,
  casting: boolean,
) {
  // Keep measurements only. The acceptance animation needs the new pile
  // geometry in the same commit that replaces the casting face.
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
      const lowerEdge = side && !upperDock
        ? side.top - stage.top - 14
        : stage.height - clearBottom - 12;
      // A short landscape viewport docks the turn controls at the upper right.
      // Place the column against their inner edge, clear of both player portraits.
      const adjacent = side && upperDock && lowerEdge - (side.bottom - stage.top) < 260;
      const floor = lowerEdge - (portrait ? dockedHandHeight(stage) : adjacent ? handShownHeight(stage) : 0);
      const top = upperDock && !adjacent
        ? side.bottom - stage.top
        : portrait || adjacent ? (players?.bottom ?? stage.top) - stage.top
        : Math.min(68, stage.height * 0.1);
      const compact = portrait && stage.width <= 660;
      const availableWidth = portrait || !side ? stage.width * 0.29 : side.width * 0.92;
      const anchor = !side || portrait
        ? { right: stage.width - 12 }
        : adjacent
          ? { right: side.left - stage.left - 10 }
          : { center: side.left - stage.left + side.width / 2 };
      setBounds({
        width: stage.width, height: stage.height, anchor, availableWidth,
        ceiling: top, floor, compact,
      });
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
  }, [host, clearBottom]);
  return useMemo(() => bounds && stackColumn({
    ...bounds, count, casting,
    ceiling: bounds.ceiling + (bounds.compact && !casting ? 46 : bounds.height < 540 ? 22 : 34),
  }), [bounds, count, casting]);
}

/** Show the next response over what it answers, in resolution order on either turn. */
export function MatchStack({
  snapshot,
  seatNames,
  faceOf,
  isMultiFace,
  selectedId,
  onSelect,
  onInspect,
  pending = null,
  targets = null,
  locked = false,
  suspended = false,
  casting = false,
  castOrigin = null,
  activationPayment,
  previewTargets,
  fastMode = false,
  follow,
  clearBottom = 0,
}: {
  snapshot: PlayerSnapshot;
  seatNames: ReadonlyMap<string, string>;
  faceOf: (object: PlayerObject) => string | undefined;
  isMultiFace?: (object: PlayerObject) => boolean;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  onInspect: (handle: string, rect: DOMRect) => void;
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
  /** Reserve the lower part of the column for a local draft. */
  casting?: boolean;
  castOrigin?: CastOrigin | null;
  previewTargets?: { source: string | undefined; targets: WireEntry["targets"] } | undefined;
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
  const entries = useMemo(() => snapshot.stack.filter(entry => !entry.awaitingPayment), [snapshot.stack]);
  const peeks = Math.min(Math.max(entries.length - 1, 0), PEEK.most);
  const place = useStackColumn(arrowLayer, entries.length, clearBottom, casting)?.stack;
  // Keep the opponent's cards reachable in portrait. Casts and explicit
  // stack targeting need their faces and selectable anchors immediately.
  const [expanded, setExpanded] = useState(false);
  const compact = place?.compactStack && !pending && !targets && !locked;
  const folded = compact && !expanded;
  useLayoutEffect(() => {
    if (!entries.length || !compact) setExpanded(false);
  }, [entries.length, compact]);
  // Navigation never commits a target. Only a click, Enter or Space can do so.
  const reading = pending || folded ? null : selectedId;
  const committed = entries.find((entry) => entry.handle === reading) ?? entries.at(-1);
  const active = useMemo(() => {
    const affected = previewTargets && entries.find(entry => entry.handle === previewTargets.source);
    return affected && previewTargets ? { ...affected, targets: previewTargets.targets } : committed;
  }, [committed, entries, previewTargets]);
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
    const faceHandle = stackFaceHandle(entries, entry);
    const source = faceHandle ? objects.get(faceHandle) : undefined;
    const face = source ? faceOf(source) : undefined;
    const name = nameOf(source);
    const controllerName = seatNames.get(entry.controllerSeatId) ?? "";
    const spellFace = source && name && spells.has(source.handle) &&
      !entry.oracleText && isMultiFace?.(source) && !name.includes("//") ? name : undefined;
    const base = {
      id: entry.handle,
      controller: controllerName,
      portrait: null,
      tag: stackTag(entry, source) ?? spellFace,
      ...(entry.chosenX !== undefined ? { chosenX: entry.chosenX } : {}),
    };
    const isSpell =
      (!entry.oracleText && faceHandle !== null && spells.has(faceHandle));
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
    const effect = publicStackEffect(entry, source);
    const resolvedTypeLine = !name && controllerName ? controllerName : typeLabel;
    abilitySpecs.set(entry.handle, {
      name: name ?? entry.label,
      typeLine: resolvedTypeLine,
      oracleText: effect,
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
      effect,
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
  const previewId = hover?.top === topItem?.id ? hover?.id : reading;
  const valueSpace = items.some(item => item.tag !== undefined)
    ? STACK_VALUE_SPACE * (place?.scale ?? 1)
    : 0;
  const previewRight = (place?.x ?? 0) - valueSpace - 14;
  const preview = !folded && !suspended && !locked && !targets && !pending &&
    previewId && previewRight > CARD.width
    ? items.find((item) => item.id === previewId)
    : undefined;
  const name = topItem?.kind === "spell" ? topItem.image.name : topItem?.name;
  const topName = topItem?.tag === undefined ? name : `${topItem.tag} · ${name}`;
  const activeTargets =
    active?.targets.flatMap((target) => {
      if (target.kind === "seat") return seatNames.get(target.seatId) ?? [];
      if (target.kind === "object")
        return nameOf(objects.get(target.handle)) ?? [];
      return stackIdentity(entries, target.handle, objects) ?? [];
    }) ?? [];

  // Only the submitted face travels from the hand. Moving the frame would
  // also pull every older spell along with it. Interrupt on a new view.
  const previous = useRef<{
    pending: PendingSpell | null;
    snapshot: PlayerSnapshot;
  }>({ pending: null, snapshot });
  const submittingRect = useRef<DOMRect | null>(null);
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
    // A response may arrive midway through the cast spring. Continue from the
    // face still mounted for its exit, instead of replaying the pickup frame.
    const liveFace = arrowLayer.current?.parentElement?.querySelector("[data-cast-handle]");
    const draft = (pending || prior.pending) && liveFace
      ? liveFace.getBoundingClientRect() : submittingRect.current;
    submittingRect.current = pending ? draft : null;
    const front = host.current?.querySelector<HTMLElement>("[data-front]");
    const stage = arrowLayer.current?.getBoundingClientRect();
    if (!front || !stage || !place) return;
    const top = entries.at(-1);
    const accepted =
      !entries.some(entry => entry.newest && entry !== top) &&
      !pending &&
      top &&
      top.controllerSeatId === snapshot.viewerSeatId &&
      top.sourceObject &&
      entries.length > prior.snapshot.stack.filter(entry => !entry.awaitingPayment).length;
    if (!accepted) return;
    const x = place.x + (CARD.width / 2) * place.scale;
    const y = place.y + (peeks * PEEK.y + CARD.height / 2) * place.scale;
    // Replace the shared stack's generic entrance for a local cast. The new
    // authoritative handle must not replay the entrance from zero opacity.
    {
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
        : prior.pending?.direct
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
          duration: reduced ? 0 : 340,
          easing: "cubic-bezier(0.25, 0.52, 0.3, 1)",
        },
      );
      const releaseOpacity = () => { delete front.dataset.travelling; };
      flight.onfinish = flight.oncancel = releaseOpacity;
    }
    if (reduced) return;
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
  }, [snapshot, entries, pending, castOrigin, activationPayment, place, reduced, peeks, spells]);

  return (
    <>
      <div
        ref={arrowLayer}
        className={s.sourceLayer}
        aria-hidden="true"
        style={active?.targets.some(target => target.kind === "stack") ? { zIndex: 5 } : undefined}
      >
        {arrows.length > 0 && active && <TargetArrows links={arrows} stack source={rects.get(`stack:${active.handle}`)} />}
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
            left: previewRight,
            top: place.y,
            transform: `translateX(-100%) scale(${Math.min(1.8, place.scale * 1.75, (previewRight - 10) / CARD.width)})`,
          }}
        >
          {preview.kind === "spell" ? <OriginalCardFace image={preview.image} /> : renderStackAbility(preview)}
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
            // Commit the pile transform with the DOM. Motion's x/y/scale
            // props otherwise leave the old scale on the first flight frame.
            style={folded && place.compactStack
              ? { left: place.compactStack.x, top: place.compactStack.y, zIndex: 5 }
              : { left: place.x, top: place.y, transform: `scale(${place.scale})` }}
            initial={false}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: reduced ? 0 : controlMotion.feedback }}
          >
            <div className={hud.stackPile} data-folded={folded || undefined}
              style={{ "--stack-value-space": `${STACK_VALUE_SPACE}px` } as CSSProperties}>
              {compact ? (
                <div className={hud.stackHeading} style={{ zoom: folded ? 1 : 1 / place.scale }}>
                  {!folded && (
                    <span className={hud.stackCount}>Stack</span>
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
                    {folded ? <><span>Stack</span><ChevronDown size={15} /><small>{topName}</small></> : <ChevronUp size={17} />}
                  </button>
                </div>
              ) : (
              <div className={hud.cardCaption} style={{ transform: `translateX(-50%) scale(${1 / place.scale})` }}>
                Stack
              </div>
              )}
              {!folded && <div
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
              >
                <CompactSpellStack
                  items={items}
                  titleStep={PEEK.y}
                  visibleTitles={PEEK.most}
                  selectedId={reading}
                  offeredIds={targets ? [...targets.ids] : []}
                  renderAbility={renderStackAbility}
                  onSelect={onSelect}
                  onActivate={(id, rect) => {
                    if (targets?.ids.has(id)) targets.choose(id);
                    else onInspect(id, rect);
                  }}
                  onInspect={onInspect}
                />
              </div>}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
