import { style } from "@vanilla-extract/css";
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
  alignItems: "center",
  justifyContent: "center",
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
  transition: `transform ${m.duration.settle}s ${arrive}`,
  selectors: {
    '&[data-zoomable="true"]': {
      cursor: "grab",
    },
    '&[data-zoomable="true"]:focus-visible': {
      outline: "2px solid rgba(231, 207, 159, 0.72)",
      outlineOffset: "6px",
      borderRadius: "10px",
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
