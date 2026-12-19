import { useEffect, useRef, type RefObject } from "react";

export type BuilderGroupItem = {
  id: string;
};

export type BuilderVisualGroup<T extends BuilderGroupItem = BuilderGroupItem> =
  {
    label: string;
    entries: readonly T[];
  };

/**
 * Computes the next visual entry to select after removing `removedId` from
 * `groups`: next card in same group -> card above in same group -> first card
 * in next group -> last card in previous group.
 */
export function findNextVisualSelection<T extends BuilderGroupItem>(
  groups: readonly BuilderVisualGroup<T>[],
  removedId: string,
): { entryId: string; groupLabel: string } | null {
  const nonEmpty = groups.filter((g) => g.entries.length > 0);
  const groupIdx = nonEmpty.findIndex((g) =>
    g.entries.some((e) => e.id === removedId),
  );
  if (groupIdx < 0) return null;
  const group = nonEmpty[groupIdx];
  if (!group) return null;
  const cardIdx = group.entries.findIndex((e) => e.id === removedId);

  if (group.entries[cardIdx + 1]) {
    return {
      entryId: group.entries[cardIdx + 1]!.id,
      groupLabel: group.label,
    };
  }
  if (cardIdx > 0 && group.entries[cardIdx - 1]) {
    return {
      entryId: group.entries[cardIdx - 1]!.id,
      groupLabel: group.label,
    };
  }
  if (nonEmpty[groupIdx + 1]?.entries[0]) {
    return {
      entryId: nonEmpty[groupIdx + 1]!.entries[0]!.id,
      groupLabel: nonEmpty[groupIdx + 1]!.label,
    };
  }
  if (groupIdx > 0 && nonEmpty[groupIdx - 1]?.entries.length) {
    const prev = nonEmpty[groupIdx - 1]!;
    return {
      entryId: prev.entries[prev.entries.length - 1]!.id,
      groupLabel: prev.label,
    };
  }
  return null;
}

/**
 * Scrolls to and focuses the row button for a given entry ID inside the builder
 * list/cards scroll container.
 */
export function focusBuilderEntry(
  scrollRef: RefObject<HTMLDivElement | null>,
  entryId: string,
): void {
  window.requestAnimationFrame(() => {
    const el = scrollRef.current?.querySelector<HTMLElement>(
      `[data-entry-id="${CSS.escape(entryId)}"]`,
    );
    el?.scrollIntoView({ block: "nearest", inline: "nearest" });
    const btn = el?.querySelector<HTMLButtonElement>("button[aria-pressed]");
    btn?.focus({ preventScroll: true });
  });
}

/**
 * The menu controls route the configured keyboard or controller action to the active builder.
 */
export function useBuilderSlashShortcut({
  searchWrapRef,
  onFocusSearch,
}: {
  searchWrapRef: RefObject<HTMLDivElement | null>;
  onFocusSearch: () => void;
}): void {
  const onFocusRef = useRef(onFocusSearch);
  onFocusRef.current = onFocusSearch;

  useEffect(() => {
    const onGlobalKey = (event: Event) => {
      event.preventDefault();
      onFocusRef.current();
      const input =
        searchWrapRef.current?.querySelector<HTMLInputElement>("input");
      input?.focus();
      input?.select();
    };
    window.addEventListener("spellwake:focus-builder-search", onGlobalKey);
    return () =>
      window.removeEventListener("spellwake:focus-builder-search", onGlobalKey);
  }, [searchWrapRef]);
}

/**
 * Shared window-level arrow-key navigation for Deck Builder and Cube Builder:
 * - List view: ArrowUp/ArrowDown cycles through all visible grouped entries
 *   (auto-expanding collapsed groups); ArrowLeft/ArrowRight delegates quantity
 *   adjustment or Shift/Ctrl+Arrow section moves to `onHorizontalAction`.
 * - Cards view: ArrowUp/ArrowDown cycles within a group stack; ArrowLeft/ArrowRight
 *   jumps between group columns.
 */
export function useBuilderArrowNavigation<T extends BuilderGroupItem>({
  disabled,
  view,
  groups,
  selectedEntryId,
  deckScrollRef,
  searchWrapRef,
  searchListRef,
  onExpandGroup,
  onSelectEntry,
  onHorizontalAction,
}: {
  disabled: boolean;
  view: "list" | "cards" | "grid";
  groups: readonly BuilderVisualGroup<T>[];
  selectedEntryId: string | null;
  deckScrollRef: RefObject<HTMLDivElement | null>;
  searchWrapRef: RefObject<HTMLDivElement | null>;
  searchListRef: RefObject<HTMLDivElement | null>;
  onExpandGroup: (groupLabel: string) => void;
  onSelectEntry: (entryId: string) => void;
  onHorizontalAction: (
    entry: T,
    direction: "left" | "right",
    modifiers: { shift: boolean; ctrlOrMeta: boolean },
  ) => void;
}): void {
  const handler = (event: globalThis.KeyboardEvent): void => {
    if (event.defaultPrevented || disabled) return;
    if (
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp" &&
      event.key !== "ArrowLeft" &&
      event.key !== "ArrowRight"
    ) {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.tagName === "SELECT" ||
        target.isContentEditable ||
        target.closest(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [role="tablist"], [role="radiogroup"], [data-builder-curve-dock]',
        ) ||
        searchWrapRef.current?.contains(target) ||
        searchListRef.current?.contains(target))
    ) {
      return;
    }
    if (
      document.querySelector(
        '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
      )
    ) {
      return;
    }

    const nonEmptyGroups = groups.filter((g) => g.entries.length > 0);
    if (nonEmptyGroups.length === 0) return;

    const flatEntries: { groupLabel: string; entry: T }[] =
      nonEmptyGroups.flatMap((g) =>
        g.entries.map((entry) => ({ groupLabel: g.label, entry })),
      );

    const focusEntry = (entryId: string, groupLabel: string) => {
      onExpandGroup(groupLabel);
      onSelectEntry(entryId);
      focusBuilderEntry(deckScrollRef, entryId);
    };

    if (view === "grid") {
      const nodes = Array.from(
        deckScrollRef.current?.querySelectorAll<HTMLElement>(
          "[data-entry-id]",
        ) ?? [],
      );
      const focused = nodes.findIndex((node) =>
        node.contains(document.activeElement),
      );
      const index =
        focused >= 0
          ? focused
          : nodes.findIndex((node) => node.dataset.entryId === selectedEntryId);
      const current = nodes[index];
      const forward = event.key === "ArrowDown" || event.key === "ArrowRight";
      const vertical = event.key === "ArrowDown" || event.key === "ArrowUp";
      const candidates = forward
        ? nodes.slice(index + 1)
        : nodes.slice(0, index < 0 ? nodes.length : index).reverse();
      const left = current?.getBoundingClientRect().left;
      const target =
        vertical && left != null
          ? (candidates.find(
              (node) => Math.abs(node.getBoundingClientRect().left - left) < 2,
            ) ??
            candidates.find(
              (node) =>
                node.getBoundingClientRect().top !==
                current?.getBoundingClientRect().top,
            ))
          : candidates[0];
      if (target?.dataset.entryId) {
        event.preventDefault();
        onSelectEntry(target.dataset.entryId);
        target.scrollIntoView({ block: "nearest" });
        target
          .querySelector<HTMLButtonElement>("button[aria-pressed]")
          ?.focus({ preventScroll: true });
      }
      return;
    }

    if (view === "list") {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const curIdx = flatEntries.findIndex(
          (item) => item.entry.id === selectedEntryId,
        );
        const delta = event.key === "ArrowDown" ? 1 : -1;
        const nextIdx =
          curIdx < 0
            ? event.key === "ArrowDown"
              ? 0
              : flatEntries.length - 1
            : (curIdx + delta + flatEntries.length) % flatEntries.length;
        const next = flatEntries[nextIdx];
        if (next) focusEntry(next.entry.id, next.groupLabel);
        return;
      }
      if (
        (event.key === "ArrowLeft" || event.key === "ArrowRight") &&
        selectedEntryId
      ) {
        const current = flatEntries.find(
          (item) => item.entry.id === selectedEntryId,
        )?.entry;
        if (!current) return;
        event.preventDefault();
        onHorizontalAction(
          current,
          event.key === "ArrowRight" ? "right" : "left",
          {
            shift: event.shiftKey,
            ctrlOrMeta: event.ctrlKey || event.metaKey,
          },
        );
      }
      return;
    }

    // Cards view: Up/Down cycles within the current group stack; Left/Right jumps between groups.
    event.preventDefault();
    const groupIdx = nonEmptyGroups.findIndex((g) =>
      g.entries.some((e) => e.id === selectedEntryId),
    );
    const cardIdx =
      groupIdx >= 0
        ? (nonEmptyGroups[groupIdx]?.entries.findIndex(
            (e) => e.id === selectedEntryId,
          ) ?? 0)
        : -1;

    if (groupIdx < 0) {
      const firstGroup = nonEmptyGroups[0];
      const firstEntry = firstGroup?.entries[0];
      if (firstGroup && firstEntry) {
        focusEntry(firstEntry.id, firstGroup.label);
      }
      return;
    }

    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const group = nonEmptyGroups[groupIdx];
      if (!group) return;
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const nextCardIdx =
        (cardIdx + delta + group.entries.length) % group.entries.length;
      const nextEntry = group.entries[nextCardIdx];
      if (nextEntry) focusEntry(nextEntry.id, group.label);
    } else {
      const delta = event.key === "ArrowRight" ? 1 : -1;
      const nextGroupIdx =
        (groupIdx + delta + nonEmptyGroups.length) % nonEmptyGroups.length;
      const nextGroup = nonEmptyGroups[nextGroupIdx];
      if (!nextGroup) return;
      const clampedCardIdx = Math.min(
        Math.max(cardIdx, 0),
        nextGroup.entries.length - 1,
      );
      const nextEntry = nextGroup.entries[clampedCardIdx];
      if (nextEntry) focusEntry(nextEntry.id, nextGroup.label);
    }
  };

  const handlerRef = useRef(handler);
  handlerRef.current = handler;

  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) =>
      handlerRef.current(event);
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
