import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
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

/** Flip and Rotate, joined in one obsidian capsule below the zoomed card. */
export const controlsBar = style({
  position: "relative",
  zIndex: 2,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "5px",
  borderRadius: t.radius.pill,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.controlsBg,
  boxShadow: t.shadow.card,
  flexShrink: 0,
});

export const controlButton = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minHeight: "40px",
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: "1px solid transparent",
  background: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
  selectors: {
    "&:hover": { background: t.chrome.hover, color: t.ink.primary },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    '&[aria-pressed="true"]': {
      background: t.chrome.selected,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.primary,
    },
    // The match reuses these buttons outside the capsule.
    [`${controlsBar} > & + &`]: { marginLeft: "11px" },
    [`${controlsBar} > & + &::before`]: {
      content: '""',
      position: "absolute",
      top: "5px",
      bottom: "5px",
      left: "-7px",
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});

export const controlIcon = style({
  width: "16px",
  height: "16px",
  flexShrink: 0,
});

export const keyHint = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "20px",
  height: "20px",
  padding: "0 5px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  background: t.glass.recessed,
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1 ${t.font.mono}`,
  // Fingers have no F or R key.
  "@media": { [touch]: { display: "none" } },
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
