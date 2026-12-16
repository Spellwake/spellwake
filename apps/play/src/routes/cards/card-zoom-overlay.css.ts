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
});

/** Printed-proportion card frame inside the zoomed overlay. */
export const cardFrame = style({
  position: "relative",
  width: "100%",
  aspectRatio: "488 / 680",
  flexShrink: 0,
  transition: `transform ${m.duration.settle}s ${arrive}`,
  selectors: {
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
