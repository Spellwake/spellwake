import { createVar, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../lib/motion";

/** The seal's outer square diameter. The host sets it, so one portrait serves every size. */
export const size = createVar();

export const portrait = style({
  position: "relative",
  isolation: "isolate",
  flex: "none",
  display: "block",
  width: size,
  height: size,
  selectors: {
    '&[data-mode="2d"]': {
      filter: "drop-shadow(0 3px 10px rgba(0, 0, 0, 0.55))",
    },
  },
});

/**
 * Circular portrait aperture calibrated to the 512px baked 2D WebP seals
 * (inner aperture ~58-60% centered at `[50%, 50%]`). Sized to `61.5%` so the
 * circular art tucks cleanly behind the opaque inner metal lip with zero dark
 * hairline gap and never leaks past the outer rim. Compact HUD sizes (<52px)
 * scale the seal to `118%` and the aperture proportionally to `72%`.
 */
export const clip = style({
  position: "absolute",
  inset: 0,
  margin: "auto",
  width: "61.5%",
  height: "61.5%",
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
  borderRadius: "50%",
  clipPath: "circle(50% at 50% 50%)",
  background: "radial-gradient(circle at 50% 35%,#2a2f38,#11161d 70%)",
  color: t.ink.ivory,
  selectors: {
    '&[data-compact="true"]': {
      width: "72%",
      height: "72%",
    },
  },
});

/** The stand-in figure shown where no picture is chosen. */
export const blank = style({ width: "62%", height: "62%" });

/**
 * Artwork placed by its crop: the element's own size sets the zoom, and its
 * translation, a fraction of that size, puts the chosen point at the centre.
 */
export const art = style({
  position: "absolute",
  left: "50%",
  top: "50%",
  maxWidth: "none",
  maxHeight: "none",
  userSelect: "none",
  pointerEvents: "none",
  opacity: 0,
  selectors: { '&[data-art-ready="true"]': { opacity: 1 } },
  "@media": {
    [standardMotion]: {
      transition: `opacity ${m.duration.settle}s ${cssEase(m.ease.arrive)}`,
    },
  },
});

/** Baked 512px transparent 2D WebP portrait seal overlaying the circular avatar aperture. */
export const sealFrame = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  objectFit: "contain",
  userSelect: "none",
  pointerEvents: "none",
  zIndex: 1,
  selectors: {
    '&[data-compact="true"]': {
      inset: "-9%",
      width: "118%",
      height: "118%",
    },
  },
});

/** Interactive 3D WebGL stage filling the hero portrait slot. */
export const stage3D = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeItems: "center",
});
