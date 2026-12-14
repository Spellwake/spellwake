import type { NavigationActionId } from "../match/controls";

/**
 * Pure 2D geometric spatial focus navigation for Spellwake menus, dialogs,
 * grids, and side rails, plus DOM helpers for controller-driven focus,
 * tab/section cycling, slider nudging, and smooth Right-Stick scrolling.
 */

export type SpatialDirection = "up" | "down" | "left" | "right";

export interface RectLike {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
  readonly width: number;
  readonly height: number;
}

export interface SpatialCandidate {
  readonly id: string;
  readonly rect: RectLike;
}

const FOCUSABLE_SELECTOR = [
  'button:not([disabled]):not([aria-disabled="true"])',
  'a[href]:not([aria-disabled="true"])',
  '[role="tab"]:not([disabled]):not([aria-disabled="true"])',
  '[role="menuitem"]:not([disabled]):not([aria-disabled="true"])',
  '[role="option"]:not([disabled]):not([aria-disabled="true"])',
  '[role="switch"]:not([disabled]):not([aria-disabled="true"])',
  '[role="checkbox"]:not([disabled]):not([aria-disabled="true"])',
  '[role="radio"]:not([disabled]):not([aria-disabled="true"])',
  '[role="slider"]:not([disabled]):not([aria-disabled="true"])',
  '[role="combobox"]:not([disabled]):not([aria-disabled="true"])',
  'input:not([disabled]):not([type="hidden"])',
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"]):not([disabled])',
].join(", ");

const GAMEPAD_FOCUS_ATTR = "data-gamepad-focus";

function centerOf(rect: RectLike): { readonly x: number; readonly y: number } {
  return {
    x: rect.left + rect.width / 2,
    y: rect.top + rect.height / 2,
  };
}

function intervalsOverlap(
  aStart: number,
  aEnd: number,
  bStart: number,
  bEnd: number,
): boolean {
  return aStart < bEnd && bStart < aEnd;
}

/**
 * Picks the best 2D candidate in `direction` from `origin` using primary-axis
 * distance, cross-axis overlap priority, and Euclidean tie-breaking.
 */
export function pickSpatialCandidate(
  origin: RectLike,
  candidates: readonly SpatialCandidate[],
  direction: SpatialDirection,
): SpatialCandidate | null {
  const cur = centerOf(origin);
  let best: SpatialCandidate | null = null;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const candidate of candidates) {
    const rect = candidate.rect;
    if (rect.width <= 0 || rect.height <= 0) continue;
    const target = centerOf(rect);
    const dx = target.x - cur.x;
    const dy = target.y - cur.y;

    let primaryDist: number;
    let perpDist: number;
    let overlapsCross: boolean;

    switch (direction) {
      case "right":
        if (dx <= 2 && rect.left < origin.right - 2) continue;
        if (dx <= 0) continue;
        primaryDist = Math.max(0, rect.left - origin.right);
        perpDist = Math.abs(dy);
        overlapsCross = intervalsOverlap(
          origin.top,
          origin.bottom,
          rect.top,
          rect.bottom,
        );
        break;
      case "left":
        if (dx >= -2 && rect.right > origin.left + 2) continue;
        if (dx >= 0) continue;
        primaryDist = Math.max(0, origin.left - rect.right);
        perpDist = Math.abs(dy);
        overlapsCross = intervalsOverlap(
          origin.top,
          origin.bottom,
          rect.top,
          rect.bottom,
        );
        break;
      case "down":
        if (dy <= 2 && rect.top < origin.bottom - 2) continue;
        if (dy <= 0) continue;
        primaryDist = Math.max(0, rect.top - origin.bottom);
        perpDist = Math.abs(dx);
        overlapsCross = intervalsOverlap(
          origin.left,
          origin.right,
          rect.left,
          rect.right,
        );
        break;
      case "up":
        if (dy >= -2 && rect.bottom > origin.top + 2) continue;
        if (dy >= 0) continue;
        primaryDist = Math.max(0, origin.top - rect.bottom);
        perpDist = Math.abs(dx);
        overlapsCross = intervalsOverlap(
          origin.left,
          origin.right,
          rect.left,
          rect.right,
        );
        break;
    }

    const euclidean = Math.hypot(dx, dy);
    const perpWeight = overlapsCross ? 0.55 : 2.6;
    const score = primaryDist + perpDist * perpWeight + euclidean * 0.25;
    if (score < bestScore) {
      bestScore = score;
      best = candidate;
    }
  }

  return best;
}

/** Clears the controller focus indicator from every element in the document. */
export function clearGamepadFocusIndicator(): void {
  if (typeof document === "undefined") return;
  const marked = document.querySelectorAll<HTMLElement>(
    `[${GAMEPAD_FOCUS_ATTR}="true"]`,
  );
  for (const el of marked) {
    el.removeAttribute(GAMEPAD_FOCUS_ATTR);
  }
}

/** Applies native DOM focus plus the controller-visible focus ring attribute. */
export function focusWithGamepad(
  element: HTMLElement,
  options: { readonly scrollIntoView?: boolean } = {},
): void {
  clearGamepadFocusIndicator();
  element.setAttribute(GAMEPAD_FOCUS_ATTR, "true");
  element.focus({ preventScroll: options.scrollIntoView === false });
  if (options.scrollIntoView !== false) {
    element.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
}

function isElementVisible(el: HTMLElement): boolean {
  if (el.hidden || el.getAttribute("aria-hidden") === "true") return false;
  if (el.closest('[aria-hidden="true"], [inert]')) return false;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 1 || rect.height <= 1) return false;
  const style = window.getComputedStyle(el);
  if (
    style.display === "none" ||
    style.visibility === "hidden" ||
    Number(style.opacity) === 0
  ) {
    return false;
  }
  return true;
}

/** Returns the topmost interactive overlay container, or `document.body`. */
export function getActiveFocusScope(): HTMLElement {
  const popovers = document.querySelectorAll<HTMLElement>(
    '[role="listbox"], [role="menu"]',
  );
  for (let i = popovers.length - 1; i >= 0; i -= 1) {
    const el = popovers.item(i);
    if (el && isElementVisible(el)) return el;
  }
  const dialogs = document.querySelectorAll<HTMLElement>(
    'dialog[open], [role="dialog"][data-state="open"]',
  );
  for (let i = dialogs.length - 1; i >= 0; i -= 1) {
    const el = dialogs.item(i);
    if (el && isElementVisible(el)) return el;
  }
  return document.body;
}

/** True when any modal dialog, menu, or listbox overlay is currently open. */
export function hasOpenUiOverlay(): boolean {
  return getActiveFocusScope() !== document.body;
}

function collectFocusableInScope(scope: HTMLElement): HTMLElement[] {
  const nodes = scope.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR);
  const result: HTMLElement[] = [];
  for (const el of nodes) {
    if (!isElementVisible(el)) continue;
    result.push(el);
  }
  return result;
}

/**
 * Moves focus geometrically in `direction` inside the topmost active scope.
 * Returns `true` when focus moved (or when a focused slider was nudged).
 */
export function moveSpatialFocus(direction: SpatialDirection): boolean {
  if (typeof document === "undefined") return false;
  const scope = getActiveFocusScope();
  const active = document.activeElement as HTMLElement | null;

  // Horizontal directions adjust focused Radix sliders cleanly.
  if (
    active &&
    scope.contains(active) &&
    active.getAttribute("role") === "slider" &&
    (direction === "left" || direction === "right")
  ) {
    const key = direction === "right" ? "ArrowRight" : "ArrowLeft";
    active.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
    );
    return true;
  }

  const elements = collectFocusableInScope(scope);
  if (elements.length === 0) return false;

  if (!active || !scope.contains(active) || !elements.includes(active)) {
    const preferred =
      elements.find((el) => el.hasAttribute("data-autofocus")) ??
      elements.find((el) => el.getAttribute("aria-selected") === "true") ??
      elements.find((el) => el.getAttribute("aria-current") === "page") ??
      elements[0];
    if (!preferred) return false;
    focusWithGamepad(preferred);
    return true;
  }

  const originRect = active.getBoundingClientRect();
  const byId = new Map<string, HTMLElement>();
  const candidates: SpatialCandidate[] = [];
  for (let i = 0; i < elements.length; i += 1) {
    const el = elements[i];
    if (!el || el === active) continue;
    const id = String(i);
    byId.set(id, el);
    candidates.push({ id, rect: el.getBoundingClientRect() });
  }

  const winner = pickSpatialCandidate(originRect, candidates, direction);
  if (!winner) return false;
  const nextEl = byId.get(winner.id);
  if (!nextEl) return false;
  focusWithGamepad(nextEl);
  return true;
}

/** Activates the currently focused interactive element inside the active scope. */
export function activateFocusedElement(): boolean {
  if (typeof document === "undefined") return false;
  const scope = getActiveFocusScope();
  const active = document.activeElement as HTMLElement | null;
  if (!active || !scope.contains(active) || active === document.body) {
    const elements = collectFocusableInScope(scope);
    if (elements[0]) {
      focusWithGamepad(elements[0]);
      return true;
    }
    return false;
  }
  active.click();
  return true;
}

/**
 * Cycles tabs inside the active dialog (e.g. Settings `Game | Controls`), or
 * top-level app destinations when browsing outside a modal.
 */
export function cycleScopedTabs(delta: -1 | 1): boolean {
  if (typeof document === "undefined") return false;
  const scope = getActiveFocusScope();
  const tablists = scope.querySelectorAll<HTMLElement>('[role="tablist"]');
  for (const list of tablists) {
    if (!isElementVisible(list)) continue;
    const tabs = [
      ...list.querySelectorAll<HTMLElement>('[role="tab"]:not([disabled])'),
    ].filter(isElementVisible);
    if (tabs.length <= 1) continue;
    const curIdx = Math.max(
      0,
      tabs.findIndex((t) => t.getAttribute("aria-selected") === "true"),
    );
    const nextTab = tabs[(curIdx + delta + tabs.length) % tabs.length];
    if (!nextTab) continue;
    nextTab.click();
    focusWithGamepad(nextTab);
    return true;
  }

  if (scope === document.body) {
    const navLinks = [
      ...document.querySelectorAll<HTMLElement>(
        'nav[aria-label="Application"] a[href]',
      ),
    ].filter(isElementVisible);
    if (navLinks.length > 1) {
      const curIdx = Math.max(
        0,
        navLinks.findIndex((link) => link.getAttribute("aria-current") === "page"),
      );
      const nextLink =
        navLinks[(curIdx + delta + navLinks.length) % navLinks.length];
      if (nextLink) {
        nextLink.click();
        focusWithGamepad(nextLink);
        return true;
      }
    }
  }
  return false;
}

/** Cycles left-rail section links when browsing the main application shell. */
export function cycleRailSections(delta: -1 | 1): boolean {
  if (typeof document === "undefined" || hasOpenUiOverlay()) return false;
  const railLinks = [
    ...document.querySelectorAll<HTMLElement>('[data-frame="rail"] a[href]'),
  ].filter(isElementVisible);
  if (railLinks.length <= 1) return false;
  const curIdx = Math.max(
    0,
    railLinks.findIndex((link) => link.getAttribute("aria-current") === "page"),
  );
  const nextLink =
    railLinks[(curIdx + delta + railLinks.length) % railLinks.length];
  if (!nextLink) return false;
  nextLink.click();
  focusWithGamepad(nextLink);
  return true;
}

/** Dismisses the topmost open popover/menu/dialog via Escape. Returns true if one was open. */
export function dismissTopOverlay(): boolean {
  if (typeof document === "undefined") return false;
  const scope = getActiveFocusScope();
  if (scope === document.body) return false;
  const target =
    (document.activeElement instanceof HTMLElement &&
      scope.contains(document.activeElement) &&
      document.activeElement) ||
    scope;
  target.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Escape",
      code: "Escape",
      bubbles: true,
      cancelable: true,
    }),
  );
  return true;
}

/** Smoothly scrolls the active dialog or main workspace using Right Stick Y. */
export function scrollActiveContainer(deltaY: number): void {
  if (typeof document === "undefined" || Math.abs(deltaY) < 0.5) return;
  const scope = getActiveFocusScope();
  const active = document.activeElement as HTMLElement | null;

  let node: HTMLElement | null =
    active && scope.contains(active) ? active : scope;
  while (node && node !== document.documentElement) {
    const style = window.getComputedStyle(node);
    const canScroll =
      (style.overflowY === "auto" || style.overflowY === "scroll") &&
      node.scrollHeight > node.clientHeight + 4;
    if (canScroll) {
      node.scrollBy({ top: deltaY });
      return;
    }
    node = node.parentElement;
  }

  const main = document.querySelector<HTMLElement>("main");
  if (main && main.scrollHeight > main.clientHeight + 4) {
    main.scrollBy({ top: deltaY });
  }
}

/** Route menu shortcuts through the active focus scope on either input device. */
export function navigateMenu(action: NavigationActionId, goBack: () => void): boolean {
  switch (action) {
    case "confirm": return activateFocusedElement();
    case "back":
      if (!dismissTopOverlay() && !hasOpenUiOverlay()) goBack();
      return true;
    case "previous_tab": return cycleScopedTabs(-1);
    case "next_tab": return cycleScopedTabs(1);
    case "previous_section": return cycleRailSections(-1);
    case "next_section": return cycleRailSections(1);
    case "focus_search":
      if (hasOpenUiOverlay()) return false;
      return !window.dispatchEvent(new Event("spellwake:focus-builder-search", { cancelable: true }));
  }
}
