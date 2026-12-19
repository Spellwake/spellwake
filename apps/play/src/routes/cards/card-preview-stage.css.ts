import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const arrive = cssEase(m.ease.arrive);

/**
 * Standardized 3D card preview stage shared by Collection CardInspector,
 * Deck Builder inspector, and Marketplace inspector.
 *
 * Keeps the interactive 3D card model visually centered with generous breathing
 * room so corners never clip at max 3D hover/drag tilt.
 */
export const stage = style({
  position: "relative",
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.xs,
  padding: "14px 16px",
  boxSizing: "border-box",
  overflow: "visible",
});

export const stageCompact = style({
  padding: "12px 14px",
});

export const stageBuilder = style({
  padding: "8px 10px 26px",
  marginTop: "-14px",
});

export const frame = style({
  position: "relative",
  width: "min(100%, 296px)",
  aspectRatio: "488 / 680",
  flexShrink: 0,
  marginInline: "auto",
  transition: `transform 360ms cubic-bezier(0.22, 1, 0.36, 1)`,
  "@media": {
    "(prefers-reduced-motion: reduce)": {
      transition: "none",
    },
  },
  selectors: {
    '&[data-zoomable="true"]': {
      cursor: "grab",
    },
    '&[data-zoomable="true"]:focus-visible': {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "6px",
      borderRadius: t.size.radius,
    },
    '&[data-lifted="true"]': {
      opacity: 0,
      pointerEvents: "none",
    },
    '&[data-size="builder"]': {
      width: "min(100%, 348px)",
    },
    '&[data-size="compact"]': {
      width: "min(100%, 236px)",
    },
    '&[data-size="dialog"]': {
      width: "min(72%, 304px)",
    },
    '&[data-rotation="90"]': {
      transform: "rotate(90deg) scale(0.76)",
    },
    '&[data-rotation="180"]': {
      transform: "rotate(180deg)",
    },
    '&[data-rotation="270"]': {
      transform: "rotate(-90deg) scale(0.76)",
    },
  },
});

/** Inner Y-axis 3D flip wrapper, decoupled from outer Z-rotation so Battles flip and rotate simultaneously. */
export const flipper = style({
  position: "relative",
  width: "100%",
  height: "100%",
  transformStyle: "preserve-3d",
});

/** Quiet obsidian-glass Flip / Rotate pill row beneath the preview stage when enabled. */
export const controlsRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: t.space.xs,
  flexWrap: "wrap",
  marginTop: "2px",
});

export const controlButton = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 11px",
  borderRadius: t.preference.pill,
  border: `1px solid ${t.color.edge}`,
  background: t.glass.control,
  color: t.color.muted,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1.2,
  cursor: "pointer",
  transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
  selectors: {
    "&:hover": {
      background: t.glass.elevated,
      borderColor: t.color.goldEdge,
      color: t.color.ink,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
    '&[aria-pressed="true"]': {
      borderColor: t.color.goldEdge,
      color: t.color.gold,
    },
  },
});

export const controlIcon = style({
  width: "13px",
  height: "13px",
  flexShrink: 0,
});
