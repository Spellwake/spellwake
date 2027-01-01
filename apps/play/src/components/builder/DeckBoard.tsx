import {
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type PointerEvent,
} from "react";
import { DeckGroupIcon } from "./DeckGroupIcon";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import {
  ActionButton,
  ActionMenu,
  QuantityControl,
  RadioGroup,
} from "@spellwake/ui";
import {
  Check,
  CheckToSlot,
  ChevronDown,
  Grip,
  Layers,
  LayoutList,
  MoreVertical,
  SlidersHorizontal,
  X,
} from "@spellwake/ui/icons";
import { controlTokens, dividerBottom } from "@spellwake/ui/tokens";
import { CardFace } from "../../routes/cards/CardFace";
import { useContentWarningBlurred } from "../../routes/cards/card-preview-policy";
import { faceImageBlurred } from "../../routes/cards/cards.css";
import { BuilderListRowContent } from "./BuilderListRowContent";
import { resolveCardDisplayName } from "../../data/card-display-name";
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
  selecting: boolean;
  mark: (ids: string[] | null) => void;
  move: (ids: readonly string[], to: string) => void;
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
        { value: "list", label: "List", icon: <LayoutList /> },
        { value: "cards", label: "Stacks", icon: <Layers /> },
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
    <div className={b.displayTools}>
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
    </div>
  );
}

export function SelectionToolbar({
  board,
  groups,
  sections,
  activeSection,
}: Pick<
  BoardProps<BuilderListItem>,
  "board" | "groups" | "sections" | "activeSection"
>) {
  const { marked, mark } = board;
  const ids = groups.flatMap((g) =>
    g.entries.filter((e) => !e.hideStepper).map((e) => e.id),
  );
  const all = ids.length > 0 && ids.every((id) => marked.includes(id));
  return (
    <div className={b.bulk} role="group" aria-label="Multi-select actions">
      <strong aria-live="polite">
        <CheckToSlot />
        {marked.length} selected
      </strong>
      <ActionButton
        treatment="compact-form"
        disabled={!ids.length}
        onClick={() => mark(all ? [] : ids)}
      >
        {all ? "Clear all" : "Select all"}
      </ActionButton>
      <ActionMenu
        label="Move selected cards"
        trigger={
          <ActionButton treatment="compact-form" disabled={!marked.length}>
            Move to <ChevronDown />
          </ActionButton>
        }
        commands={sections
          .filter((sec) => sec.id !== activeSection)
          .map((sec) => ({ id: sec.id, label: sec.label }))}
        onCommand={(to) => board.move(marked, to)}
      />
      <ActionButton
        treatment="compact-form"
        className={s.iconOnly}
        icon={<X />}
        aria-label="Exit multi-select"
        title="Exit multi-select (Esc)"
        onClick={() => mark(null)}
      />
    </div>
  );
}

function BoardCompactThumb({
  url,
  name,
  contentWarning,
}: {
  url: string | null | undefined;
  name: string;
  contentWarning?: boolean | undefined;
}): ReactElement {
  const isBlurred = useContentWarningBlurred(name, contentWarning);
  if (!url) return <span />;
  return (
    <img
      className={isBlurred ? `${s.thumb} ${faceImageBlurred}` : s.thumb}
      style={isBlurred ? { clipPath: `inset(0 round ${controlTokens.radius.sm})` } : undefined}
      src={url}
      alt=""
      loading="lazy"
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
  | "onInspectEntry"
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
  onInspectEntry,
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
  const fullList = list && density !== "Compact";
  const min = list ? 291 : { Compact: 137, Standard: 172, Large: 226 }[density];
  const count = fullList ? 1 : Math.max(1, Math.floor((width + 16) / min));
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
    const selecting = board.selecting && !role;
    const selected = !board.selecting && id === selectedEntryId;
    const checked = marked.includes(id);
    const check = selecting ? (
      <span aria-hidden="true" className={b.checkbox}>
        {checked && <Check />}
      </span>
    ) : null;
    const display = resolveCardDisplayName(name, entry.flavorName);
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
        data-card-tile={!row ? "" : undefined}
        data-selected={selected || checked || undefined}
        data-marked={checked || undefined}
        className={
          row
            ? `${fullList ? s.listRow : b.row} ${curve.curveRow}`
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
          if (!role && !selecting) {
            event.preventDefault();
            setMenu(key);
          }
        }}
      >
        <button
          type="button"
          className={s.rowSelect}
          aria-label={
            selecting
              ? `Select ${name}, ${entry.quantity} ${entry.quantity === "1" ? "copy" : "copies"}`
              : entry.ariaLabel
          }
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
            if (!role && (event.ctrlKey || event.metaKey || selecting))
              toggle(id);
            else onSelectEntry(entry);
          }}
          onDoubleClick={(event) => {
            if (row || selecting || !onInspectEntry) return;
            const faceEl =
              event.currentTarget.parentElement?.querySelector<HTMLElement>(
                "[data-card-face]",
              ) ?? null;
            onInspectEntry(entry, faceEl);
          }}
        />
        {fullList ? (
          <BuilderListRowContent
            entry={entry}
            onIncreaseEntry={onIncreaseEntry}
            onDecreaseEntry={onDecreaseEntry}
            selectionControl={
              selecting ? (
                <span className={b.selectionCount}>
                  {check}
                  {entry.quantity}
                </span>
              ) : undefined
            }
          />
        ) : row ? (
          <>
            <span className={b.number}>{check ?? entry.quantity}</span>
            <BoardCompactThumb
              url={entry.artUrl}
              name={name}
              contentWarning={entry.contentWarning}
            />
            <span className={s.cardName} title={display.inlineText}>
              {display.primary}
              {display.oracleSubtitle ? (
                <span className={s.cardOracleAlias}>
                  {" "}
                  ({display.oracleSubtitle})
                </span>
              ) : null}
            </span>
            <span className={b.cost}>
              {entry.invalidMark ?? entry.statusMark}
              {entry.cost?.length ? <CardCostPips cost={entry.cost} /> : null}
            </span>
          </>
        ) : (
          <>
            <span className={`${s.stackCardImg} ${b.art}`}>
              <CardFace
                url={entry.faceUrl ?? null}
                name={display.inlineText}
                finish={entry.finish}
                setCode={entry.setCode}
                collectorNumber={entry.collectorNumber}
                layout={entry.layout}
                promoTypes={entry.promoTypes}
                serialNumber={entry.serialNumber}
                borderColor={entry.borderColor}
                squareCorners={entry.squareCorners}
                contentWarning={entry.contentWarning}
                loading="lazy"
              />
            </span>
            {check}
            {Number(entry.quantity) > 1 && (
              <span className={s.stackQtyBadge}>{`×${entry.quantity}`}</span>
            )}
            {(entry.invalidMark ?? entry.statusMark) && (
              <span className={s.stackInvalid}>
                {entry.invalidMark ?? entry.statusMark}
              </span>
            )}
          </>
        )}
        {!role && !selecting && (
          <span
            data-inline-stepper=""
            className={b.quick}
            data-open={menu === key || undefined}
          >
            {!fullList && (
              <QuantityControl
                label={name}
                value={entry.quantity}
                size="xs"
                surface="glass"
                stopPropagation
                removeOnDecrease={Boolean(entry.removeOnDecrease)}
                canDecrease
                canIncrease={entry.canIncrease !== false}
                onDecrease={(mods) => onDecreaseEntry(entry, mods)}
                onIncrease={(mods) => onIncreaseEntry(entry, mods)}
              />
            )}
            {menu === key ? (
              <ActionMenu
                defaultOpen
                heading={name}
                label={`Actions for ${name}`}
                trigger={actions}
                onOpenChange={(open) => {
                  if (!open) setMenu(null);
                }}
                commands={[
                  { id: "inspect", label: "Inspect" },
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
                  ...destinations.map((sec, i) => ({
                    id: sec.id,
                    label: "Move to " + sec.label,
                    dividerBefore: i === 0,
                  })),
                  {
                    dividerBefore: true,
                    id: "mark",
                    label: "Select multiple",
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
      <div className={b.columns}>
        {columns.map((column, index) => (
          <div key={index} className={fullList ? undefined : b.column}>
            {column.groups.map((group) => {
              const open = !collapsed.includes(group.label);
              const leader = !!group.entries[0]?.hideStepper;
              const row = list || ((grid || singleGroup) && leader);
              const spread = singleGroup && !grid && !leader && count > 1;
              const chunkSize = Math.ceil(group.entries.length / count);
              return (
                <div
                  key={group.label}
                  className={fullList ? s.group : undefined}
                >
                  <button
                    type="button"
                    className={
                      fullList ? s.groupHead : `${b.heading} ${dividerBottom}`
                    }
                    aria-expanded={open}
                    onClick={() => onToggleGroup(group.label)}
                  >
                    <ChevronDown />
                    <DeckGroupIcon label={group.label} />
                    <span>{group.label}</span>
                    <span className={fullList ? s.groupCount : b.count}>
                      {group.count}
                    </span>
                  </button>
                  <AnimatePresence initial={false}>
                    {open && (
                      <motion.div
                        key="deck-group-body"
                        initial={{ height: 0, opacity: 0, overflow: "hidden" }}
                        animate={{
                          height: "auto",
                          opacity: 1,
                          transitionEnd: { overflow: "visible" },
                        }}
                        exit={{ height: 0, opacity: 0, overflow: "hidden" }}
                        transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
                      >
                        {fullList ? (
                          group.entries.map((entry) =>
                            renderCard(entry, true, group.label),
                          )
                        ) : spread ? (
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
                        )}
                      </motion.div>
                    )}
                  </AnimatePresence>
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}
