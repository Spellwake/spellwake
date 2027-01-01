import {
  createThemeContract,
  assignVars,
  globalStyle,
  style,
} from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import {
  feedbackTransition,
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
  font: `500 ${t.type.lg}/1.2 ${t.font.display}`,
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
  color: t.ink.secondary,
  textDecoration: "none",
  lineHeight: 1.2,
  selectors: {
    "&:focus-visible": focus,
    "&:hover:not([aria-current=page])": {
      color: t.ink.goldBright,
    },
    "&[aria-current=page]": {
      color: t.ink.goldBright,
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
      color: t.ink.goldBright,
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
export const railDot = style({
  top: "-3px",
  right: "-4px",
});
