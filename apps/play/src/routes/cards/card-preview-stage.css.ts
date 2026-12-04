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
  padding: "30px 26px",
  boxSizing: "border-box",
  overflow: "visible",
});

export const stageCompact = style({
  padding: "24px 20px",
});

export const frame = style({
  position: "relative",
  width: "min(100%, 268px)",
  aspectRatio: "488 / 680",
  flexShrink: 0,
  marginInline: "auto",
  transition: `transform ${m.duration.settle}s ${arrive}`,
  selectors: {
    '&[data-size="compact"]': {
      width: "min(100%, 224px)",
    },
    '&[data-size="dialog"]': {
      width: "min(68%, 284px)",
    },
    '&[data-rotation="90"]': {
      transform: "rotate(90deg) scale(0.76)",
    },
    '&[data-rotation="180"]': {
      transform: "rotate(180deg)",
    },
  },
});
