import { createVar, keyframes, style } from "@vanilla-extract/css";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { shellTokens } from "./shell.css";

/** How strongly the scrim covers the artwork, from 0 to 1. Set from the artwork's brightness. */
export const scrim = createVar();
/** The artwork's focal point, as CSS percentages. */
export const focusX = createVar();
export const focusY = createVar();

/**
 * The plain ground. It carries the frame on its own until artwork is supplied,
 * and shows through while artwork loads. It stays still: the glass surfaces
 * above re-blur whatever moves beneath them, so nothing here repaints per frame.
 */
export const root = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  overflow: "hidden",
  pointerEvents: "none",
  backgroundColor: shellTokens.ground,
  backgroundImage:
    "radial-gradient(ellipse 60% 55% at 78% 18%,#27345c59,transparent 70%),radial-gradient(ellipse 55% 50% at 16% 82%,#5a3a1c40,transparent 72%),linear-gradient(160deg,#0a111b,#070c13 55%,#0b0f18)",
});
const ART_BLUR = "blur(4px)";

const reveal = keyframes({
  from: { opacity: 0, filter: "blur(6px)" },
  to: { opacity: 1, filter: "blur(0px)" },
});
const artReveal = keyframes({
  from: { opacity: 0, filter: "blur(10px)" },
  to: { opacity: 1, filter: ART_BLUR },
});
const bakedArtReveal = keyframes({
  from: { opacity: 0 },
  to: { opacity: 1 },
});
/**
 * Gentle Ken Burns drift: stays zoomed in slightly (>= 1.06) so the edges
 * never pull into view while the painting slowly wanders and breathes.
 */
const drift = keyframes({
  "0%": { transform: "scale(1.06) translate3d(0%, 0%, 0)" },
  "33%": { transform: "scale(1.105) translate3d(-1.6%, -1%, 0)" },
  "66%": { transform: "scale(1.085) translate3d(1.4%, -0.6%, 0)" },
  "100%": { transform: "scale(1.06) translate3d(0%, 0%, 0)" },
});
export const artDrift = `${drift} 42s ease-in-out infinite`;
/**
 * Artwork fills the frame around its focal point, comes softly into focus on
 * load, and slowly drifts when motion is allowed.
 */
export const art = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: `${focusX} ${focusY}`,
  filter: ART_BLUR,
  opacity: 0,
  userSelect: "none",
  willChange: "transform",
  selectors: {
    "&[data-baked-blur=true]": { filter: "none" },
    "&[data-ready=true]": { opacity: 1 },
    [`${root}[data-paused="true"] &`]: { animationPlayState: "paused" },
  },
  "@media": {
    // Forced colours drop the scrim, so artwork would sit at full brightness behind text.
    "(forced-colors: active)": { display: "none" },
    [standardMotion]: {
      selectors: {
        "&[data-ready=true]": {
          animation: `${artReveal} 0.55s ${cssEase(m.ease.arrive)} both, ${artDrift}`,
        },
        "&[data-ready=true][data-baked-blur=true]": {
          animation: `${bakedArtReveal} 0.55s ${cssEase(m.ease.arrive)} both, ${artDrift}`,
        },
        [`${root}[data-paused="true"] &`]: { animationPlayState: "paused" },
      },
    },
  },
});

/**
 * Previous artwork held underneath while a new painting decodes and fades in,
 * preventing any flash back to the dark ground during art transitions.
 */
export const previousArt = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "cover",
  filter: ART_BLUR,
  transform: "scale(1.06)",
  opacity: 1,
  userSelect: "none",
  selectors: {
    "&[data-baked-blur=true]": { filter: "none" },
  },
  "@media": {
    "(forced-colors: active)": { display: "none" },
  },
});

/**
 * Keeps controls legible over any artwork. The flat layer darkens bright art
 * toward the ground colour; the gradients add the header shade and a vignette.
 * Applied immediately without a background transition so artwork never flashes
 * bright before settling into its darkened state.
 */
export const veil = style({
  position: "absolute",
  inset: 0,
  background: `linear-gradient(180deg,#05090fbf 0%,#05090f38 26%,#05090f1f 62%,#05090f8c 100%),radial-gradient(ellipse 80% 70% at 50% 46%,transparent 40%,#04070c99 100%),color-mix(in srgb,${shellTokens.ground} calc(${scrim} * 100%),transparent)`,
});

export const credit = style({
  position: "absolute",
  right: "calc(16PX + env(safe-area-inset-right, 0px))",
  bottom: "calc(8PX + env(safe-area-inset-bottom, 0px))",
  display: "inline-flex",
  alignItems: "center",
  gap: "5PX",
  fontFamily: shellTokens.sans,
  fontSize: "10.5PX",
  fontWeight: 500,
  lineHeight: 1,
  color: "rgba(238, 231, 219, 0.56)",
  textShadow: "0 1px 5px rgba(0, 0, 0, 0.85)",
  userSelect: "none",
  opacity: 0,
  selectors: { "&[data-ready=true]": { opacity: 1 } },
  "@media": {
    "(forced-colors: active)": { display: "none" },
    [standardMotion]: {
      selectors: {
        "&[data-ready=true]": {
          animation: `${reveal} 0.45s ${cssEase(m.ease.arrive)} both`,
        },
      },
    },
  },
});

export const creditIcon = style({
  width: "10.5PX",
  height: "10.5PX",
  flexShrink: 0,
  opacity: 0.78,
});
