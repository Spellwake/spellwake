import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const arrive = cssEase(m.ease.arrive);

/**
 * Full-viewport backdrop for the shared FLIP card zoom inspection overlay
 * (used by both PackOpening and CardPreviewStage).
 */
export const overlay = style({
  position: "fixed",
  inset: 0,
  zIndex: 1200,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.md,
  padding: "24px",
  background: t.glass.panel,
  selectors: {
    "&[data-stacked]": {
      justifyContent: "safe center",
      overflowY: "auto",
      overscrollBehavior: "contain",
      padding: "max(12PX, env(safe-area-inset-top)) 12PX max(12PX, env(safe-area-inset-bottom))",
    },
  },
});

/** Animated card container that flies from the source slot rect to center. */
export const cardStage = style({
  selectors: { [`${overlay}[data-stacked] &`]: { flexShrink: 0 } },
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  transition:
    "width 360ms cubic-bezier(0.22, 1, 0.36, 1), margin-block 360ms cubic-bezier(0.22, 1, 0.36, 1)",
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      transition: "none",
    },
  },
});

/** Printed-proportion card frame inside the zoomed overlay; handles Z-rotation cleanly. */
export const cardFrame = style({
  position: "relative",
  width: "100%",
  aspectRatio: "488 / 680",
  flexShrink: 0,
  transition: "transform 360ms cubic-bezier(0.22, 1, 0.36, 1)",
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      transition: "none",
    },
  },
  selectors: {
    '&[data-rotation="90"]': {
      transform: "rotate(90deg)",
    },
    '&[data-rotation="180"]': {
      transform: "rotate(180deg)",
    },
    '&[data-rotation="270"]': {
      transform: "rotate(-90deg)",
    },
  },
});

/** Inner Y-axis 3D flip container decoupled from outer Z-rotation so Battles flip and rotate simultaneously. */
export const cardFlipper = style({
  position: "relative",
  width: "100%",
  height: "100%",
  transformStyle: "preserve-3d",
});

/** Obsidian-glass inspection controls bar below the zoomed card (Flip / Rotate). */
export const controlsBar = style({
  position: "relative",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.xs,
  padding: "6px",
  borderRadius: t.preference.pill,
  border: `1px solid ${t.color.edge}`,
  background: t.glass.elevated,
  backdropFilter: t.glass.blurControl,
  flexShrink: 0,
});

export const controlButton = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "7px 14px",
  borderRadius: t.preference.pill,
  border: "1px solid transparent",
  background: "transparent",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1.2,
  cursor: "pointer",
  transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
  selectors: {
    "&:hover": {
      background: t.color.hover,
      borderColor: t.color.goldEdge,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    '&[aria-pressed="true"]': {
      background: t.color.emphasis,
      borderColor: t.color.goldEdge,
      color: t.color.gold,
    },
  },
});

export const controlIcon = style({
  width: "15px",
  height: "15px",
  flexShrink: 0,
});

export const keyHint = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "18px",
  height: "18px",
  padding: "0 4px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.color.edge}`,
  background: t.color.surface,
  color: t.color.muted,
  fontFamily: t.font.mono,
  fontSize: t.type.xs,
  lineHeight: 1,
});

export const sidePanel = style({ display: "contents" });
export const panel = style({
  position: "absolute",
  left: "50%",
  transform: "translateX(-50%)",
  width: "min(100% - 24PX, 560PX)",
  display: "grid",
  justifyItems: "center",
  paddingBottom: "max(12PX, env(safe-area-inset-bottom))",
});
