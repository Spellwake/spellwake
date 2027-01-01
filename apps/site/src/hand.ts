import {
  CardInteractionController,
  resolveCardCursor,
} from "@spellwake/game-scene/physical-card/card-input";
import type { CardDrag, ModelPose } from "./models";

const fan = document.querySelector<HTMLElement>("#fan")!;
const cards = Array.from(fan.querySelectorAll<HTMLButtonElement>(".card"));
const controller = new CardInteractionController();
let selected: HTMLButtonElement | null = null;
let draw: ((pose: ModelPose, drag: CardDrag | null) => void) | undefined;
let invalidate: () => void;

function cardVisualId(card: HTMLButtonElement, index: number): string {
  return card.dataset.face || `landing-card-${index}`;
}

function syncCardCursors() {
  const activeDrag = controller.getActiveDrag();
  for (const [index, card] of cards.entries()) {
    const id = cardVisualId(card, index);
    const held = Boolean(activeDrag?.held && activeDrag.visualId === id);
    card.dataset.cardCursor = resolveCardCursor({
      targetKind: "card",
      held,
    });
  }
}

// Fetch the binaries after opening setup. Match Three's request modes
// so the loaders consume the same responses. Portable builds embed the files.
function preloadAsset(href: string) {
  if (!href || href.startsWith("data:")) return;
  const link = document.createElement("link");
  link.rel = "preload";
  link.as = href.endsWith(".webp") ? "image" : "fetch";
  link.crossOrigin = "anonymous";
  link.fetchPriority = "low";
  link.href = href;
  document.head.append(link);
}

export function preloadModels(redraw: () => void) {
  invalidate = redraw;
  syncCardCursors();
  const lifetime = new AbortController();
  addEventListener("pagehide", (event) => {
    if (!event.persisted) lifetime.abort();
  });
  const portraits = Array.from(document.querySelectorAll<HTMLImageElement>("#ranks .portrait"));
  for (const image of portraits) preloadAsset(image.dataset.model!);
  if (navigator.onLine) {
    for (const url of fan.dataset.maps!.split(" ")) preloadAsset(url);
    for (const card of cards) {
      const image = card.querySelector("img")!;
      image.src = image.dataset.face!;
    }
    for (const image of portraits) image.src = image.dataset.crop!;
  }
  const module: Promise<typeof import("./models")> = import(fan.dataset.module!);
  void module
    .then(({ prepareModels }) => {
      draw = prepareModels(cards, portraits, lifetime.signal, redraw);
      redraw();
    })
    .catch((error) => console.warn("Could not prepare chapter models", error));
}

function inspect(card: HTMLButtonElement | null) {
  if (selected === card) return;
  selected?.setAttribute("aria-pressed", "false");
  selected = card;
  selected?.setAttribute("aria-pressed", "true");
  const idx = card ? cards.indexOf(card) : -1;
  controller.setInspectedCard(card && idx >= 0 ? cardVisualId(card, idx) : null);
  syncCardCursors();
  invalidate();
}

// Capture on press via shared CardInteractionController, leaving short clicks to inspect.
let press: (CardDrag & { pointerId: number; timer: number; visualId: string; lastMoveMs: number }) | null = null;

function promotePickup() {
  if (!press) return;
  const rect = press.button.getBoundingClientRect();
  const now = performance.now();
  const res = controller.handlePointerMove({
    pointerId: press.pointerId,
    clientX: press.x,
    clientY: press.y,
    dtSec: Math.max(0.001, (now - press.lastMoveMs) * 0.001),
    cardHalfWidthPx: Math.max(1, rect.width * 0.5),
    nowMs: now,
  });
  press.lastMoveMs = now;
  if (res?.promotedToDrag || controller.getActiveDrag()?.held) {
    press.button.toggleAttribute("data-held", true);
    inspect(null);
    syncCardCursors();
    invalidate();
  }
}

function release(event?: PointerEvent) {
  if (!press || (event && event.pointerId !== press.pointerId)) return;
  const { button, pointerId, timer } = press;
  press = null;
  clearTimeout(timer);
  controller.endPointer(pointerId, event?.type !== "pointerup");
  button.removeAttribute("data-held");
  if (button.hasPointerCapture(pointerId)) button.releasePointerCapture(pointerId);
  syncCardCursors();
  invalidate();
}

for (const [index, card] of cards.entries()) {
  const visualId = cardVisualId(card, index);
  card.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary || event.button !== 0 || press) return;
    const { clientX: x, clientY: y, pointerId, pointerType } = event;
    const now = performance.now();
    card.setPointerCapture(pointerId);
    controller.beginPointerDown({
      targetKind: "card",
      visualId,
      pointerId,
      pointerType,
      clientX: x,
      clientY: y,
      nowMs: now,
      thresholdPx: pointerType === "touch" ? 8 : 5,
      holdDelayMs: 180,
    });
    press = {
      button: card,
      pointerId,
      visualId,
      startX: x,
      startY: y,
      x,
      y,
      lastMoveMs: now,
      timer: window.setTimeout(promotePickup, 180),
    };
  });
  card.addEventListener("pointermove", (event) => {
    if (!press || press.pointerId !== event.pointerId) return;
    press.x = event.clientX;
    press.y = event.clientY;
    const now = performance.now();
    const rect = card.getBoundingClientRect();
    const res = controller.handlePointerMove({
      pointerId: event.pointerId,
      clientX: press.x,
      clientY: press.y,
      dtSec: Math.max(0.001, (now - press.lastMoveMs) * 0.001),
      cardHalfWidthPx: Math.max(1, rect.width * 0.5),
      nowMs: now,
    });
    press.lastMoveMs = now;
    if (res?.promotedToDrag) {
      card.toggleAttribute("data-held", true);
      inspect(null);
      syncCardCursors();
    }
    if (res?.held) invalidate();
  });
  card.addEventListener("pointerup", release);
  card.addEventListener("pointercancel", release);
  card.addEventListener("lostpointercapture", release);
  card.addEventListener("click", (event) => {
    // A pointerup following a drag can still dispatch a click. Keyboard clicks have detail 0.
    if (!controller.shouldAcceptCardClick(visualId, event.detail === 0)) {
      return;
    }
    inspect(selected === card ? null : card);
  });
  card.addEventListener("focus", () => invalidate());
  card.addEventListener("blur", () => invalidate());
}
addEventListener("pointerdown", (event) => {
  if (selected && !fan.contains(event.target as Node)) inspect(null);
});
addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    release();
    inspect(null);
  }
});
addEventListener("blur", () => release());
addEventListener("resize", () => release());
document.addEventListener("visibilitychange", () => {
  if (document.hidden) release();
});

export function renderModels(pose: ModelPose | null) {
  if (!pose?.open) {
    release();
    inspect(null);
  }
  if (pose) draw?.(pose, controller.getActiveDrag()?.held && press ? press : null);
}
