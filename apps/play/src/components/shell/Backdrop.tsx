import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import { Paintbrush } from "@spellwake/ui/icons";
import type { BackdropArt } from "../../lib/backdrop-art";
import type { BackdropJob } from "../../lib/backdrop-worker";
import { computeTargetDimensions } from "../../lib/upscale-backdrop";
import * as s from "./backdrop.css";

/** Scrim used when there is no artwork, or its brightness cannot be read. */
const DEFAULT_SCRIM = 0;
const UNREADABLE_SCRIM = 0.6;
/** Brightest the artwork may read behind the controls, as relative luminance. */
const TARGET_LUMINANCE = 0.1;
const MINIMUM_SCRIM = 0.2;
const MAXIMUM_SCRIM = 0.88;
const CROSSFADE_MS = 700;

/** Keep WebGL startup, shader linking and the upscale passes off the input thread. */
async function prepareArtwork(
  image: HTMLImageElement,
  signal: AbortSignal,
): Promise<HTMLCanvasElement | null> {
  const target = computeTargetDimensions(image.naturalWidth, image.naturalHeight);
  if (!target || typeof OffscreenCanvas === "undefined" || typeof Worker === "undefined") {
    return null;
  }
  let worker: Worker | undefined;
  let source: ImageBitmap | undefined;
  try {
    source = await createImageBitmap(image, { imageOrientation: "flipY" });
    if (signal.aborted) return null;
    const job: BackdropJob = { image: source, target };
    const task = new Worker(new URL("../../lib/backdrop-worker.ts", import.meta.url), {
      type: "module",
    });
    worker = task;
    const bitmap = await new Promise<ImageBitmap | null>((resolve, reject) => {
      task.onmessage = ({ data }: MessageEvent<ImageBitmap | null>) => resolve(data);
      task.onerror = reject;
      task.onmessageerror = reject;
      signal.onabort = () => resolve(null);
      task.postMessage(job, [job.image]);
    });
    if (!bitmap) return null;
    try {
      const canvas = document.createElement("canvas");
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const context = canvas.getContext("2d", { alpha: false });
      if (!context) return null;
      // Bake the soft 4px focus blur once on decode instead of running a live CSS
      // filter pass every frame while the backdrop slowly drifts underneath glass.
      const bleed = 12;
      context.filter = "blur(4px)";
      const hasBakedBlur = context.filter === "blur(4px)";
      if (hasBakedBlur) {
        context.drawImage(
          bitmap,
          -bleed,
          -bleed,
          bitmap.width + bleed * 2,
          bitmap.height + bleed * 2,
        );
        context.filter = "none";
        canvas.dataset.bakedBlur = "true";
      } else {
        context.drawImage(bitmap, 0, 0);
      }
      return canvas;
    } finally {
      bitmap.close();
    }
  } catch (error: unknown) {
    console.error("Unable to upscale backdrop.", error);
    return null;
  } finally {
    signal.onabort = null;
    source?.close();
    worker?.terminate();
  }
}

/**
 * Scrim strength for an artwork: dark paintings keep their colour, bright ones
 * are pulled down until light text and glass controls read clearly.
 */
export function scrimFor(image: HTMLImageElement): number {
  const sample = document.createElement("canvas");
  sample.width = 24;
  sample.height = 24;
  const context = sample.getContext("2d", { willReadFrequently: true });
  if (!context) return UNREADABLE_SCRIM;
  try {
    context.drawImage(image, 0, 0, sample.width, sample.height);
    const { data } = context.getImageData(0, 0, sample.width, sample.height);
    const linear = (channel: number): number => {
      const value = channel / 255;
      return value <= 0.04045
        ? value / 12.92
        : ((value + 0.055) / 1.055) ** 2.4;
    };
    let total = 0;
    for (let index = 0; index < data.length; index += 4) {
      total +=
        0.2126 * linear(data[index] ?? 0) +
        0.7152 * linear(data[index + 1] ?? 0) +
        0.0722 * linear(data[index + 2] ?? 0);
    }
    const luminance = total / (data.length / 4);
    if (luminance <= TARGET_LUMINANCE) return MINIMUM_SCRIM;
    return Math.min(
      MAXIMUM_SCRIM,
      Math.max(MINIMUM_SCRIM, 1 - TARGET_LUMINANCE / luminance),
    );
  } catch (error: unknown) {
    console.error("Backdrop artwork brightness could not be read.", error);
    return UNREADABLE_SCRIM;
  }
}

type ReadyBackdrop = {
  art: BackdropArt;
  scrim: number;
  canvas: HTMLCanvasElement | null;
};

type BackdropSurfaceProps = {
  layer: ReadyBackdrop;
  className: string;
  style?: CSSProperties;
  isReady?: boolean;
};

function BackdropSurface({
  layer,
  className,
  style,
  isReady,
}: BackdropSurfaceProps): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useLayoutEffect(() => {
    const source = layer.canvas;
    const target = canvasRef.current;
    if (!source || !target) return;
    target.width = source.width;
    target.height = source.height;
    const ctx = target.getContext("2d", { alpha: false });
    if (ctx) {
      ctx.drawImage(source, 0, 0);
    }
  }, [layer.canvas]);

  if (layer.canvas) {
    return (
      <canvas
        ref={canvasRef}
        className={className}
        style={style}
        data-ready={isReady}
        data-baked-blur={layer.canvas.dataset.bakedBlur === "true" || undefined}
      />
    );
  }

  return (
    <img
      className={className}
      style={style}
      src={layer.art.url}
      alt=""
      crossOrigin="anonymous"
      draggable={false}
      data-ready={isReady}
    />
  );
}

/**
 * The surroundings behind every screen. It accepts any artwork: the image
 * decodes and upscales through WebGL2 FSR 1.0 onto a direct 2D canvas before
 * revealing, crops around its focal point with a slow drift, crossfades
 * seamlessly when swapped, pauses in hidden tabs, and applies a scrim sized
 * to its brightness so controls stay legible.
 */
export function Backdrop({ art, still = false }: { art: BackdropArt | null; still?: boolean }): ReactElement {
  const [ready, setReady] = useState<ReadyBackdrop | null>(null);
  const [previous, setPrevious] = useState<ReadyBackdrop | null>(null);
  const [isPaused, setIsPaused] = useState(
    () =>
      typeof document !== "undefined" && document.visibilityState !== "visible",
  );

  useEffect(() => {
    const onVisibility = (): void => {
      setIsPaused(document.visibilityState !== "visible");
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  // Preserve the outgoing artwork underneath while a replacement loads.
  useEffect(() => {
    if (ready && art && ready.art.url !== art.url) {
      setPrevious(ready);
    }
  }, [art, ready]);

  // Decode, measure scrim, and upscale incoming artwork before revealing it.
  useEffect(() => {
    if (!art) return;
    const controller = new AbortController();
    const loader = new Image();
    loader.crossOrigin = "anonymous";

    const finalize = async (): Promise<void> => {
      if (typeof loader.decode === "function") {
        await loader.decode().catch(() => undefined);
      }
      if (controller.signal.aborted) return;
      const scrim = scrimFor(loader);
      // Avoid competing with the room renderer for GPU resources during load.
      const canvas = still ? null : await prepareArtwork(loader, controller.signal);
      if (controller.signal.aborted) return;
      setReady({ art, scrim, canvas });
    };

    loader.onload = () => {
      void finalize();
    };
    loader.onerror = () => {
      if (!controller.signal.aborted) {
        console.error("Backdrop artwork failed to load.");
      }
    };
    loader.src = art.url;

    // If the image was already decoded in the browser cache, finalize immediately.
    if (loader.complete && loader.naturalWidth > 0) {
      loader.onload = null;
      void finalize();
    }

    return () => {
      controller.abort();
      loader.onload = null;
      loader.onerror = null;
    };
  }, [art, still]);

  const isReady = art !== null && ready?.art.url === art.url;

  // Release the outgoing layer once the incoming crossfade settles.
  useEffect(() => {
    if (!previous || !isReady) return;
    const outgoing = previous;
    const timer = window.setTimeout(() => {
      setPrevious((current) => (current === outgoing ? null : current));
    }, CROSSFADE_MS);
    return () => window.clearTimeout(timer);
  }, [previous, isReady]);

  const activeScrim = isReady
    ? ready.scrim
    : previous
      ? previous.scrim
      : DEFAULT_SCRIM;
  const creditArtist = isReady ? art.artist : (previous?.art.artist ?? null);

  return (
    <div
      className={s.root}
      aria-hidden="true"
      data-paused={isPaused}
      style={assignInlineVars({
        [s.scrim]: String(activeScrim),
        [s.focusX]: `${(art?.focus.x ?? 0.5) * 100}%`,
        [s.focusY]: `${(art?.focus.y ?? 0.5) * 100}%`,
      })}
    >
      {previous && (
        <BackdropSurface
          key={`prev:${previous.art.url}`}
          layer={previous}
          className={s.previousArt}
          style={{
            objectPosition: `${previous.art.focus.x * 100}% ${previous.art.focus.y * 100}%`,
          }}
        />
      )}
      {isReady && ready && (
        <BackdropSurface
          key={ready.art.url}
          layer={ready}
          className={still ? s.previousArt : s.art}
          style={still ? { objectPosition: `${ready.art.focus.x * 100}% ${ready.art.focus.y * 100}%` } : {}}
          isReady
        />
      )}
      <div className={s.veil} />
      {creditArtist && (
        <div className={s.credit} data-ready={isReady || previous !== null}>
          <Paintbrush className={s.creditIcon} strokeWidth={1.75} />
          <span>{creditArtist}</span>
        </div>
      )}
    </div>
  );
}
