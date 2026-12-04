import {
  createThemeContract,
  assignVars,
  globalStyle,
  style,
} from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import {
  feedbackTransition,
  settleTransition,
  standardMotion,
} from "../control-motion";
const n = createThemeContract({
  panel: null,
  ink: null,
  active: null,
  edge: null,
  line: null,
  railFill: null,
  tabFill: null,
});
export const theme = style({
  vars: assignVars(n, {
    panel: "rgba(10, 14, 21, 0.48)",
    ink: "#f2ece1",
    active: "#f4dea6",
    edge: "rgba(246, 233, 211, 0.18)",
    line: "#efd7a0",
    railFill:
      "linear-gradient(90deg, rgba(224, 188, 120, 0.18) 0%, rgba(224, 188, 120, 0.04) 100%)",
    tabFill:
      "linear-gradient(180deg, rgba(224, 188, 120, 0.14) 0%, rgba(224, 188, 120, 0.04) 100%)",
  }),
  color: n.ink,
  fontFamily: '"Lora", Georgia, serif',
  WebkitFontSmoothing: "antialiased",
});
const focus = { outline: `2px solid ${t.color.focus}`, outlineOffset: "-3px" };
export const rail = style({
  display: "flex",
  flexDirection: "column",
  background: n.panel,
  backdropFilter: t.effect.backdrop,
  WebkitBackdropFilter: t.effect.backdrop,
  borderInlineEnd: `1px solid ${n.edge}`,
  boxSizing: "border-box",
  width: "260px",
  maxWidth: "100%",
  flexShrink: 0,
  padding: "28px 0 32px 0",
  font: `500 22px/1.2 ${t.font.display}`,
});
export const railBottom = style({
  position: "relative",
  marginTop: "auto",
  paddingTop: "16px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: "20px",
      right: "20px",
      height: "1px",
      background:
        "linear-gradient(90deg, transparent 0%, rgba(248, 234, 204, 0.34) 50%, transparent 100%)",
      pointerEvents: "none",
    },
  },
});
/** Lets a host draw its own surface behind the rail, such as glass over artwork. */
export const clearRail = style({
  width: "100%",
  background: "transparent",
  backdropFilter: "none",
  WebkitBackdropFilter: "none",
  borderInlineEnd: 0,
});
export const link = style({
  display: "flex",
  position: "relative",
  isolation: "isolate",
  alignItems: "center",
  boxSizing: "border-box",
  gap: "16px",
  minHeight: "66px",
  margin: "2px 0",
  padding: "12px 28px 12px 32px",
  borderRadius: 0,
  whiteSpace: "nowrap",
  color: "#d2cab9",
  textDecoration: "none",
  lineHeight: 1.2,
  selectors: {
    "&:focus-visible": focus,
    "&:hover:not([aria-current=page])": {
      color: "#fff3d2",
    },
    "&[aria-current=page]": {
      color: "#fff3d2",
      textShadow: "0 0 18px rgba(232, 192, 114, 0.36)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `color ${feedbackTransition}, text-shadow ${feedbackTransition}`,
    },
  },
});
export const railLabel = style({
  position: "relative",
  zIndex: 1,
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const railIcon = style({
  position: "relative",
  zIndex: 1,
  color: "rgba(244, 218, 152, 0.72)",
  width: "1.22em",
  height: "1.22em",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  selectors: {
    [`${link}:hover &, ${link}[aria-current=page] &`]: {
      color: "#fae5b2",
      filter: "drop-shadow(0 0 8px rgba(232, 192, 114, 0.45))",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `color ${feedbackTransition}, filter ${feedbackTransition}`,
    },
  },
});
globalStyle(`${railIcon} > svg`, {
  width: "100%",
  height: "100%",
  strokeWidth: 1.45,
});
/** Hover highlight uses a pure astral-blue light wash, distinct from the gold active state. */
export const railHover = style({
  position: "absolute",
  zIndex: 0,
  inset: 0,
  opacity: 0,
  background:
    "linear-gradient(90deg, rgba(125, 211, 252, 0.14) 0%, rgba(125, 211, 252, 0.05) 44%, transparent 88%)",
  borderInlineStart: "2px solid rgba(186, 230, 253, 0.52)",
  pointerEvents: "none",
  selectors: {
    '&[data-visible="true"]': { opacity: 1 },
  },
  "@media": {
    [standardMotion]: {
      transition: "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1)",
    },
  },
});
export const railMark = style({
  position: "absolute",
  zIndex: 0,
  inset: 0,
  opacity: 0,
  background:
    "linear-gradient(90deg, rgba(232, 194, 118, 0.24) 0%, rgba(232, 194, 118, 0.13) 34%, rgba(232, 194, 118, 0.04) 68%, rgba(232, 194, 118, 0) 100%)",
  borderInlineStart: `2.5px solid ${n.line}`,
  boxShadow: "inset 16px 0 24px -14px rgba(232, 192, 114, 0.42)",
  pointerEvents: "none",
  selectors: {
    '&[data-visible="true"]': { opacity: 1 },
    "&::after": {
      content: '""',
      position: "absolute",
      top: "50%",
      left: "-1px",
      width: "10px",
      height: "10px",
      background: "#fff0c9",
      boxShadow: "0 0 12px rgba(244, 218, 152, 0.92)",
      transform: "translate(-50%,-50%) rotate(45deg) scale(0.55)",
      opacity: 0,
    },
    '&[data-visible="true"]::after': {
      transform: "translate(-50%,-50%) rotate(45deg) scale(1)",
      opacity: 1,
    },
  },
  "@media": {
    [standardMotion]: {
      transition: "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1)",
      selectors: {
        "&::after": {
          transition:
            "opacity 280ms cubic-bezier(0.22, 1, 0.36, 1), transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
        },
      },
    },
  },
});
export const tabRoot = style({ minWidth: 0, width: "100%" });
export const viewport = style({
  maxWidth: "100%",
  paddingBottom: "6px",
  overflowX: "auto",
  overflowY: "hidden",
  overscrollBehaviorX: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f #10191e",
});
export const strip = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  width: "max-content",
  columnGap: "12px",
  minWidth: "100%",
  alignItems: "stretch",
  borderBottom: "1px solid #495052",
});
export const framed = style({
  background: n.panel,
  columnGap: 0,
  border: `1.5px solid ${n.edge}`,
  borderBottom: 0,
  borderRadius: "24px 24px 0 0",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      pointerEvents: "none",
      top: "calc(100% - 1px)",
      insetInline: "-1px",
      height: "16px",
      background: n.panel,
      borderTop: "2px solid #fbefd2",
      borderRadius: "18px 18px 0 0 / 13px 13px 0 0",
      boxSizing: "content-box",
      clipPath: "inset(0 0 10px)",
    },
  },
});
export const trigger = style({
  position: "relative",
  boxSizing: "border-box",
  appearance: "none",
  cursor: "pointer",
  color: n.ink,
  background: "transparent",
  border: "1px solid transparent",
  padding: "0 16px 18px",
  font: "inherit",
  fontSize: "24.5px",
  minWidth: "135px",
  lineHeight: 1.2,
  whiteSpace: "nowrap",
  textAlign: "center",
  selectors: {
    "&:focus-visible": focus,
    "&:hover, &[aria-selected=true]": {
      color: "#ffe291",
      textShadow: "0 1px 1px #452f13",
    },
    "&[aria-selected=true]": { anchorName: "var(--sw-active-tab)" },
    "&:disabled": { opacity: 0.55, cursor: "default" },
  },
  "@media": {
    [standardMotion]: { transition: `color ${feedbackTransition}` },
    // A fingertip-sized tab on touch screens. The upper-case unit is a real pixel for hosts that rescale design pixels.
    "(pointer: coarse)": { minHeight: "44PX" },
  },
});
export const triggerInner = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
});
export const triggerIcon = style({
  display: "inline-flex",
  alignItems: "center",
  flexShrink: 0,
});
export const format = style({
  fontFamily: "Georgia, serif",
  fontSize: "31px",
  flex: "1 0 0px",
  minWidth: "245px",
  borderRadius: "23px 23px 0 0",
  padding: "6px 16px 10px",
  minHeight: "66px",
  selectors: {
    "&:first-child": { flexGrow: 1.11, textIndent: "8px" },
    "&[aria-selected=true]": {
      fontSize: "33px",
      color: "#fff0cc",
      background: n.tabFill,
      borderColor: "#d6a75f",
      borderBlock: "0",
      boxShadow: "inset 0 2px 5px -5px #ffd181",
      textShadow: "0 1px 2px #1a130d",
    },
    "&:first-child[aria-selected=true]": {
      borderInlineStartColor: "transparent",
    },
    "&:nth-last-of-type(1)[aria-selected=true]": {
      borderInlineEndColor: "transparent",
    },
  },
});
export const underline = style({
  position: "absolute",
  pointerEvents: "none",
  height: 0,
  bottom: 0,
  borderBottom: `3px solid ${n.line}`,
  boxShadow: "0 -1px 9px 2px #f2c87568",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: "50%",
      width: "10px",
      height: "10px",
      background: n.line,
      transform: "translate(-50%,-35%) rotate(45deg)",
    },
  },
});
export const light = style({
  height: "6px",
  borderBottom: 0,
  bottom: "1px",
  borderRadius: "9px 9px 0 0 / 6px 6px 0 0",
  background:
    "linear-gradient(0deg,#fff4c698,transparent 30%),linear-gradient(90deg,#f8b746,#ffe18b 29%,#ffefb7 43%,#fffbec 53%,#fff1bf 62%,#ffda75 77%,#f6b549)",
  boxShadow: "0 -3px 10px 1px #ffac3c88, 0 0 16px 2px #ee932c70",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: "-4px 35% 0 40%",
      background:
        "radial-gradient(ellipse at 50% 75%,#fffbedcc 6%,#ffdb9144 43%,transparent 72%)",
    },
    "&::after": {
      width: "23px",
      height: "4px",
      top: "-2.5px",
      left: "53%",
      background: "#fff6d7",
      transform: "translateX(-50%)",
      clipPath: "polygon(0 100%,30% 57%,52% 0,68% 47%,100% 100%)",
    },
  },
  "@media": {
    "(forced-colors: active)": { borderBottom: "3px solid Highlight" },
  },
});
export const anchored = style({
  display: "none",
  "@supports": {
    "(left: anchor(left))": {
      display: "block",
      positionAnchor: "var(--sw-active-tab)",
      left: "calc(anchor(left) + var(--sw-underline-inset, 0px))",
      right: "calc(anchor(right) + var(--sw-underline-inset, 0px))",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `left ${settleTransition}, right ${settleTransition}`,
    },
  },
});
export const fallback = style({
  left: "var(--sw-underline-inset,0px)",
  right: "var(--sw-underline-inset,0px)",
  "@supports": { "(left: anchor(left))": { display: "none" } },
});
export const panel = style({
  outlineOffset: "-2px",
  selectors: { "&:focus-visible": focus },
});

/** Boxed, equal segments. The current one is filled, with no travelling underline. */
export const segmented = style({
  width: "100%",
  columnGap: 0,
  border: "1px solid #595752",
  borderBottom: "1px solid #595752",
  borderRadius: "8px",
  overflow: "hidden",
});
export const segment = style({
  flex: "1 1 0",
  minWidth: 0,
  padding: "8px 12px",
  fontSize: "22px",
  selectors: {
    "&:not(:first-of-type)": { borderInlineStartColor: "#59575280" },
    "&[aria-selected=true]": {
      color: "#fff0cc",
      background: "linear-gradient(180deg,#3a3a37,#2c2c2a)",
      boxShadow: "inset 0 0 0 1px #8e877680",
      textShadow: "0 1px 2px #1a130d",
    },
    "&:hover": { color: "#ffe291" },
  },
});

/** Separate rounded tabs followed by a rule, as the shared collection picker draws them. */
export const pills = style({
  gap: 13,
  border: 0,
  alignItems: "center",
  selectors: {
    "&::after": {
      content: '""',
      height: 1,
      alignSelf: "end",
      marginBottom: 4,
      background: "#5e5e56",
      flex: 1,
    },
  },
});
export const pill = style({
  selectors: {
    "&&": {
      minWidth: 0,
      width: "min(143px,25vw)",
      height: 42,
      padding: "0 8px",
      justifyContent: "center",
      borderRadius: 10,
      border: "1px solid #867a68",
      color: "#f7f1e6",
      font: `500 20px/1.1 ${t.font.display}`,
      background: t.color.surface,
    },
    "&&[aria-selected=true]": {
      color: "#fff6dd",
      borderColor: "#d0bfa1",
      background: "linear-gradient(125deg,#4b4336,#352f27)",
    },
  },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { height: "max(42px, 44PX)" } } },
  },
});

export const railDot = style({
  top: "-3px",
  right: "-4px",
});

export const tabDot = style({
  top: "7px",
  right: "6px",
});
