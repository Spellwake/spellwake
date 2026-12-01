import { useEffect, useRef, useState, type ReactElement } from "react";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import { Paintbrush } from "@spellwake/ui/icons";
import type { BackdropArt } from "../../lib/backdrop-art";
import * as s from "./backdrop.css";

/** Scrim used when there is no artwork, or its brightness cannot be read. */
const DEFAULT_SCRIM = 0;
const UNREADABLE_SCRIM = 0.6;
/** Brightest the artwork may read behind the controls, as relative luminance. */
const TARGET_LUMINANCE = 0.1;
const MINIMUM_SCRIM = 0.2;
const MAXIMUM_SCRIM = 0.88;
const CROSSFADE_MS = 700;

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
};

/**
 * The surroundings behind every screen. It accepts any artwork: the image
 * decodes before revealing, crops around its focal point with a slow drift,
 * crossfades seamlessly when swapped, pauses in hidden tabs, and applies a
 * scrim sized to its brightness so controls stay legible.
 */
export function Backdrop({ art }: { art: BackdropArt | null }): ReactElement {
  const [ready, setReady] = useState<ReadyBackdrop | null>(null);
  const [previous, setPrevious] = useState<BackdropArt | null>(null);
  const [isPaused, setIsPaused] = useState(
    () =>
      typeof document !== "undefined" && document.visibilityState !== "visible",
  );
  const latestUrl = useRef<string | null>(art?.url ?? null);
  latestUrl.current = art?.url ?? null;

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
      setPrevious(ready.art);
    }
  }, [art, ready]);

  const isReady = art !== null && ready?.art.url === art.url;

  // Release the outgoing layer once the incoming crossfade settles.
  useEffect(() => {
    if (!previous || !isReady) return;
    const timer = window.setTimeout(() => setPrevious(null), CROSSFADE_MS);
    return () => window.clearTimeout(timer);
  }, [previous, isReady]);

  const activeScrim = isReady
    ? ready.scrim
    : previous && ready
      ? ready.scrim
      : DEFAULT_SCRIM;
  const creditArtist = isReady ? art.artist : (previous?.artist ?? null);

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
        <img
          key={`prev:${previous.url}`}
          className={s.previousArt}
          style={{
            objectPosition: `${previous.focus.x * 100}% ${previous.focus.y * 100}%`,
          }}
          src={previous.url}
          alt=""
          crossOrigin="anonymous"
          draggable={false}
        />
      )}
      {art && (
        <img
          key={art.url}
          className={s.art}
          src={art.url}
          alt=""
          crossOrigin="anonymous"
          draggable={false}
          data-ready={isReady}
          onLoad={(event) => {
            const image = event.currentTarget;
            const targetArt = art;
            const finish = (): void => {
              if (latestUrl.current !== targetArt.url) return;
              setReady({
                art: targetArt,
                scrim: scrimFor(image),
              });
            };
            if (typeof image.decode === "function") {
              void image.decode().then(finish, finish);
            } else {
              finish();
            }
          }}
          onError={() => console.error("Backdrop artwork failed to load.")}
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
