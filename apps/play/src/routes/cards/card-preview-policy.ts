import { useSyncExternalStore } from "react";
import {
  inspectionLayout,
  resolveBackFaceUrl,
} from "../../cosmetics/card-foils";

/**
 * Canonical Scryfall `content_warning: true` cards, blurred across every menu
 * surface (tiles, thumbnails, previews, and fullscreen zoom) until the viewer
 * explicitly chooses Show.
 */
const CONTENT_WARNING_CARDS = new Set<string>([
  "invoke prejudice",
  "cleanse",
  "stone-throwing devils",
  "pradesh gypsies",
  "jihad",
  "imprison",
  "crusade",
]);

const revealedContentWarningCards = new Set<string>();
const contentWarningListeners = new Set<() => void>();
let contentWarningVersion = 0;

function normalizeCardName(name: string): string {
  return name.trim().toLowerCase();
}

function cardNameKeys(name: string): string[] {
  const normalized = normalizeCardName(name);
  if (!normalized) return [];
  if (!normalized.includes(" // ")) return [normalized];
  const faces = normalized
    .split(" // ")
    .map((face) => face.trim())
    .filter(Boolean);
  return [normalized, ...faces];
}

function subscribeContentWarning(listener: () => void): () => void {
  contentWarningListeners.add(listener);
  return () => {
    contentWarningListeners.delete(listener);
  };
}

function getContentWarningSnapshot(): number {
  return contentWarningVersion;
}

/** Single shared content-warning eligibility check for any card name or explicit flag. */
export function isContentWarningCard(
  name: string,
  explicitWarning?: boolean | null | undefined,
): boolean {
  if (explicitWarning) return true;
  return cardNameKeys(name).some((key) => CONTENT_WARNING_CARDS.has(key));
}

/** Whether the viewer has explicitly revealed a content-warning card in this session. */
export function isContentWarningRevealed(name: string): boolean {
  return cardNameKeys(name).some((key) => revealedContentWarningCards.has(key));
}

/** Single source of truth for whether a card's artwork must be blurred right now. */
export function shouldBlurContentWarningCard(
  name: string,
  explicitWarning?: boolean | null | undefined,
): boolean {
  return (
    isContentWarningCard(name, explicitWarning) &&
    !isContentWarningRevealed(name)
  );
}

/** Reveal a content-warning card across every mounted menu surface simultaneously. */
export function revealContentWarningCard(name: string): void {
  const keys = cardNameKeys(name);
  if (keys.length === 0) return;
  let changed = false;
  for (const key of keys) {
    if (!revealedContentWarningCards.has(key)) {
      revealedContentWarningCards.add(key);
      changed = true;
    }
  }
  if (!changed) return;
  contentWarningVersion += 1;
  for (const listener of contentWarningListeners) listener();
}

/** Reset session reveal state (for deterministic unit tests). */
export function resetContentWarningRevealsForTests(): void {
  if (revealedContentWarningCards.size === 0) return;
  revealedContentWarningCards.clear();
  contentWarningVersion += 1;
  for (const listener of contentWarningListeners) listener();
}

/** Subscribe a parent component to content-warning reveal updates for list rendering. */
export function useContentWarningRevision(): number {
  return useSyncExternalStore(
    subscribeContentWarning,
    getContentWarningSnapshot,
    getContentWarningSnapshot,
  );
}

/** Reactive hook subscribing to the single shared content-warning policy. */
export function useContentWarningBlurred(
  name: string,
  explicitWarning?: boolean | null | undefined,
): boolean {
  useContentWarningRevision();
  return shouldBlurContentWarningCard(name, explicitWarning);
}

export interface CardFlipPreviewInput {
  url?: string | null | undefined;
  backUrl?: string | null | undefined;
  layout?: string | null | undefined;
  rulesText?: string | null | undefined;
  name?: string | null | undefined;
  externalPrintingRef?: string | null | undefined;
}

export interface CardFlipPreviewResolution {
  readonly layout: string | undefined;
  readonly backUrl: string | null;
  readonly canFlip: boolean;
}

/**
 * Single source of truth for double-faced card layout resolution and flip
 * availability across Collection, CardInspector, CardPreviewStage,
 * CardZoomOverlay, and Builders.
 */
export function resolveCardFlipPreview(
  input: CardFlipPreviewInput,
): CardFlipPreviewResolution {
  const layout = inspectionLayout(
    input.layout,
    input.rulesText,
    input.name ?? undefined,
  );
  const frontUrl = input.url?.trim() || null;
  const explicitBack = input.backUrl?.trim() || null;
  const resolvedBack =
    explicitBack ??
    resolveBackFaceUrl({
      externalPrintingRef: input.externalPrintingRef,
      layout,
      imageUrl: frontUrl,
    });
  const normalizedBack = resolvedBack?.trim() || null;
  const canFlip = Boolean(normalizedBack && normalizedBack !== frontUrl);
  return {
    layout,
    backUrl: canFlip ? normalizedBack : null,
    canFlip,
  };
}

/** Shared boolean flip availability check backed by `resolveCardFlipPreview`. */
export function canFlipCardPreview(input: CardFlipPreviewInput): boolean {
  return resolveCardFlipPreview(input).canFlip;
}

/**
 * Deterministically hide an originating card element while it is promoted into
 * `CardZoomOverlay`, preserving its layout box so `getBoundingClientRect()`
 * stays exact for the return flight and restoring its original inline styles
 * cleanly when inspection ends or unmounts.
 */
export function hidePromotedSourceElement(element: HTMLElement): () => void {
  const previousOpacity = element.style.opacity;
  const previousPointerEvents = element.style.pointerEvents;
  const hadLiftedAttr = element.hasAttribute("data-card-lifted");
  const previousLiftedAttr = element.getAttribute("data-card-lifted");
  element.setAttribute("data-card-lifted", "true");
  element.style.opacity = "0";
  element.style.pointerEvents = "none";
  let restored = false;
  return () => {
    if (restored) return;
    restored = true;
    element.style.opacity = previousOpacity;
    element.style.pointerEvents = previousPointerEvents;
    if (hadLiftedAttr && previousLiftedAttr !== null) {
      element.setAttribute("data-card-lifted", previousLiftedAttr);
    } else {
      element.removeAttribute("data-card-lifted");
    }
  };
}
