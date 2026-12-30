import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens, shellTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { cssEase, motionLanguage as m } from "../../lib/motion";
import { glassEdge, glassSurface, TOUCH_TARGET, touch } from "./glass.css";

const compact = ':root[data-shell="compact"] &';
/** A phone on its side: the dock moves to the left edge, so content starts beside it. */
const compactLandscape =
  ':root[data-shell="compact"][data-orientation="landscape"] &';
const arrive = cssEase(m.ease.arrive);

export { shellTokens };

globalStyle("html, body, #root", { height: "100%", margin: 0 });
// Scale long-form policy documents for apps/play's design-pixel scale (~0.772x desktop)
// while keeping packages/ui's base document tokens at 1:1 CSS pixels for apps/site.
globalStyle(":root", {
  vars: {
    [controlTokens.document.title]: "38px",
    [controlTokens.document.compactTitle]: "32px",
    [controlTokens.document.compactHeading]: "22px",
    [controlTokens.document.tab]: "20px",
    [controlTokens.document.body]: "18px",
    [controlTokens.document.note]: "17px",
    [controlTokens.document.outline]: "16.5px",
    [controlTokens.document.label]: "14.5px",
  },
});
globalStyle("html", {
  "@media": { "(display-mode: standalone)": { overscrollBehaviorY: "none" } },
});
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

/** Both frames align the same controls to the viewport, including device insets. */
export const headerBox = style({
  minHeight: shellTokens.headerHeight,
  paddingBlock: 0,
  paddingInline:
    "max(32px, env(safe-area-inset-left, 0px)) max(32px, env(safe-area-inset-right, 0px))",
  display: "flex",
  alignItems: "stretch",
  selectors: {
    [compact]: {
      minHeight: shellTokens.compactBar,
      paddingInline:
        "max(22px, env(safe-area-inset-left, 0px)) max(22px, env(safe-area-inset-right, 0px))",
      paddingTop: "env(safe-area-inset-top, 0px)",
    },
  },
});

export const header = style([
  headerBox,
  {
    position: "relative",
    zIndex: 2,
    isolation: "isolate",
    flexShrink: 0,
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
        gap: "18px",
      },
    },
  },
]);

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
  selectors: {
    [compact]: {
      width: "54px",
      height: "54px",
      transform: "none",
    },
  },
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
  pointerEvents: "auto",
  flexShrink: 0,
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
  top: "6px",
  right: "6px",
});
/** Corner offset for the Account portrait light dot. */
export const accountDot = style({
  top: "9px",
  right: "10px",
});

/** Pill badge beside League for joining an active system event immediately. */
export const liveEventBadge = style({
  appearance: "none",
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  display: "inline-flex",
  alignItems: "center",
  alignSelf: "center",
  gap: "10px",
  height: "44px",
  padding: "0 18px",
  marginLeft: "8px",
  borderRadius: "999px",
  border: "1px solid rgba(232, 192, 114, 0.44)",
  background:
    "linear-gradient(180deg, rgba(26, 29, 39, 0.88) 0%, rgba(14, 16, 22, 0.92) 100%)",
  color: "#f6efe0",
  fontFamily: shellTokens.sans,
  fontSize: controlTokens.type.sm,
  fontWeight: 600,
  lineHeight: 1,
  textDecoration: "none",
  whiteSpace: "nowrap",
  maxWidth: "280px",
  cursor: "pointer",
  boxShadow: `inset 0 1px 0 rgba(255, 244, 218, 0.16), 0 0 14px ${shellTokens.glow}24`,
  transition:
    "border-color 180ms ease, background 180ms ease, box-shadow 180ms ease, transform 180ms ease",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      background:
        "radial-gradient(120% 145% at 50% 100%, rgba(232, 192, 114, 0.36) 0%, rgba(232, 192, 114, 0.12) 48%, transparent 76%)",
      opacity: 0,
      transition: "opacity 200ms ease",
      pointerEvents: "none",
      zIndex: 0,
    },
    "&:hover": {
      borderColor: "rgba(232, 192, 114, 0.82)",
      boxShadow: `inset 0 0 18px rgba(232, 192, 114, 0.28), inset 0 1px 0 rgba(255, 244, 218, 0.34), 0 0 22px ${shellTokens.glow}4d`,
    },
    "&:hover::before": {
      opacity: 1,
    },
    "&:focus-visible": {
      outline: `2px solid ${shellTokens.active}`,
      outlineOffset: "2px",
    },
  },
});

export const liveEventLabel = style({
  position: "relative",
  zIndex: 1,
  display: "inline-flex",
  alignItems: "center",
  lineHeight: 1,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const liveEventAction = style({
  position: "relative",
  zIndex: 1,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  height: "20px",
  paddingLeft: "10px",
  borderLeft: "1px solid rgba(232, 192, 114, 0.28)",
  color: "#f2deb0",
  fontSize: controlTokens.type.xs,
  fontWeight: 700,
  lineHeight: 1,
  letterSpacing: "0.07em",
  textTransform: "uppercase",
  flexShrink: 0,
  transition: "color 180ms ease, text-shadow 180ms ease",
  selectors: {
    [`${liveEventBadge}:hover &`]: {
      color: "#fff3d1",
      textShadow: `0 0 10px ${shellTokens.glow}aa`,
    },
  },
});
