import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { glassEdge, glassSurface, TOUCH_TARGET, touch } from "./glass.css";

const compact = ':root[data-shell="compact"] &';
/** A phone on its side: the dock moves to the left edge, so content starts beside it. */
const compactLandscape =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const arrive = cssEase(m.ease.arrive);

/** Shell surfaces sampled from the approved desktop references. */
export const shellTokens = {
  ground: "#070d14",
  ink: "#f6e9d3",
  active: "#ffe8b9",
  line: "#f4da98",
  glow: "#e8c072",
  headerEdge: "rgba(248, 234, 204, 0.18)",
  divider: "rgba(248, 234, 204, 0.16)",
  avatarEdge: "rgba(232, 196, 122, 0.72)",
  headerHeight: "82px",
  railWidth: "260px",
  stagePadTop: "36px",
  stagePadInline: "40px",
  compactBar: "80px",
  serif: '"Lora", Georgia, serif',
  sans: '"Figtree", system-ui, -apple-system, sans-serif',
} as const;

globalStyle("html, body, #root", { height: "100%", margin: 0 });
globalStyle("body", {
  background: shellTokens.ground,
  color: shellTokens.ink,
  fontFamily: shellTokens.sans,
  overflow: "hidden",
  overscrollBehavior: "none",
  WebkitFontSmoothing: "antialiased",
  WebkitTapHighlightColor: "transparent",
});
globalStyle("*, *::before, *::after", { boxSizing: "border-box" });

export const scene = style({
  position: "fixed",
  inset: 0,
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  fontFamily: shellTokens.sans,
  fontSize: controlTokens.font.small,
  lineHeight: 1.3,
});
export const workspace = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  position: "relative",
});
export const stage = style({
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  position: "relative",
  display: "grid",
});
/** Beside the standing dock of a phone on its side. Only frames that show the dock use it. */
export const stageBesideDock = style({
  selectors: {
    [compactLandscape]: {
      paddingLeft: "calc(96px + env(safe-area-inset-left, 0px))",
    },
  },
});
export const page = style({
  gridArea: "1 / 1",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});
export const railSlot = style({
  ...glassSurface,
  // Fixed width so the side rail never jumps or narrows across destinations.
  width: shellTokens.railWidth,
  minWidth: shellTokens.railWidth,
  boxShadow: "inset 0 -1px 0 #00000059",
  display: "flex",
  flexShrink: 0,
  borderInlineEnd: `1px solid ${glassEdge}`,
});
/** The rail's sections, which fade in place when the destination changes. */
export const railSections = style({ display: "flex", flex: 1, minWidth: 0 });
// The library rail is sized for a pointer. Touch screens keep each section a fingertip tall.
globalStyle(`${railSlot} a`, {
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});

/* Header ------------------------------------------------------------------ */

export const header = style({
  ...glassSurface,
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.16), 0 10px 28px rgba(0, 0, 0, 0.34)",
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  minHeight: shellTokens.headerHeight,
  paddingBlock: 0,
  paddingInline:
    "max(32px, env(safe-area-inset-left, 0px)) max(32px, env(safe-area-inset-right, 0px))",
  display: "flex",
  alignItems: "stretch",
  gap: "24px",
  font: `500 24px/1 ${shellTokens.serif}`,
  selectors: {
    // Full-width bottom hairline with an exact cutout (24px..100px) where the logo dip takes over.
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: `linear-gradient(90deg, ${shellTokens.headerEdge} 0 24px, transparent 24px 100px, ${shellTokens.headerEdge} 100px)`,
      pointerEvents: "none",
    },
    [`${compact}::after`]: {
      background: shellTokens.headerEdge,
    },
    [compact]: {
      minHeight: shellTokens.compactBar,
      paddingInline:
        "max(22px, env(safe-area-inset-left, 0px)) max(22px, env(safe-area-inset-right, 0px))",
      paddingTop: "env(safe-area-inset-top, 0px)",
      gap: "18px",
    },
  },
});
export const logo = style({
  display: "grid",
  placeItems: "center",
  width: "84px",
  flexShrink: 0,
  "@media": { [touch]: { minWidth: TOUCH_TARGET, minHeight: TOUCH_TARGET } },
  paddingRight: "24px",
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      right: 0,
      top: "22px",
      bottom: "22px",
      width: "1px",
      background: shellTokens.divider,
    },
    "&:focus-visible": {
      outline: `2px solid ${controlTokens.color.focus}`,
      outlineOffset: "-6px",
    },
    [compact]: { width: "auto", paddingRight: 0 },
    [`${compact}::after`]: { display: "none" },
  },
});
/** Precision curved dip in the header bottom hairline, centered directly beneath the Spellwake emblem. */
export const logoDip = style({
  position: "absolute",
  left: "-8px",
  bottom: "-11px",
  width: "76px",
  height: "12px",
  pointerEvents: "none",
  overflow: "visible",
  selectors: {
    [compact]: { display: "none" },
  },
});
export const logoDipFill = style({
  fill: glassSurface.background,
});
export const logoDipStroke = style({
  stroke: shellTokens.headerEdge,
  strokeWidth: "1px",
  vectorEffect: "non-scaling-stroke",
});
const logoBreath = keyframes({
  "0%, 100%": { filter: "drop-shadow(0 0 6px rgba(255, 198, 108, 0.32))" },
  "50%": { filter: "drop-shadow(0 0 15px rgba(255, 210, 126, 0.72))" },
});
export const logoMark = style({
  width: "60px",
  height: "60px",
  objectFit: "contain",
  transform: "translateY(5px)",
  transformOrigin: "50% 50%",
  "@media": {
    [standardMotion]: {
      selectors: {
        [`${logo}:hover &`]: {
          animation: `${logoBreath} 2.1s ease-in-out infinite`,
        },
      },
    },
  },
});

export const destinationNav = style({
  position: "relative",
  display: "flex",
  alignItems: "stretch",
  gap: "8px",
  marginRight: "auto",
});
export const destinationLink = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  padding: "0 22px",
  color: "#cfc5b2",
  textDecoration: "none",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover": {
      color: "#ffe9ba",
      textShadow: `0 0 16px ${shellTokens.glow}44`,
    },
    "&[aria-current=page]": {
      color: "#fff3d2",
      textShadow: `0 0 20px ${shellTokens.glow}55`,
    },
    "&:focus-visible": {
      outline: `2px solid ${controlTokens.color.focus}`,
      outlineOffset: "-6px",
      borderRadius: "8px",
    },
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `color 140ms ${arrive}, text-shadow 160ms ${arrive}`,
    },
  },
});
/** The gold line and diamond glide smoothly between destinations via Framer Motion layoutId. */
export const marker = style({
  position: "absolute",
  insetInline: "6px",
  bottom: "-1px",
  height: "2px",
  background: `linear-gradient(90deg,transparent,${shellTokens.line} 18%,${shellTokens.line} 82%,transparent)`,
  pointerEvents: "none",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      left: "50%",
      top: "50%",
      width: "9px",
      height: "9px",
      background: "#fff0c9",
      transform: "translate(-50%,-50%) rotate(45deg)",
      boxShadow: `0 0 12px 1px ${shellTokens.glow}aa`,
    },
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: "12%",
      bottom: "1px",
      height: "22px",
      background: `radial-gradient(ellipse 50% 100% at 50% 100%,${shellTokens.glow}42,transparent 72%)`,
    },
  },
  "@media": {
    "(forced-colors: active)": { background: "Highlight" },
  },
});

export const headerActions = style({
  display: "flex",
  alignItems: "center",
  gap: "26px",
  marginLeft: "auto",
  selectors: { [compact]: { gap: "18px" } },
});
export const balance = style({
  display: "flex",
  alignItems: "center",
  paddingRight: "26px",
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      right: 0,
      top: "50%",
      height: "30px",
      width: "1px",
      transform: "translateY(-50%)",
      background: shellTokens.divider,
    },
    [compact]: { paddingRight: "18px" },
  },
});
export const iconAction = style({
  position: "relative",
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "48px",
  height: "48px",
  padding: 0,
  border: 0,
  borderRadius: "50%",
  background: "transparent",
  color: "inherit",
  cursor: "pointer",
  selectors: {
    "&:hover": { background: "#f6e9d314", color: shellTokens.active },
    "&:focus-visible": {
      outline: `2px solid ${controlTokens.color.focus}`,
      outlineOffset: "2px",
    },
    "&[aria-disabled=true]": { cursor: "default" },
  },
  "@media": {
    [touch]: {
      width: `max(48px, ${TOUCH_TARGET})`,
      height: `max(48px, ${TOUCH_TARGET})`,
    },
    [standardMotion]: {
      transition: `background ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
    },
  },
});
export const account = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "0 0 0 26px",
  border: 0,
  background: "transparent",
  color: "inherit",
  cursor: "pointer",
  position: "relative",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      left: 0,
      top: "50%",
      height: "30px",
      width: "1px",
      transform: "translateY(-50%)",
      background: shellTokens.divider,
    },
    "&:focus-visible": { outline: "none" },
    [compact]: { paddingLeft: "18px" },
  },
  "@media": { [touch]: { minWidth: TOUCH_TARGET, minHeight: TOUCH_TARGET } },
});
/** Full framed player portrait serving directly as the header account trigger. */
export const portrait = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: "66px",
  height: "66px",
  pointerEvents: "none",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: "-4px",
      borderRadius: "50%",
      background:
        "radial-gradient(circle, rgba(232, 192, 114, 0.36) 0%, rgba(232, 192, 114, 0.14) 48%, transparent 72%)",
      opacity: 0,
      pointerEvents: "none",
    },
    [`${account}:hover &::before, ${account}[aria-expanded=true] &::before`]: {
      opacity: 1,
    },
    [`${account}:focus-visible &`]: {
      outline: `2px solid ${controlTokens.color.focus}`,
      outlineOffset: "2px",
      borderRadius: "50%",
    },
  },
  "@media": {
    [standardMotion]: {
      selectors: {
        "&::before": {
          transition: `opacity ${m.duration.settle}s ${arrive}`,
        },
      },
    },
  },
});
/** The person's chosen picture, clipped to the portrait's circle. */
export const portraitArt = style({
  position: "absolute",
  inset: 0,
  overflow: "hidden",
  borderRadius: "50%",
});
export const chevron = style({
  selectors: {
    [compact]: { display: "none" },
    [`${account}[aria-expanded=true] &`]: { transform: "rotate(180deg)" },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${m.duration.settle}s ${arrive}`,
    },
  },
});
/** Something new waits in Messages. */
export const newDot = style({
  position: "absolute",
  top: "8px",
  right: "8px",
  width: "10px",
  height: "10px",
  borderRadius: "50%",
  background: "#f0c873",
  boxShadow: "0 0 0 2px #0d1014",
  pointerEvents: "none",
});
