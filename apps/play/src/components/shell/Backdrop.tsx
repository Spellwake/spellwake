import { useState, type ReactElement } from "react";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import { Paintbrush } from "lucide-react";
import type { BackdropArt } from "../../lib/backdrop-art";
import * as s from "./backdrop.css";

/** Scrim used when there is no artwork, or its brightness cannot be read. */
const DEFAULT_SCRIM = 0;
const UNREADABLE_SCRIM = 0.6;
/** Brightest the artwork may read behind the controls, as relative luminance. */
const TARGET_LUMINANCE = 0.1;
const MINIMUM_SCRIM = 0.2;
const MAXIMUM_SCRIM = 0.88;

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

/**
 * The surroundings behind every screen. It accepts any artwork: the image is
 * cropped around its own focal point, and a scrim sized to its brightness keeps
 * controls legible. Screens own all primary motion.
 */
export function Backdrop({ art }: { art: BackdropArt | null }): ReactElement {
  const [ready, setReady] = useState<{ url: string; scrim: number } | null>(
    null,
  );
  const isReady = art !== null && ready?.url === art.url;
  return (
    <div
      className={s.root}
      aria-hidden="true"
      style={assignInlineVars({
        [s.scrim]: String(isReady ? ready.scrim : DEFAULT_SCRIM),
        [s.focusX]: `${(art?.focus.x ?? 0.5) * 100}%`,
        [s.focusY]: `${(art?.focus.y ?? 0.5) * 100}%`,
      })}
    >
      {art && (
        <img
          key={art.url}
          className={s.art}
          src={art.url}
          alt=""
          crossOrigin="anonymous"
          draggable={false}
          data-ready={isReady}
          onLoad={(event) =>
            setReady({ url: art.url, scrim: scrimFor(event.currentTarget) })
          }
          onError={() => console.error("Backdrop artwork failed to load.")}
        />
      )}
      <div className={s.veil} />
      {art?.artist && (
        <div className={s.credit} data-ready={isReady}>
          <Paintbrush className={s.creditIcon} strokeWidth={1.75} />
          <span>{art.artist}</span>
        </div>
      )}
    </div>
  );
}
