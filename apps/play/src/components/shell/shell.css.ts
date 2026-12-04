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
  sans: '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif',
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

/**
 * Sweeping 136x16px bell-curve mask for the desktop logo notch. Overlapping
 * 2px into the main header bar lets one unified backdrop-filter surface flow
 * seamlessly through the curve with zero horizontal seam.
 */
const HEADER_DIP_MASK =
  "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 136 16' preserveAspectRatio='none'%3E%3Cpath fill='%23000' d='M0,0 L136,0 L136,2 C104,2 96,15.5 68,15.5 C40,15.5 32,2 0,2 Z'/%3E%3C/svg%3E\")";

export const header = style({
  position: "relative",
  zIndex: 2,
  isolation: "isolate",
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
    // Full-width bottom hairline starting cleanly where the 136px sweeping curve ends.
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "1px",
      background: `linear-gradient(90deg, transparent 0 136px, ${shellTokens.headerEdge} 136px)`,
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

/** Single unified frosted-glass layer spanning the header and its sweeping logo curve. */
export const headerBackdrop = style({
  ...glassSurface,
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.16), 0 10px 28px rgba(0, 0, 0, 0.34)",
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "calc(100% + 14px)",
  zIndex: -1,
  pointerEvents: "none",
  maskImage: `linear-gradient(#000, #000), ${HEADER_DIP_MASK}`,
  maskPosition: "0 0, 0 100%",
  maskSize: "100% calc(100% - 14px), 136px 16px",
  maskRepeat: "no-repeat, no-repeat",
  maskComposite: "add",
  WebkitMaskImage: `linear-gradient(#000, #000), ${HEADER_DIP_MASK}`,
  WebkitMaskPosition: "0 0, 0 100%",
  WebkitMaskSize: "100% calc(100% - 14px), 136px 16px",
  WebkitMaskRepeat: "no-repeat, no-repeat",
  WebkitMaskComposite: "source-over",
  selectors: {
    [compact]: {
      height: "100%",
      maskImage: "none",
      WebkitMaskImage: "none",
    },
  },
});

export const logo = style({
  display: "grid",
  placeItems: "center",
  width: "96px",
  flexShrink: 0,
  "@media": { [touch]: { minWidth: TOUCH_TARGET, minHeight: TOUCH_TARGET } },
  paddingRight: "24px",
  position: "relative",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      right: 0,
      top: "16px",
      bottom: "16px",
      width: "1px",
      background:
        "linear-gradient(180deg, transparent 0%, rgba(248, 234, 204, 0.44) 50%, transparent 100%)",
    },
    "&:focus-visible": {
      outline: `2px solid ${controlTokens.color.focus}`,
      outlineOffset: "-6px",
    },
    [compact]: { width: "auto", paddingRight: 0 },
    [`${compact}::after`]: { display: "none" },
  },
});
/** Seamless 1px hairline stroke following the sweeping 136x14px desktop logo curve. */
export const logoDip = style({
  position: "absolute",
  left: 0,
  bottom: "-14px",
  width: "136px",
  height: "15px",
  pointerEvents: "none",
  overflow: "visible",
  selectors: {
    [compact]: { display: "none" },
  },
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
  width: "68px",
  height: "68px",
  objectFit: "contain",
  transform: "translateY(6px)",
  transformOrigin: "50% 50%",
  "@media": {
    [standardMotion]: {
      selectors: {
        [`${logo}:hover &`]: {
          animation: `${logoBreath} 2.1s ease-in-out infinite`,
        },
        [compact]: {
          width: "54px",
          height: "54px",
          transform: "none",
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
export const destinationLabel = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
});
export const destinationDot = style({
  top: "-5px",
  right: "-14px",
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
      height: "46px",
      width: "1px",
      transform: "translateY(-50%)",
      background:
        "linear-gradient(180deg, transparent 0%, rgba(248, 234, 204, 0.44) 50%, transparent 100%)",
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
  padding: 0,
  border: 0,
  background: "transparent",
  color: "inherit",
  cursor: "pointer",
  position: "relative",
  selectors: {
    "&:focus-visible": { outline: "none" },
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
/** Corner offset for the Messages & notifications light dot. */
export const newDot = style({
  top: "11px",
  right: "11px",
});
/** Corner offset for the Account portrait light dot. */
export const accountDot = style({
  top: "9px",
  right: "10px",
});

/** Compact pill badge beside League for joining an active system event immediately. */
export const liveEventBadge = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  height: "32px",
  padding: "0 12px",
  marginLeft: "4px",
  borderRadius: "999px",
  border: "1px solid rgba(232, 192, 114, 0.42)",
  background:
    "linear-gradient(135deg, rgba(232, 192, 114, 0.16) 0%, rgba(17, 21, 29, 0.84) 100%)",
  color: "#f4e1b6",
  fontFamily: shellTokens.sans,
  fontSize: "13px",
  fontWeight: 600,
  lineHeight: 1,
  textDecoration: "none",
  whiteSpace: "nowrap",
  maxWidth: "210px",
  boxShadow: `0 0 14px ${shellTokens.glow}26`,
  transition: "border-color 140ms ease, background 140ms ease, box-shadow 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(232, 192, 114, 0.78)",
      background:
        "linear-gradient(135deg, rgba(232, 192, 114, 0.26) 0%, rgba(22, 26, 36, 0.90) 100%)",
      boxShadow: `0 0 18px ${shellTokens.glow}4d`,
    },
    "&:focus-visible": {
      outline: `2px solid ${shellTokens.active}`,
      outlineOffset: "2px",
    },
  },
});

export const liveEventDot = style({
  width: "7px",
  height: "7px",
  borderRadius: "50%",
  flexShrink: 0,
  backgroundColor: shellTokens.glow,
  boxShadow: `0 0 8px 1px ${shellTokens.glow}cc`,
});

export const liveEventLabel = style({
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const liveEventAction = style({
  color: "#e2c489",
  fontSize: "11px",
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  flexShrink: 0,
});
