import {
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type PointerEvent,
} from "react";
import { createPortal } from "react-dom";
import { ActionButton, ActionMenu, RadioGroup } from "@spellwake/ui";
import {
  Check,
  ChevronDown,
  Grip,
  Layers,
  LayoutList,
  Minus,
  MoreVertical,
  Plus,
  SlidersHorizontal,
  Tag,
  X,
} from "@spellwake/ui/icons";
import { dividerBottom } from "@spellwake/ui/tokens";
import { CardCostPips } from "../CardSearchPane";
import type {
  BuilderListGroup,
  BuilderListItem,
  BuilderListPaneProps,
} from "./BuilderListPane";
import { entryCurveBucketIndex, type ManaCurveBucketIndex } from "./mana-curve";
import * as curve from "./mana-curve.css";
import * as s from "../../routes/builder/builder.css";
import * as b from "./deck-board.css";

export type DeckView = "cards" | "list" | "grid";
export type Density = "Compact" | "Standard" | "Large";
export type DeckBoardActions = {
  view: DeckView;
  changeView: (view: DeckView) => void;
  density: Density;
  changeDensity: (value: Density) => void;
  collapse: (labels: string[]) => void;
  marked: readonly string[];
  mark: (ids: string[]) => void;
  move: (ids: readonly string[], to: string) => void;
  tag: (ids: readonly string[]) => void;
  hover: (id: string | null) => void;
};

export function ViewPicker({ board }: { board: DeckBoardActions }) {
  return (
    <RadioGroup
      treatment="segmented"
      segmentSize="compact"
      label="View mode"
      value={board.view}
      onValueChange={board.changeView}
      options={[
        { value: "cards", label: "Stacks", icon: <Layers /> },
        { value: "list", label: "List", icon: <LayoutList /> },
        { value: "grid", label: "Grid", icon: <Grip /> },
      ]}
    />
  );
}

export function DisplayMenu({
  board,
  groups,
  collapsed,
}: {
  board: DeckBoardActions;
  groups: readonly BuilderListGroup[];
  collapsed: readonly string[];
}) {
  const expand = groups.some((group) => collapsed.includes(group.label));
  const sizes: Density[] = ["Compact", "Standard", "Large"];
  return (
    <ActionMenu
      heading="Display density"
      label="Deck display"
      trigger={
        <ActionButton
          treatment="compact-form"
          className={s.iconOnly}
          aria-label="Display density"
          icon={<SlidersHorizontal />}
        />
      }
      commands={[
        ...sizes.map((value) => ({
          id: value,
          label: value,
          current: value === board.density,
          trailing: board.density === value ? <Check /> : null,
        })),
        {
          id: "toggle",
          label: expand ? "Expand all" : "Collapse all",
          dividerBefore: true,
          disabled: !groups.length,
        },
      ]}
      onCommand={(id) => {
        const size = sizes.find((d) => id === d);
        if (size) board.changeDensity(size);
        else board.collapse(expand ? [] : groups.map((g) => g.label));
      }}
    />
  );
}

type BoardProps<T extends BuilderListItem> = Pick<
  BuilderListPaneProps<T>,
  | "groups"
  | "collapsed"
  | "onToggleGroup"
  | "selectedEntryId"
  | "onSelectEntry"
  | "onIncreaseEntry"
  | "onDecreaseEntry"
  | "sections"
  | "activeSection"
> & {
  board: DeckBoardActions;
  bucket: ManaCurveBucketIndex | null;
};

export function DeckBoard<T extends BuilderListItem>({
  board,
  groups,
  collapsed,
  onToggleGroup,
  selectedEntryId,
  onSelectEntry,
  onIncreaseEntry,
  onDecreaseEntry,
  sections,
  activeSection,
  bucket,
}: BoardProps<T>): ReactElement {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [menu, setMenu] = useState<string | null>(null);
  useLayoutEffect(() => {
    setWidth(ref.current?.clientWidth ?? 0);
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(entry.contentRect.width);
    });
    if (ref.current) observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  const { view, density, marked } = board;
  const start = useRef<{ x: number; y: number } | null>(null);
  const ghost = useRef<HTMLDivElement>(null);
  const didDrag = useRef(false);
  const dropTab = (e: PointerEvent) => {
    const tab = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest('[role="tab"]');
    const pane = ref.current?.closest("section");
    if (!pane || !tab || !pane.contains(tab)) return;
    return sections[
      Array.from(pane.querySelectorAll('[role="tab"]')).indexOf(tab)
    ];
  };
  const cancelDrag = () => {
    start.current = null;
    if (ghost.current) ghost.current.hidden = true;
  };
  useLayoutEffect(() => {
    const cancel = (event: KeyboardEvent) => {
      if (event.key === "Escape") cancelDrag();
    };
    window.addEventListener("keydown", cancel);
    return () => window.removeEventListener("keydown", cancel);
  }, []);
  const list = view === "list";
  const grid = view === "grid";
  const min = (
    list
      ? { Compact: 229, Standard: 291, Large: 536 }
      : { Compact: 137, Standard: 172, Large: 226 }
  )[density];
  const count = Math.max(1, Math.floor((width + 16) / min));
  const destinations = sections.filter((s) => s.id !== activeSection);
  const singleGroup =
    groups.filter((g) => !g.entries[0]?.hideStepper).length === 1;
  const columns = Array.from(
    { length: grid || singleGroup ? 1 : count },
    () => ({
      height: 0,
      groups: [] as BuilderListGroup<T>[],
    }),
  );
  // Place whole groups in the shortest available column. The final card is fully exposed.
  for (const group of groups) {
    const col = columns.reduce((a, b) => (a.height <= b.height ? a : b));
    col.groups.push(group);
    col.height += 60;
    if (!collapsed.includes(group.label))
      col.height += list
        ? group.entries.length * 44
        : (width / count) * (1.4 + 0.22 * (group.entries.length - 1));
  }
  const toggle = (id: string) =>
    board.mark(
      marked.includes(id)
        ? marked.filter((key) => key !== id)
        : [...marked, id],
    );
  const targets = (id: string) => (marked.includes(id) ? marked : [id]);
  function renderCard(entry: T, row: boolean, label: string) {
    const key = JSON.stringify([label, entry.id]);
    const { id, name, hideStepper: role } = entry;
    const selected = id === selectedEntryId;
    const checked = marked.includes(id);
    const matches = bucket !== null && entryCurveBucketIndex(entry) === bucket;
    const ids = targets(id);
    const actions = (
      <button
        type="button"
        aria-label={`Actions for ${name}`}
        className={b.quickButton}
        aria-haspopup="menu"
        onClick={() => setMenu(key)}
      >
        <MoreVertical />
      </button>
    );
    return (
      <div
        key={id}
        data-entry-id={id}
        data-selected={selected || undefined}
        data-marked={checked || undefined}
        className={
          row
            ? `${b.row} ${curve.curveRow}`
            : `${s.stackCard} ${b.face} ${curve.curveStackCard}`
        }
        data-curve-match={matches || undefined}
        data-curve-dim={(bucket !== null && !matches) || undefined}
        onPointerEnter={(event) => {
          if (event.pointerType === "mouse" && !event.buttons && !menu)
            board.hover(id);
        }}
        onPointerLeave={() => board.hover(null)}
        onContextMenu={(event) => {
          if (!role) {
            event.preventDefault();
            setMenu(key);
          }
        }}
      >
        <button
          type="button"
          className={s.rowSelect}
          aria-label={entry.ariaLabel}
          aria-pressed={selected || checked}
          onPointerDown={(event) => {
            didDrag.current = false;
            if (role || event.pointerType === "touch" || event.button !== 0)
              return;
            start.current = { x: event.clientX, y: event.clientY };
            event.currentTarget.setPointerCapture(event.pointerId);
          }}
          onPointerMove={(event) => {
            const label = ghost.current;
            if (!start.current || !label || !(event.buttons & 1)) return;
            if (!didDrag.current) {
              if (
                Math.hypot(
                  event.clientX - start.current.x,
                  event.clientY - start.current.y,
                ) < 6
              )
                return;
              didDrag.current = true;
              board.hover(null);
            }
            const target = dropTab(event);
            const subject = ids.length > 1 ? `${ids.length} selected` : name;
            label.textContent =
              target && target.id !== activeSection
                ? `${subject} → ${target.label}`
                : subject;
            label.style.left = `${event.clientX + 12}px`;
            label.style.top = `${event.clientY + 12}px`;
            label.hidden = false;
          }}
          onPointerUp={(event) => {
            const target =
              didDrag.current && start.current ? dropTab(event) : null;
            cancelDrag();
            if (target && target.id !== activeSection)
              board.move(ids, target.id);
          }}
          onLostPointerCapture={cancelDrag}
          onPointerCancel={cancelDrag}
          onClick={(event) => {
            if (event.detail && didDrag.current) return;
            if (!role && (event.ctrlKey || event.metaKey || marked.length))
              toggle(id);
            else onSelectEntry(entry);
          }}
        />
        {row ? (
          <>
            <span className={b.number}>
              {checked ? <Check /> : entry.quantity}
            </span>
            {entry.artUrl ? (
              <img
                className={s.thumb}
                src={entry.artUrl}
                alt=""
                loading="lazy"
              />
            ) : (
              <span />
            )}
            <span className={s.cardName}>{name}</span>
            <span className={b.cost}>
              {entry.invalidMark ?? entry.statusMark}
              <CardCostPips cost={entry.cost} />
            </span>
          </>
        ) : (
          <>
            <span aria-hidden="true" className={s.stackCardFallback}>
              {name}
            </span>
            {entry.faceUrl && (
              <img
                className={`${s.stackCardImg} ${b.art}`}
                src={entry.faceUrl}
                alt={name}
                loading="lazy"
                decoding="async"
              />
            )}
            {(checked || Number(entry.quantity) > 1) && (
              <span className={s.stackQtyBadge}>
                {checked ? <Check /> : `×${entry.quantity}`}
              </span>
            )}
            {(entry.invalidMark ?? entry.statusMark) && (
              <span className={s.stackInvalid}>
                {entry.invalidMark ?? entry.statusMark}
              </span>
            )}
          </>
        )}
        {!role && (
          <span className={b.quick} data-open={menu === key || undefined}>
            {!marked.length && (
              <>
                <button
                  type="button"
                  className={b.quickButton}
                  aria-label={`${entry.removeOnDecrease ? "Remove" : "Decrease"} ${name}`}
                  onClick={(e) =>
                    onDecreaseEntry(entry, {
                      shift: e.shiftKey,
                      ctrlOrMeta: e.ctrlKey || e.metaKey,
                    })
                  }
                >
                  <Minus />
                </button>
                {entry.canIncrease !== false && (
                  <button
                    type="button"
                    className={b.quickButton}
                    aria-label={`Increase ${name}`}
                    onClick={(e) =>
                      onIncreaseEntry(entry, {
                        shift: e.shiftKey,
                        ctrlOrMeta: e.ctrlKey || e.metaKey,
                      })
                    }
                  >
                    <Plus />
                  </button>
                )}
              </>
            )}
            {menu === key ? (
              <ActionMenu
                defaultOpen
                heading={ids.length > 1 ? `${ids.length} selected` : name}
                label={`Actions for ${name}`}
                trigger={actions}
                onOpenChange={(open) => {
                  if (!open) setMenu(null);
                }}
                commands={[
                  { id: "inspect", label: "Inspect" },
                  ...(ids.length === 1
                    ? [
                        ...(entry.canIncrease !== false
                          ? [{ id: "add", label: "Add a copy", trailing: "+" }]
                          : []),
                        {
                          id: "subtract",
                          label: entry.removeOnDecrease
                            ? "Remove card"
                            : "Remove a copy",
                          trailing: "−",
                        },
                      ]
                    : []),
                  ...destinations.map((sec, i) => ({
                    id: sec.id,
                    label: "Move to " + sec.label,
                    dividerBefore: i === 0,
                  })),
                  {
                    id: "tags",
                    label: "Edit tags",
                    dividerBefore: true,
                    trailing: "T",
                  },
                  {
                    id: "mark",
                    label: checked ? "Deselect" : "Select multiple",
                    trailing: "Ctrl click",
                  },
                ]}
                onCommand={(command) => {
                  setMenu(null);
                  switch (command) {
                    case "inspect":
                      onSelectEntry(entry);
                      break;
                    case "add":
                      onIncreaseEntry(entry);
                      break;
                    case "subtract":
                      onDecreaseEntry(entry);
                      break;
                    case "tags":
                      board.tag(ids);
                      break;
                    case "mark":
                      toggle(id);
                      break;
                    default:
                      board.move(ids, command);
                  }
                }}
              />
            ) : (
              actions
            )}
          </span>
        )}
      </div>
    );
  }
  return (
    <div ref={ref} className={b.board} data-density={density} data-view={view}>
      {createPortal(
        <div hidden aria-hidden ref={ghost} className={b.dragLabel} />,
        document.body,
      )}
      {marked.length > 0 && (
        <div className={b.bulk}>
          <strong>{marked.length} selected</strong>
          <ActionButton
            treatment="compact-form"
            icon={<Tag />}
            onClick={() => board.tag(marked)}
          >
            Tags
          </ActionButton>
          {destinations.map((sec) => (
            <ActionButton
              key={sec.id}
              treatment="compact-form"
              onClick={() => board.move(marked, sec.id)}
            >
              {sec.label}
            </ActionButton>
          ))}
          <ActionButton
            treatment="compact-form"
            className={s.iconOnly}
            icon={<X />}
            aria-label="Clear selection"
            onClick={() => board.mark([])}
          />
        </div>
      )}
      <div className={b.columns}>
        {columns.map((column, index) => (
          <div key={index} className={b.column}>
            {column.groups.map((group) => {
              const open = !collapsed.includes(group.label);
              const leader = !!group.entries[0]?.hideStepper;
              const row = list || ((grid || singleGroup) && leader);
              const spread = singleGroup && !grid && !leader && count > 1;
              const chunkSize = Math.ceil(group.entries.length / count);
              return (
                <div key={group.label}>
                  <button
                    type="button"
                    className={`${b.heading} ${dividerBottom}`}
                    aria-expanded={open}
                    onClick={() => onToggleGroup(group.label)}
                  >
                    <ChevronDown />
                    <span>{group.label}</span>
                    <span className={b.count}>{group.count}</span>
                  </button>
                  {open &&
                    (spread ? (
                      <div className={b.columns}>
                        {Array.from({ length: count }, (_, i) => (
                          <div key={i} className={list ? b.rows : b.stack}>
                            {group.entries
                              .slice(i * chunkSize, (i + 1) * chunkSize)
                              .map((entry) =>
                                renderCard(entry, row, group.label),
                              )}
                          </div>
                        ))}
                      </div>
                    ) : (
                      <div
                        className={row ? b.rows : grid ? b.grid : b.stack}
                        style={
                          grid && !row
                            ? {
                                gridTemplateColumns: `repeat(${count},minmax(0,1fr))`,
                              }
                            : undefined
                        }
                      >
                        {group.entries.map((entry) =>
                          renderCard(entry, row, group.label),
                        )}
                      </div>
                    ))}
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}
