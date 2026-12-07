import { useId, type KeyboardEvent, type ReactElement } from "react";
import { motion } from "motion/react";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import * as s from "./tabBar.css";

const INDICATOR_SPRING = {
  type: "spring" as const,
  stiffness: 480,
  damping: 36,
};

export interface TabBarItem<T extends string = string> {
  value: T;
  label: string;
  /** Optional count pill (e.g. Deck/Cube Builder card counts or My Market position counts). */
  count?: string | number | undefined;
  /** Optional status indicator dot next to the label. */
  dot?: "gold" | "danger" | undefined;
  /** Accessible label for the status dot when present. */
  dotLabel?: string | undefined;
  disabled?: boolean | undefined;
}

export interface TabBarProps<T extends string = string> {
  /** Accessible name for the tablist. */
  label: string;
  tabs: readonly TabBarItem<T>[];
  value: T;
  onValueChange: (value: T) => void;
  /**
   * "stretch" distributes tabs into equal-width columns (e.g. Deck/Cube Builder, Trade Room).
   * "inline" left-aligns auto-width tabs (e.g. Draft Rules, My Market, Import Dialog).
   */
  layout?: "stretch" | "inline";
  /** Draw the 1px bottom glass divider beneath the tab bar (default true). */
  bordered?: boolean;
  /** Disables all tabs (e.g. during an active form submission). */
  disabled?: boolean;
  /** Optional shared-element layoutId for the sliding underline. Defaults to a unique id per bar. */
  layoutId?: string;
  className?: string;
}

/**
 * Canonical horizontal underline tab bar for Spellwake (serif labels, sliding
 * champagne-gold active underline, optional count pill or status dot, and full
 * keyboard navigation).
 */
export function TabBar<T extends string = string>({
  label,
  tabs,
  value,
  onValueChange,
  layout = "stretch",
  bordered = true,
  disabled = false,
  layoutId,
  className,
}: TabBarProps<T>): ReactElement {
  const autoId = useId();
  const allowsMotion = useAllowsControlMotion();
  const resolvedLayoutId = layoutId ?? `sw-tab-indicator-${autoId}`;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (disabled) return;
    const enabledIndices = tabs
      .map((item, idx) => (!item.disabled ? idx : -1))
      .filter((idx) => idx >= 0);
    if (enabledIndices.length === 0) return;

    const currentIndex = tabs.findIndex((item) => item.value === value);
    const pos = enabledIndices.indexOf(currentIndex);
    let nextPos: number | null = null;

    if (event.key === "ArrowRight") {
      nextPos = pos < 0 ? 0 : (pos + 1) % enabledIndices.length;
    } else if (event.key === "ArrowLeft") {
      nextPos =
        pos < 0
          ? enabledIndices.length - 1
          : (pos - 1 + enabledIndices.length) % enabledIndices.length;
    } else if (event.key === "Home") {
      nextPos = 0;
    } else if (event.key === "End") {
      nextPos = enabledIndices.length - 1;
    }
    if (nextPos === null) return;

    event.preventDefault();
    const nextIndex = enabledIndices[nextPos];
    if (nextIndex === undefined) return;
    const nextTab = tabs[nextIndex];
    if (!nextTab) return;
    onValueChange(nextTab.value);
    const buttons =
      event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    buttons[nextIndex]?.focus();
  };

  const listClass = [
    layout === "inline" ? s.listInline : s.listStretch,
    bordered ? s.listBordered : "",
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div
      className={listClass}
      role="tablist"
      aria-label={label}
      onKeyDown={handleKeyDown}
    >
      {tabs.map((item) => {
        const isActive = item.value === value;
        const isDisabled = disabled || Boolean(item.disabled);
        return (
          <button
            key={item.value}
            type="button"
            role="tab"
            aria-selected={isActive}
            tabIndex={isActive ? 0 : -1}
            disabled={isDisabled}
            className={s.tab}
            onClick={() => {
              if (!isDisabled) onValueChange(item.value);
            }}
          >
            <span>{item.label}</span>
            {item.count !== undefined && (
              <span className={s.count}>{item.count}</span>
            )}
            {item.dot && (
              <span
                className={item.dot === "danger" ? s.dotDanger : s.dotGold}
                aria-label={item.dotLabel}
                aria-hidden={item.dotLabel ? undefined : true}
              />
            )}
            {isActive && (
              <motion.span
                layoutId={resolvedLayoutId}
                className={s.indicator}
                transition={allowsMotion ? INDICATOR_SPRING : { duration: 0 }}
                aria-hidden="true"
              />
            )}
          </button>
        );
      })}
    </div>
  );
}
