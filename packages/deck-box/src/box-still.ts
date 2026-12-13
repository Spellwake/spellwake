import { DEFAULT_CUBE_TRIM, type BoxAppearance } from "./box-appearance";
import {
  captureBoxSnapshot,
  getBoxSnapshot,
  setBoxSnapshot,
} from "./box-snapshot-cache";
import type { BoxView } from "./box-view";
import type { CubeTrimMode } from "./cube-art-palette";

const inFlight = new Map<string, Promise<string | null>>();
let renderQueue: Promise<unknown> = Promise.resolve();

function enqueueRender<T>(job: () => Promise<T>): Promise<T> {
  const next = renderQueue.then(job, job);
  renderQueue = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

export function deckBoxSnapshotKey(
  modelUrl: string,
  appearance: BoxAppearance,
  view?: BoxView,
): string {
  const appearanceKey = JSON.stringify(appearance);
  return `deck-waxed-v2|${modelUrl}|${view?.azimuth ?? ""}|${view?.elevation ?? ""}|${appearanceKey}`;
}

/** Bound the cached WebP while retaining high-density shelf detail. */
export const BOX_SNAPSHOT_WIDTH = 448;

export function cubeBoxSnapshotKey(
  assetBaseUrl: string,
  faceArt: string | null,
  trimMode: CubeTrimMode = DEFAULT_CUBE_TRIM,
): string {
  return `cube-waxed-v2|${assetBaseUrl}|${trimMode}|${faceArt ?? ""}`;
}

function createOffscreenHost(size: number): HTMLDivElement {
  const host = document.createElement("div");
  host.style.position = "fixed";
  host.style.left = "-9999px";
  host.style.top = "-9999px";
  host.style.width = `${size}px`;
  host.style.height = `${size}px`;
  host.style.pointerEvents = "none";
  host.style.visibility = "hidden";
  host.setAttribute("aria-hidden", "true");
  document.body.append(host);
  return host;
}

/**
 * Renders a resting-frame 3D deck box thumbnail using the shared WebGL studio
 * context and caches it in the same snapshot store used by `DeckBox`.
 */
export function renderDeckBoxStill(options: {
  modelUrl: string;
  artworkUrl: string;
  appearance: BoxAppearance;
  view?: BoxView;
  size?: number;
}): Promise<string | null> {
  if (typeof document === "undefined") return Promise.resolve(null);
  const key = deckBoxSnapshotKey(
    options.modelUrl,
    options.appearance,
    options.view,
  );
  return renderStill(key, options.size, async (host, signal, onDraw) => {
    const { mountBoxMotion } = await import("./box-motion");
    await mountBoxMotion(host, options.modelUrl, {
      artworkUrl: options.artworkUrl,
      collection: true,
      appearance: options.appearance,
      view: options.view,
      signal,
      onDraw,
    });
  });
}

/**
 * Renders a resting-frame 3D leather Cube case thumbnail using the shared WebGL
 * studio context and caches it in the same snapshot store used by `CubeBox`.
 */
export function renderCubeBoxStill(options: {
  assetBaseUrl: string;
  faceArt: string | null;
  trimMode?: CubeTrimMode;
  size?: number;
}): Promise<string | null> {
  if (typeof document === "undefined") return Promise.resolve(null);
  const trimMode = options.trimMode ?? DEFAULT_CUBE_TRIM;
  const key = cubeBoxSnapshotKey(options.assetBaseUrl, options.faceArt, trimMode);
  return renderStill(key, options.size, async (host, signal, onDraw) => {
    const { mountCubeBoxMotion } = await import("./cube-box-motion");
    await mountCubeBoxMotion(host, options.assetBaseUrl, {
      faceArt: options.faceArt,
      trimMode,
      signal,
      onDraw,
    });
  });
}

function renderStill(
  key: string,
  size: number | undefined,
  mount: (
    host: HTMLElement,
    signal: AbortSignal,
    onDraw: (cacheable: boolean) => void,
  ) => Promise<void>,
): Promise<string | null> {
  const cached = getBoxSnapshot(key);
  if (cached) return Promise.resolve(cached);

  const pending = inFlight.get(key);
  if (pending) return pending;

  const job = enqueueRender(async () => {
    const again = getBoxSnapshot(key);
    if (again) return again;

    const host = createOffscreenHost(size ?? BOX_SNAPSHOT_WIDTH);
    const controller = new AbortController();
    let timeout: number | undefined;
    try {
      // Wait for the actual settled draw, including selected artwork.
      // Abort the mount on timeout so a late request can't outlive its host.
      const cacheable = await new Promise<boolean | null>((resolve) => {
        timeout = window.setTimeout(() => resolve(null), 12000);
        void mount(host, controller.signal, resolve).catch(() => resolve(null));
      });
      // A visible shelf item may have populated the same key during a cold start.
      const liveFrame = getBoxSnapshot(key);
      if (liveFrame || cacheable === null) return liveFrame;
      const url = await captureBoxSnapshot(host, BOX_SNAPSHOT_WIDTH);
      if (url && cacheable) setBoxSnapshot(key, url);
      return url;
    } catch {
      return null;
    } finally {
      window.clearTimeout(timeout);
      controller.abort();
      host.remove();
    }
  }).finally(() => {
    inFlight.delete(key);
  });

  inFlight.set(key, job);
  return job;
}
