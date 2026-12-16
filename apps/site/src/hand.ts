import type { CardDrag, ModelPose } from "./models";

const fan = document.querySelector<HTMLElement>("#fan")!;
const cards = Array.from(fan.querySelectorAll<HTMLButtonElement>(".card"));
let selected: HTMLButtonElement | null = null;
let draw: ((pose: ModelPose, drag: CardDrag | null) => void) | undefined;
let invalidate: () => void;

// Fetch the binaries while the opening compiles. Match Three's request modes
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
  invalidate();
}
// Capture on press, but leave a short, stationary click to the inspector.
let press: (CardDrag & { pointerId: number; timer: number; held: boolean }) | null = null;
let suppressClick: HTMLButtonElement | null = null;

function pickup() {
  if (!press || press.held) return;
  press.held = true;
  press.button.toggleAttribute("data-held", true);
  inspect(null);
  invalidate();
}

function release(event?: PointerEvent) {
  if (!press || (event && event.pointerId !== press.pointerId)) return;
  const { button, pointerId, timer, held } = press;
  press = null;
  clearTimeout(timer);
  if (held || event?.type !== "pointerup") suppressClick = button;
  button.removeAttribute("data-held");
  if (button.hasPointerCapture(pointerId)) button.releasePointerCapture(pointerId);
  invalidate();
}

for (const card of cards) {
  card.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary || event.button !== 0 || press) return;
    suppressClick = null;
    const { clientX: x, clientY: y, pointerId } = event;
    card.setPointerCapture(pointerId);
    press = {
      button: card,
      pointerId,
      startX: x,
      startY: y,
      x,
      y,
      timer: window.setTimeout(pickup, 180),
      held: false,
    };
  });
  card.addEventListener("pointermove", (event) => {
    if (!press || press.pointerId !== event.pointerId) return;
    press.x = event.clientX;
    press.y = event.clientY;
    const threshold = event.pointerType === "touch" ? 8 : 5;
    if (!press.held && Math.hypot(press.x - press.startX, press.y - press.startY) >= threshold) pickup();
    if (press.held) invalidate();
  });
  card.addEventListener("pointerup", release);
  card.addEventListener("pointercancel", release);
  card.addEventListener("lostpointercapture", release);
  card.addEventListener("click", (event) => {
    // A pointerup following a drag can still dispatch a click. Keyboard clicks have detail 0.
    if (event.detail && suppressClick === card) {
      suppressClick = null;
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
  if (pose) draw?.(pose, press?.held ? press : null);
}
