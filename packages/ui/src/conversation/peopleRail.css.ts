import { style } from "@vanilla-extract/css";
import { standardMotion, feedbackTransition } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: 3 };

export const rail = style({
  height: "100%",
  width: "100%",
  minHeight: 0,
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  border: `1px solid ${t.color.edge}`,
  borderInlineEndColor: "rgba(255, 244, 214, 0.08)",
  borderRadius: "14px 0 0 14px",
  background: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.14)",
});

export const friends = style({
  display: "flex",
  flex: "1 1 auto",
  minHeight: 0,
  flexDirection: "column",
  alignItems: "center",
  gap: 14,
  padding: "24px 6px 8px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
});

export const person = style({
  border: 0,
  padding: 0,
  background: "none",
  color: "inherit",
  flex: "none",
  display: "grid",
  placeItems: "center",
  borderRadius: "50%",
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:hover": { filter: "brightness(1.1)" },
  },
  "@media": {
    [standardMotion]: {
      transition: `filter ${feedbackTransition}, transform ${feedbackTransition}`,
      selectors: { "&:active": { transform: "scale(.96)" } },
    },
  },
});

export const utilities = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: 14,
  flex: "none",
  minHeight: 144,
  padding: "20px 0 20px",
  boxSizing: "border-box",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      width: 34,
      height: 1,
      background:
        "linear-gradient(90deg, transparent, rgba(215, 183, 124, 0.45), transparent)",
    },
  },
});

export const utility = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: 42,
  height: 42,
  padding: 0,
  border: `1px solid ${t.color.edge}`,
  borderRadius: "50%",
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.14), 0 4px 12px rgba(0, 0, 0, 0.35)",
  color: t.color.gold,
  background: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  cursor: "pointer",
  selectors: {
    "&:focus-visible": focus,
    "&:hover": {
      borderColor: t.color.gold,
      background: t.glass.elevated,
    },
    "&[aria-current=true]": { color: t.ink.goldBright, borderColor: t.color.gold },
    "&:last-child:not([aria-current])": { color: t.color.ink },
  },
  "@media": {
    [standardMotion]: {
      transition: `color ${feedbackTransition}, transform ${feedbackTransition}, border-color ${feedbackTransition}`,
      selectors: { "&:active": { transform: "scale(.96)" } },
    },
  },
});

export const glow = style({
  position: "absolute",
  inset: -1,
  border: `1.5px solid ${t.color.gold}`,
  borderRadius: "50%",
  boxShadow:
    "0 0 10px rgba(215, 183, 124, 0.48), inset 0 0 6px rgba(215, 183, 124, 0.25)",
  pointerEvents: "none",
});

export const badgeAnchor = style({
  position: "absolute",
  insetInlineEnd: -6,
  top: -6,
  display: "grid",
  placeItems: "center",
  pointerEvents: "none",
});

export const count = style({
  boxSizing: "border-box",
  display: "inline-grid",
  placeItems: "center",
  minWidth: 20,
  height: 20,
  paddingInline: 5,
  borderRadius: 999,
  border: "1px solid rgba(255, 248, 228, 0.55)",
  color: t.ink.inverse,
  font: `700 ${t.type.xs}/1 ${t.font.face}`,
  background:
    "linear-gradient(180deg, rgba(247, 226, 173, 0.98), rgba(203, 169, 102, 0.98))",
  boxShadow: t.shadow.card,
});

export const dot = style({
  width: 9,
  height: 9,
  display: "inline-block",
  flex: "none",
  borderRadius: "50%",
  background: "#f4dfa6",
  boxShadow: "0 0 8px rgba(215, 183, 124, 0.72)",
});
