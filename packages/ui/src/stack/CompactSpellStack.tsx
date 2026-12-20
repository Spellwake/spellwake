import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  type ReactNode,
  type KeyboardEvent,
} from "react";
import { motion } from "motion/react";
import { OriginalCardFace, type CardImage } from "../cards/OriginalCardFace";
import { PlayerAvatar } from "../identity/PlayerAvatar";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import { TargetConnection, type AnchorPoint } from "./TargetConnection";
import {
  TriggeredAbilityFace,
  type TriggeredAbilityContent,
} from "./TriggeredAbilityFace";
import * as s from "./stack.css";

type StackTarget =
  | { kind: "item"; id: string }
  | { kind: "board"; label: string; anchor: AnchorPoint };
export type StackEntry = {
  id: string;
  controller: string;
  portrait: ReactNode;
  /** The value declared for this object, including an explicit zero. */
  chosenX?: string;
  tag?: string | undefined;
  target?: StackTarget;
} & (
  | { kind: "spell"; image: CardImage }
  | ({ kind: "ability" } & TriggeredAbilityContent)
);
export interface CompactSpellStackProps {
  /** Stable object handles, oldest first. Board endpoints are relative to the front card's top left. */
  items: readonly StackEntry[];
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  /** Navigation is separate from activation so scrolling never chooses a target. */
  onActivate?: (id: string, rect: DOMRect) => void;
  onInspect?: (id: string, rect: DOMRect) => void;
  offeredIds?: readonly string[];
  /** Expose title bars vertically instead of fanning cards sideways. */
  titleStep?: number;
  visibleTitles?: number;
  /** Optional custom renderer for stack ability cards (e.g., composited 1062x1482 frame). */
  renderAbility?: (item: Extract<StackEntry, { kind: "ability" }>) => ReactNode;
}
const width = 178,
  height = 249;
const stackTag = (item: StackEntry) =>
  item.tag ?? (item.chosenX !== undefined ? `X = ${item.chosenX}` : undefined);
const title = (item: StackEntry) => {
  const name = item.kind === "spell" ? item.image.name : item.name;
  const tag = stackTag(item);
  return tag ? `${name}, ${tag}` : name;
};

function pose(
  depth: number,
  count: number,
  reading: boolean,
  raised: boolean,
) {
  if (raised && depth === 0) return { x: 4, y: 13, rotate: 0, scaleY: 0.89 };
  // Keep the remaining peeks spread across the same footprint while the reader sits in front.
  const spacing = raised
    ? ((depth - 1) * Math.min(count - 1, 5)) / Math.min(count - 2, 4)
    : depth;
  const step = Math.min(spacing, 5);
  if (count === 2 && depth === 1)
    return { x: reading ? -50 : -28, y: -21, rotate: -7, scaleY: 1 };
  return {
    x: -21 * step,
    y: -20 * step,
    rotate: -Math.min(7, step * 2),
    scaleY: 1,
  };
}

/** Project a point on the printed face through the same centered transform as its visual slot. */
function facePoint(
  position: ReturnType<typeof pose>,
  x: number,
  y: number,
): AnchorPoint {
  const angle = (position.rotate * Math.PI) / 180;
  const u = x - width / 2,
    v = (y - height / 2) * position.scaleY;
  return {
    x: position.x + width / 2 + u * Math.cos(angle) - v * Math.sin(angle),
    y: position.y + height / 2 + u * Math.sin(angle) + v * Math.cos(angle),
  };
}

/** A vertical pile keeps every title in its original slot, including during targeting. */
export function CompactSpellStack({
  items,
  selectedId,
  onSelect,
  onActivate,
  onInspect,
  offeredIds,
  titleStep,
  visibleTitles = 5,
  renderAbility,
}: CompactSpellStackProps) {
  const root = useRef<HTMLDivElement>(null),
    lastWheel = useRef(-Infinity),
    optPrefix = useId();
  const animate = useAllowsControlMotion();
  const selected = items.find((entry) => entry.id === selectedId);
  const vertical = titleStep !== undefined;
  const scrollable = vertical && items.length > visibleTitles + 1;
  const paint = !vertical && selected
    ? [...items.filter((entry) => entry !== selected), selected]
    : items;
  const raised = Boolean(
    selected && selected !== items.at(-1) && items.length > 2,
  );
  const poses = new Map(
    paint.map((entry, i) => [
      entry.id,
      {
        position: vertical ? { x: 0, y: 0, rotate: 0, scaleY: 1 } : pose(
          paint.length - 1 - i,
          paint.length,
          // Offered as targets, the older card shows as much of itself as
          // it does beside a card being read, so it can be pressed.
          Boolean(selected) || Boolean(offeredIds?.length),
          raised,
        ),
        z: i + 1,
      },
    ]),
  );
  const selectedIndex = selected ? items.indexOf(selected) : -1;
  const front = items.at(-1);
  const current = selected ?? front;
  useLayoutEffect(() => {
    const list = root.current;
    if (!list || !scrollable) return;
    if (selectedIndex < 0) {
      list.scrollTop = list.scrollHeight;
      return;
    }
    const y = selectedIndex * titleStep;
    const bottom = y + (selectedIndex === items.length - 1 ? height : titleStep);
    if (y < list.scrollTop) list.scrollTop = y;
    else if (bottom > list.scrollTop + list.clientHeight)
      list.scrollTop = bottom - list.clientHeight;
  }, [front?.id, scrollable, selectedIndex, items.length, titleStep]);
  function activate(item: StackEntry, node: HTMLElement, inspect = false) {
    root.current?.focus({ preventScroll: true });
    const action = inspect ? onInspect : onActivate;
    if (action) action(item.id, node.getBoundingClientRect());
    else onSelect(selected === item ? null : item.id);
  }
  function step(direction: number) {
    if (!items.length) return;
    const index = vertical
      ? Math.max(0, Math.min(items.length - 1, (selectedIndex < 0 ? items.length - 1 : selectedIndex) + direction))
      :
      selectedIndex < 0
        ? direction < 0
          ? items.length - 1
          : 0
        : Math.max(0, Math.min(items.length - 1, selectedIndex + direction));
    onSelect(items[index]!.id);
  }
  const handleWheel = useRef<(event: WheelEvent) => void>(() => {});
  useEffect(() => {
    handleWheel.current = (event) => {
      if (event.ctrlKey || Math.abs(event.deltaY) < 2) return;
      const elapsed = event.timeStamp - lastWheel.current;
      event.preventDefault();
      if (elapsed < 150) return;
      lastWheel.current = event.timeStamp;
      step(event.deltaY > 0 ? -1 : 1);
    };
  });
  const present = items.length > 0;
  useEffect(() => {
    const element = root.current;
    if (!element || vertical) return;
    const wheel = (e: WheelEvent) => handleWheel.current(e);
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, [present, vertical]);
  useEffect(() => {
    if (!selected) return;
    const clear = (e: PointerEvent) => {
      if (e.target instanceof Node && !root.current?.contains(e.target))
        onSelect(null);
    };
    const escape = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) onSelect(null);
    };
    document.addEventListener("pointerdown", clear);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", clear);
      document.removeEventListener("keydown", escape);
    };
  }, [selected, onSelect]);
  function keydown(event: KeyboardEvent) {
    if (!items.length) return;
    switch (event.key) {
      case "PageUp":
      case "PageDown":
        step(event.key === "PageUp" ? -visibleTitles : visibleTitles);
        break;
      case "ArrowLeft":
      case "ArrowUp":
        step(-1);
        break;
      case "ArrowRight":
      case "ArrowDown":
        step(1);
        break;
      case "Home":
        onSelect(items[0]!.id);
        break;
      case "End":
        onSelect(items[items.length - 1]!.id);
        break;
      case "Enter":
      case " ": {
        const node = current && document.getElementById(`${optPrefix}-${current.id}`);
        if (current && node && !event.repeat) activate(current, node);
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
  }
  if (!present) return null;
  const target = selected?.target;
  const targetItem =
    target?.kind === "item"
      ? items.find((item) => item.id === target.id)
      : undefined;
  const targetPose = targetItem
    ? poses.get(targetItem.id)?.position
    : undefined;
  const endpoint =
    target?.kind === "board"
      ? target.anchor
      : targetPose
        ? facePoint(targetPose, 10, titleStep ? titleStep / 2 : height * 0.39)
        : undefined;
  const readingPose = selected ? poses.get(selected.id)?.position : undefined;
  const rightSide = endpoint && endpoint.x > width / 2;
  const origin = readingPose
    ? facePoint(
        readingPose,
        rightSide ? width + 2 : -2,
        target?.kind === "item" ? height * 0.46 : height * 0.105,
      )
    : undefined;
  const targetName =
    target?.kind === "board"
      ? target.label
      : targetItem
        ? title(targetItem)
        : undefined;
  return (
    <div
      ref={root}
      role="listbox"
      aria-label="Inspect stack"
      tabIndex={0}
      className={s.pile}
      data-scrollable={scrollable || undefined}
      style={{ width, height: height + Math.min(items.length - 1, visibleTitles) * (titleStep ?? 0) }}
      aria-activedescendant={
        current ? `${optPrefix}-${current.id}` : undefined
      }
      onContextMenu={(event) => {
        if (!onInspect || !current) return;
        event.preventDefault();
        event.stopPropagation();
        const option = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-item]") : null;
        const item = items.find((entry) => entry.id === option?.dataset.item) ?? current;
        const node = option ?? document.getElementById(`${optPrefix}-${item.id}`);
        if (node) activate(item, node, true);
      }}
      onKeyDown={keydown}
    >
      {items.map((item, i) => {
        const active = selected === item,
          { position, z } = poses.get(item.id)!;
        return (
          <motion.div
            key={item.id}
            role="option"
            id={`${optPrefix}-${item.id}`}
            aria-selected={active}
            aria-description={
              item.kind === "ability"
                ? item.typeLabel + ". " + item.effect
                : undefined
            }
            data-ability={item.kind === "ability" || undefined}
            aria-posinset={i + 1}
            aria-setsize={items.length}
            aria-label={`${title(item)}, ${item.controller}${active && targetName ? ", targeting " + targetName : ""}${offeredIds?.includes(item.id) ? ", available target" : ""}`}
            data-front={i === items.length - 1 || undefined}
            data-item={item.id}
            data-chosen-x={item.chosenX}
            data-stack-tag={stackTag(item)}
            data-offered={offeredIds?.includes(item.id) || undefined}
            className={s.card}
            style={{ zIndex: z, ...(vertical && { top: titleStep * i, bottom: "auto", height }) }}
            initial={
              animate
                ? {
                    opacity: 0,
                    x: position.x + 28,
                    y: position.y + 34,
                    scale: 0.86,
                    rotate: position.rotate + 4,
                  }
                : false
            }
            animate={{ ...position, opacity: 1, scale: 1 }}
            transition={{
              duration: animate ? controlMotion.settle : 0,
              ease: controlMotion.ease,
            }}
            onClick={(event) => activate(item, event.currentTarget)}
          >
            <div className={s.surface} aria-hidden>
              {item.kind === "spell" ? (
                <OriginalCardFace image={item.image} />
              ) : renderAbility ? (
                renderAbility(item)
              ) : (
                <TriggeredAbilityFace {...item} />
              )}
            </div>
            <span className={s.caster} aria-hidden>
              <PlayerAvatar diameter={28}>{item.portrait}</PlayerAvatar>
            </span>
          </motion.div>
        );
      })}
      {endpoint && origin && (
        <TargetConnection
          key={selected?.id}
          from={origin}
          to={endpoint}
          bend={
            target?.kind === "item"
              ? 4
              : (rightSide ? 1 : -1) *
                Math.min(
                  192,
                  Math.hypot(endpoint.x - origin.x, endpoint.y - origin.y) *
                    0.18,
                )
          }
        />
      )}
    </div>
  );
}
