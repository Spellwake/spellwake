import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { touch, TOUCH_TARGET } from "../../components/shell/glass.css";

const phone = ':root[data-device="phone"] &';
/** A phone on its side has the width for one toolbar row and more columns. */
const phoneLandscape =
  ':root[data-device="phone"][data-orientation="landscape"] &';

/** Toolbar breakpoints, in design pixels as rem so they follow display density. */
const TOOLBAR_TWO_ROWS = "shelf (inline-size < 61rem)";
const TOOLBAR_THREE_ROWS = "shelf (inline-size < 35rem)";

export const page = style({
  // The shelf lays itself out by its own width, wherever the frame places it.
  // `isolation: isolate` creates a backdrop root so Daily Quests' backdrop-filter
  // blurs ONLY the scrolling deck layer and leaves the app backdrop art sharp.
  position: "relative",
  isolation: "isolate",
  containerName: "shelf",
  containerType: "inline-size",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 0`,
  selectors: {
    [phone]: { padding: "22px 22px 0" },
  },
});
/** Column proportions measured from the approved library reference. Narrower shelves wrap rather than squeeze. */
export const toolbar = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  minHeight: "48px",
  display: "grid",
  gridTemplateColumns:
    `minmax(0, 1fr) ${t.size.toolbarSelectSm} minmax(${t.size.toolbarAction}, max-content) minmax(${t.size.toolbarAction}, max-content)`,
  alignItems: "center",
  gap: "18px",
  "@container": {
    [TOOLBAR_TWO_ROWS]: {
      gridTemplateColumns: `minmax(0,1fr) minmax(${t.size.toolbarAction}, max-content) minmax(${t.size.toolbarAction}, max-content)`,
      gap: "14px 16px",
    },
    [TOOLBAR_THREE_ROWS]: {
      gridTemplateColumns: "minmax(0,1fr) minmax(0,1fr)",
      gap: "12px",
    },
  },
});
export const search = style({
  minWidth: 0,
  maxWidth: "440px",
  "@container": { [TOOLBAR_TWO_ROWS]: { gridColumn: "1 / -1", maxWidth: "none" } },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "12px",
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  borderColor: t.glass.border,
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  "@media": { [touch]: { fontSize: `max(16PX, ${t.type.md})` } },
  boxShadow: "none",
});
export const format = style({
  minWidth: 0,
  display: "flex",
  alignItems: "center",
});
globalStyle(`${toolbar} button`, { whiteSpace: "nowrap" });
globalStyle(`${toolbar} > button`, {
  width: "100%",
  height: "48px",
  minHeight: "48px",
});
export const formatWide = style({
  "@container": { [TOOLBAR_THREE_ROWS]: { gridColumn: "1 / -1" } },
});
globalStyle(`${search} > div > div, ${toolbar} > button, ${format} button[role="combobox"]`, {
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});

export const scroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  scrollbarGutter: "stable",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  marginInline: `calc(-1 * ${shellTokens.stagePadInline})`,
  paddingInline: shellTokens.stagePadInline,
  // The fade lets tiles dissolve under the toolbar instead of clipping on a hard edge.
  WebkitMaskImage:
    "linear-gradient(180deg,transparent 0,#000 34px,#000 calc(100% - 28px),transparent 100%)",
  maskImage:
    "linear-gradient(180deg,transparent 0,#000 34px,#000 calc(100% - 28px),transparent 100%)",
  selectors: {
    [`${page}:has([data-place="edge"]) &`]: {
      WebkitMaskImage:
        "linear-gradient(180deg,transparent 0,#000 34px,#000 100%)",
      maskImage: "linear-gradient(180deg,transparent 0,#000 34px,#000 100%)",
      paddingBottom: "320px",
      scrollPaddingBottom: "320px",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
    // The dock floats over the last rows, so focused tiles scroll clear of it.
    [phone]: {
      marginInline: "-22px",
      paddingInline: "22px",
      scrollPaddingBottom: "140px",
    },
  },
});
/**
 * Generous collector showcase tiles so 3D deck and cube boxes scale smoothly
 * from 1..6 columns as the shelf widens, maxing out at 6 per row and staying
 * centered whether partially filled or full.
 * 6 * 410px + 5 * 52px = 2720px (< 7 * 360px + 6 * 52px = 2832px).
 */
export const grid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fit, minmax(360px, 410px))",
  justifyContent: "center",
  width: "100%",
  maxWidth: "2720px",
  marginInline: "auto",
  gap: "24px 52px",
  padding: "24px 0 52px",
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      maxWidth: "none",
      gap: "24px 16px",
      padding: "24px 0 150px",
    },
    [phoneLandscape]: {
      gridTemplateColumns: "repeat(auto-fit, minmax(220px, 320px))",
      maxWidth: "none",
      padding: "20px 0 40px",
    },
  },
});

export const deck = style({
  position: "relative",
  width: "100%",
  maxWidth: "410px",
  margin: "0 auto",
});
export const boxWrap = style({
  position: "relative",
});
export const issueButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "9px",
  height: "42px",
  padding: "0 10px 0 18px",
  borderRadius: "999px",
  background: "linear-gradient(180deg, rgba(84, 28, 25, 0.92), rgba(56, 18, 17, 0.95))",
  border: "1px solid rgba(255, 157, 143, 0.48)",
  boxShadow: "0 6px 18px rgba(0, 0, 0, 0.4), inset 0 1px 0 rgba(255, 200, 192, 0.14)",
  color: "#ffd9d2",
  fontFamily: t.font.face,
  fontSize: "17.5px",
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "background 160ms ease, border-color 160ms ease, color 160ms ease",
  selectors: {
    "&:hover": {
      background: "linear-gradient(180deg, rgba(102, 34, 30, 0.96), rgba(68, 22, 20, 0.98))",
      borderColor: "rgba(255, 175, 163, 0.7)",
      color: "#fff0ed",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
export const issueBadgeCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: "999px",
  background: "rgba(0, 0, 0, 0.42)",
  boxShadow: "inset 0 1px 2px rgba(0, 0, 0, 0.65)",
  color: "#ffe6e1",
  fontSize: t.type.xs,
  fontWeight: 700,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
});
export const issueTooltipList = style({
  margin: 0,
  paddingLeft: "17px",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  textAlign: "left",
});
export const issueTooltipItem = style({
  listStyleType: "disc",
});
export const open = style({
  appearance: "none",
  display: "block",
  width: "100%",
  padding: 0,
  border: 0,
  background: "transparent",
  color: "inherit",
  font: "inherit",
  textAlign: "left",
  cursor: "pointer",
  position: "relative",
  borderRadius: t.size.radius,
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "4px",
    },
  },
});
/** The renderer frames the box by stage width, so widening the stage scales the 3D box up cleanly.
 * The box itself stays planted on hover; only the 3D leather lid opens and the floor light warms. */
export const boxStage = style({
  display: "block",
  position: "relative",
  width: "calc(100% + 56px)",
  marginInline: "-28px",
  height: "366px",
  pointerEvents: "none",
  selectors: {
    [phone]: {
      width: "calc(100% + 24px)",
      marginInline: "-12px",
      height: "220px",
    },
  },
});
globalStyle(`${boxStage} canvas`, {
  display: "block",
  position: "absolute",
  inset: 0,
});
const shimmer = keyframes({
  "0%, 100%": { opacity: 0.28 },
  "50%": { opacity: 0.6 },
});
/** Stands in for a box while its model prepares. The words stay available to assistive technology. */
export const boxStatus = style({
  position: "absolute",
  left: "50%",
  top: "24px",
  width: "224px",
  height: "286px",
  transform: "translateX(-50%)",
  borderRadius: "16px 16px 20px 20px",
  background: "linear-gradient(160deg,#f6e9d31c,#f6e9d308 60%)",
  border: "1px solid #f6e9d31f",
  color: "transparent",
  overflow: "hidden",
  userSelect: "none",
  selectors: { [phone]: { width: "144px", height: "184px" } },
  "@media": {
    [standardMotion]: { animation: `${shimmer} 1.8s ease-in-out infinite` },
  },
});
export const caption = style({
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "14px",
  minHeight: "64px",
  marginTop: "-14px",
  padding: "0 36px",
  selectors: { [phone]: { padding: "0 6px", minHeight: "58px" } },
});
export const title = style({ minWidth: 0, flex: 1 });
export const name = style({
  margin: 0,
  fontFamily: t.font.display,
  fontWeight: 500,
  fontSize: "27px",
  lineHeight: 1.18,
  color: "#f6e9cf",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  textShadow: "0 2px 8px #000",
  selectors: { [phone]: { fontSize: "24px" } },
});
export const formatLine = style({
  margin: "4px 0 0",
  fontFamily: t.font.face,
  fontSize: "18.5px",
  color: t.color.muted,
  textShadow: "0 1px 6px #000",
  selectors: { [phone]: { fontSize: "17px" } },
});
/** Slightly smaller, single-line subtitle for cube type and card count on the shelf. */
export const cubeSubtitleLine = style({
  selectors: {
    "&&": {
      fontSize: t.type.sm,
      lineHeight: 1.35,
      whiteSpace: "nowrap",
      overflow: "hidden",
      textOverflow: "ellipsis",
    },
    [`:root[data-device="phone"] &&`]: {
      fontSize: t.type.xs,
    },
  },
});
export const play = style({
  flexShrink: 0,
  marginBottom: "6px",
});
globalStyle(`${play} > button`, {
  minHeight: 0,
  height: "42px",
  padding: "0 18px",
  fontSize: "17.5px",
});
globalStyle(`${play} > button svg`, { width: "1em", height: "1em" });
// Touch screens get a fingertip-sized Play target at any density.
globalStyle(`${play} > button`, {
  "@media": {
    "(pointer: coarse)": { minHeight: "44PX", minWidth: "44PX" },
  },
});
// Phones drop the label for room and keep a round target (except Issues, which keeps its count).
globalStyle(`:root[data-device="phone"] ${play} > button:not(${issueButton})`, {
  height: "max(62px, 44PX)",
  width: "max(62px, 44PX)",
  padding: 0,
  fontSize: 0,
  gap: 0,
  borderRadius: "50%",
});
globalStyle(`:root[data-device="phone"] ${play} > button:not(${issueButton}) svg`, {
  width: "22px",
  height: "22px",
});

export const center = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateRows: "2fr auto 3fr",
  justifyItems: "center",
  padding: "0 0 24px",
  selectors: {
    "&::before": { content: '""' },
    "&::after": { content: '""' },
  },
});
