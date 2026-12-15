import {
  clearGamepadFocusIndicator,
  focusWithGamepad,
  type SpatialDirection,
} from "../lib/spatial-navigation";

/**
 * Zone-based tabletop focus navigation for controller play on the 3D match
 * board: D-pad / Left Stick Up & Down step cleanly across logical tabletop
 * rows (Hand -> Your Lands -> Your Creatures -> Stack -> Opponent Board -> Seat Bar),
 * while Left & Right step card-by-card along the active row.
 */

export type TabletopZoneKind =
  | "hand"
  | "your_lands"
  | "your_creatures"
  | "stack"
  | "opponent_board"
  | "seat_bar";

export interface TabletopFocusItem {
  readonly id: string;
  readonly centerX: number;
  readonly centerY: number;
  /** Playable hand card, offered choice, or valid target for initial focus preference. */
  readonly priority?: boolean;
}

export interface TabletopZoneBand {
  readonly zone: TabletopZoneKind;
  readonly items: readonly TabletopFocusItem[];
}

export const TABLETOP_ZONE_ORDER: readonly TabletopZoneKind[] = [
  "hand",
  "your_lands",
  "your_creatures",
  "stack",
  "opponent_board",
  "seat_bar",
];

/**
 * Pure directional focus transition across ordered tabletop zone bands.
 * - Entering from `null`: picks the first priority item (playable/targetable),
 *   else the middle card in `hand`, else the first item in the lowest zone.
 * - Left / Right: steps card-by-card inside the current zone (clamped at edges).
 * - Up / Down: jumps to the adjacent non-empty zone, choosing the card whose
 *   horizontal center is closest to the current card.
 */
export function stepTabletopZoneFocus(
  zones: readonly TabletopZoneBand[],
  currentId: string | null,
  direction: SpatialDirection,
): TabletopFocusItem | null {
  const nonEmpty = zones.filter((band) => band.items.length > 0);
  if (nonEmpty.length === 0) return null;

  if (currentId === null) {
    for (const band of nonEmpty) {
      const priorityItem = band.items.find((item) => item.priority);
      if (priorityItem) return priorityItem;
    }
    const handBand = nonEmpty.find((band) => band.zone === "hand");
    if (handBand) {
      return handBand.items[Math.floor(handBand.items.length / 2)] ?? null;
    }
    return nonEmpty[0]?.items[0] ?? null;
  }

  let bandIndex = -1;
  let itemIndex = -1;
  for (let b = 0; b < nonEmpty.length; b += 1) {
    const idx = nonEmpty[b]!.items.findIndex((item) => item.id === currentId);
    if (idx >= 0) {
      bandIndex = b;
      itemIndex = idx;
      break;
    }
  }

  if (bandIndex < 0 || itemIndex < 0) {
    return stepTabletopZoneFocus(nonEmpty, null, direction);
  }

  const currentBand = nonEmpty[bandIndex]!;
  const currentItem = currentBand.items[itemIndex]!;

  if (direction === "left" || direction === "right") {
    const nextIdx =
      direction === "right"
        ? Math.min(currentBand.items.length - 1, itemIndex + 1)
        : Math.max(0, itemIndex - 1);
    return currentBand.items[nextIdx] ?? currentItem;
  }

  const targetBandIndex =
    direction === "up"
      ? Math.min(nonEmpty.length - 1, bandIndex + 1)
      : Math.max(0, bandIndex - 1);
  if (targetBandIndex === bandIndex) {
    return currentItem;
  }

  const targetBand = nonEmpty[targetBandIndex]!;
  let closest = targetBand.items[0]!;
  let closestDx = Math.abs(closest.centerX - currentItem.centerX);
  for (let i = 1; i < targetBand.items.length; i += 1) {
    const candidate = targetBand.items[i]!;
    const dx = Math.abs(candidate.centerX - currentItem.centerX);
    if (dx < closestDx) {
      closest = candidate;
      closestDx = dx;
    }
  }
  return closest;
}

interface DomTabletopEntry {
  readonly element: HTMLElement;
  readonly item: TabletopFocusItem;
}

function isVisibleButton(el: HTMLElement): boolean {
  if (el.hidden || el.hasAttribute("disabled")) return false;
  if (el.getAttribute("aria-disabled") === "true") return false;
  if (el.closest('[aria-hidden="true"], [inert]')) return false;
  const rect = el.getBoundingClientRect();
  return rect.width > 2 && rect.height > 2;
}

function toEntry(el: HTMLElement, id: string): DomTabletopEntry {
  const rect = el.getBoundingClientRect();
  const mark = el.getAttribute("data-mark");
  const priority =
    el.getAttribute("data-playable") === "true" ||
    el.getAttribute("data-offered") === "true" ||
    mark === "target" ||
    mark === "offered";
  return {
    element: el,
    item: {
      id,
      centerX: rect.left + rect.width / 2,
      centerY: rect.top + rect.height / 2,
      priority,
    },
  };
}

function sortLeftToRight(entries: DomTabletopEntry[]): DomTabletopEntry[] {
  return [...entries].sort((a, b) => a.item.centerX - b.item.centerX);
}

/** Collects live projected tabletop buttons grouped into bottom-to-top zones. */
function collectLiveTabletopZones(viewerSeatId: string): {
  readonly bands: readonly TabletopZoneBand[];
  readonly byId: ReadonlyMap<string, HTMLElement>;
  readonly idByElement: ReadonlyMap<HTMLElement, string>;
} {
  const byId = new Map<string, HTMLElement>();
  const idByElement = new Map<HTMLElement, string>();
  let nextId = 0;

  const register = (el: HTMLElement): DomTabletopEntry | null => {
    if (idByElement.has(el) || !isVisibleButton(el)) return null;
    const id = `tt-${nextId++}`;
    byId.set(id, el);
    idByElement.set(el, id);
    return toEntry(el, id);
  };

  const handEntries: DomTabletopEntry[] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    'button[data-zone="hand"], button[data-zone="command"]',
  )) {
    const entry = register(el);
    if (entry) handEntries.push(entry);
  }

  const ownBoardRaw: DomTabletopEntry[] = [];
  const oppBoardRaw: DomTabletopEntry[] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    "button[data-board-card]",
  )) {
    const entry = register(el);
    if (!entry) continue;
    if (el.getAttribute("data-board-card") === viewerSeatId) {
      ownBoardRaw.push(entry);
    } else {
      oppBoardRaw.push(entry);
    }
  }

  // Split viewer's battlefield cleanly into creatures/front row (smaller Y) and
  // lands/piles/back row (larger Y) when vertically separated.
  const yourLands: DomTabletopEntry[] = [];
  const yourCreatures: DomTabletopEntry[] = [];
  if (ownBoardRaw.length > 0) {
    const ys = ownBoardRaw.map((e) => e.item.centerY);
    const minY = Math.min(...ys);
    const maxY = Math.max(...ys);
    const hasTwoRows = maxY - minY >= 42;
    const midY = (minY + maxY) / 2;
    for (const entry of ownBoardRaw) {
      const isPile = entry.element.hasAttribute("data-pile");
      if (!hasTwoRows) {
        if (isPile) yourLands.push(entry);
        else yourCreatures.push(entry);
      } else if (isPile || entry.item.centerY >= midY) {
        yourLands.push(entry);
      } else {
        yourCreatures.push(entry);
      }
    }
  }

  const stackEntries: DomTabletopEntry[] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    'button[data-zone="stack"], [data-stack-entry] button',
  )) {
    const entry = register(el);
    if (entry) stackEntries.push(entry);
  }

  const seatEntries: DomTabletopEntry[] = [];
  for (const el of document.querySelectorAll<HTMLElement>(
    "button[data-camera-seat]",
  )) {
    const entry = register(el);
    if (entry) seatEntries.push(entry);
  }

  const bands: TabletopZoneBand[] = [
    { zone: "hand", items: sortLeftToRight(handEntries).map((e) => e.item) },
    {
      zone: "your_lands",
      items: sortLeftToRight(yourLands).map((e) => e.item),
    },
    {
      zone: "your_creatures",
      items: sortLeftToRight(yourCreatures).map((e) => e.item),
    },
    { zone: "stack", items: sortLeftToRight(stackEntries).map((e) => e.item) },
    {
      zone: "opponent_board",
      items: sortLeftToRight(oppBoardRaw).map((e) => e.item),
    },
    {
      zone: "seat_bar",
      items: sortLeftToRight(seatEntries).map((e) => e.item),
    },
  ];

  return { bands, byId, idByElement };
}

/** True when a tabletop card, pile, or seat button currently holds DOM focus. */
export function isTabletopItemFocused(): boolean {
  if (typeof document === "undefined") return false;
  const active = document.activeElement;
  if (!(active instanceof HTMLElement)) return false;
  return (
    active.hasAttribute("data-zone") ||
    active.hasAttribute("data-board-card") ||
    active.hasAttribute("data-camera-seat")
  );
}

/** Moves controller focus across tabletop zones/cards. Returns true if moved. */
export function moveTabletopFocus(
  direction: SpatialDirection,
  viewerSeatId: string,
): boolean {
  if (typeof document === "undefined") return false;
  const { bands, byId, idByElement } = collectLiveTabletopZones(viewerSeatId);
  const active = document.activeElement as HTMLElement | null;
  const currentId = active ? (idByElement.get(active) ?? null) : null;

  const target = stepTabletopZoneFocus(bands, currentId, direction);
  if (!target) return false;
  const nextEl = byId.get(target.id);
  if (!nextEl) return false;
  focusWithGamepad(nextEl, { scrollIntoView: false });
  return true;
}

/** Clicks the currently focused tabletop card/permanent/pile/seat button. */
export function activateFocusedTabletopItem(): boolean {
  if (!isTabletopItemFocused()) return false;
  const active = document.activeElement as HTMLElement;
  active.click();
  return true;
}

/** Returns the game-object handle for the currently focused tabletop card, if any. */
export function getFocusedTabletopCardHandle(): string | null {
  if (typeof document === "undefined") return null;
  const active = document.activeElement;
  if (!(active instanceof HTMLElement)) return null;
  if (
    !active.hasAttribute("data-zone") &&
    !active.hasAttribute("data-board-card")
  ) {
    return null;
  }
  const anchor = active.closest<HTMLElement>('[data-anchor^="card:"]');
  const value = anchor?.getAttribute("data-anchor");
  if (!value || !value.startsWith("card:")) return null;
  const handle = value.slice("card:".length);
  return handle.length > 0 ? handle : null;
}

/** Opens Card Inspect on the currently focused tabletop card via callback or fallback contextmenu. */
export function inspectFocusedTabletopCard(
  onInspect?: (handle: string) => void,
): boolean {
  const handle = getFocusedTabletopCardHandle();
  if (handle && onInspect) {
    onInspect(handle);
    return true;
  }
  if (typeof document === "undefined") return false;
  const active = document.activeElement;
  if (!(active instanceof HTMLElement)) return false;
  if (
    !active.hasAttribute("data-zone") &&
    !active.hasAttribute("data-board-card")
  ) {
    return false;
  }
  active.dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
  );
  return true;
}

/** Clears tabletop card focus so subsequent South presses pass priority cleanly. */
export function clearTabletopFocus(): boolean {
  if (!isTabletopItemFocused()) return false;
  const active = document.activeElement as HTMLElement;
  active.blur();
  clearGamepadFocusIndicator();
  return true;
}
