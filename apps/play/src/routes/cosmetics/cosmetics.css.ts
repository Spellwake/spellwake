import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * Shared styling for the unified Split Stage Cosmetics modal and the legacy
 * Deck Builder AppearanceDialog.
 */
const STACKED = "picker (inline-size < 46rem)";
const arrive = cssEase(m.ease.arrive);
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/** How an item is painted. Set per element, so one class draws every item. */
export const look = createVar();

/* Unified Titled Split-Stage Cosmetics Modal ------------------------------- */

export const modalShell = style({
  background: "#191d27",
  borderColor: "rgba(255, 255, 255, 0.11)",
  selectors: {
    '&&:not([data-presentation="drawer"])': {
      width: "min(1060px, 92vw)",
      minWidth: "min(760px, 92vw)",
      height: "min(700px, calc(100dvh - 36PX))",
    },
    '&&[data-presentation="drawer"]': {
      width: "100%",
      height: "min(92dvh, 760PX)",
    },
  },
});
globalStyle(`${modalShell} > [data-dialog-body]`, {
  padding: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  "@media": {
    "(max-width: 820px)": {
      overflowY: "auto",
    },
  },
});
globalStyle(`${modalShell}[data-chrome="bare"] > header`, {
  insetBlockStart: "22px",
  insetInlineEnd: "24px",
  zIndex: 4,
});
globalStyle(
  `${modalShell}[data-presentation="drawer"][data-chrome="bare"] > header`,
  {
    insetBlockStart: "14px",
    insetInlineEnd: "16px",
  },
);
export const modalBody = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 41%) minmax(0, 59%)",
  "@media": {
    "(max-width: 820px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: 0,
    },
  },
});
export const showcaseChamber = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  backgroundColor: "#10131a",
  background:
    "radial-gradient(120% 85% at 50% 34%, rgba(28, 35, 50, 0.72) 0%, rgba(16, 19, 26, 0.96) 68%, rgba(11, 13, 19, 0.99) 100%)",
  borderRight: "1px solid rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  "@media": {
    "(max-width: 820px)": {
      borderRight: 0,
      borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
      paddingBlock: "8px",
    },
  },
});
export const showcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  width: "220px",
  height: "280px",
  borderRadius: "28px",
  background:
    "radial-gradient(circle, rgba(215, 183, 124, 0.16) 0%, rgba(168, 86, 62, 0.07) 48%, transparent 74%)",
  filter: "blur(26px)",
  pointerEvents: "none",
});
export const stageTiltInner = style({
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  transform:
    "perspective(840px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  willChange: "transform",
});
export const catalogPane = style({
  position: "relative",
  height: "100%",
  minHeight: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "24px 28px 18px",
  boxSizing: "border-box",
  backgroundColor: "#191d27",
  "@media": {
    "(max-width: 820px)": {
      height: "auto",
      padding: "18px 18px 20px",
    },
  },
});
export const catalogHeader = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "42px",
  paddingInlineEnd: "44px",
  flexShrink: 0,
});
export const catalogTitle = style({
  margin: 0,
  font: `500 34px/1.12 ${shellTokens.serif}`,
  letterSpacing: "-0.015em",
  color: shellTokens.ink,
  "@media": {
    "(max-width: 820px)": {
      fontSize: "28px",
    },
  },
});

/* Legacy Split Stage Appearance Dialog (Deck Builder) ---------------------- */

export const splitShell = style({
  selectors: {
    '&&:not([data-presentation="drawer"])': {
      width: "min(1040px, 92vw)",
      minWidth: "740px",
    },
  },
});
globalStyle(`${splitShell} [data-dialog-body] > div`, {
  gridTemplateColumns: "minmax(0, 41%) minmax(0, 59%)",
  height: "620px",
  minHeight: "620px",
  "@media": {
    "(max-width: 820px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: "auto",
    },
  },
});
export const splitShowcase = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
  height: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  "@media": {
    "(max-width: 820px)": {
      height: "280px",
    },
  },
});
export const splitPreviewFrame = style({
  position: "absolute",
  inset: 0,
  boxSizing: "border-box",
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
  cursor: "grab",
  selectors: {
    "&:active": {
      cursor: "grabbing",
    },
  },
});
export const stageBottomOverlay = style({
  position: "relative",
  zIndex: 3,
  width: "100%",
  padding: "20px 24px 22px",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "12px",
  pointerEvents: "none",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: "6px -16px 0 -16px",
      zIndex: -1,
      pointerEvents: "none",
      background:
        "radial-gradient(72% 84% at 50% 74%, rgba(16, 19, 26, 0.5) 0%, rgba(16, 19, 26, 0.22) 56%, transparent 100%)",
      backdropFilter: "blur(16px) saturate(1.06)",
      WebkitBackdropFilter: "blur(16px) saturate(1.06)",
      WebkitMaskImage:
        "radial-gradient(74% 82% at 50% 74%, #000 42%, rgba(0, 0, 0, 0.55) 68%, transparent 100%)",
      maskImage:
        "radial-gradient(74% 82% at 50% 74%, #000 42%, rgba(0, 0, 0, 0.55) 68%, transparent 100%)",
    },
  },
  "@media": {
    "(max-width: 820px)": {
      padding: "14px 16px 16px",
      gap: "8px",
    },
  },
});
globalStyle(`${stageBottomOverlay} > *`, {
  pointerEvents: "auto",
});
globalStyle(`${splitPreviewFrame} > div > span`, {
  height: "100%",
});
globalStyle(`${splitPreviewFrame} > span`, {
  height: "100%",
});
globalStyle(`${splitPreviewFrame} canvas`, {
  cursor: "grab !important",
});
globalStyle(`${splitPreviewFrame} canvas:active`, {
  cursor: "grabbing !important",
});
export const splitCaption = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "5px",
  maxWidth: "320px",
  textAlign: "center",
});
export const splitItemName = style({
  margin: 0,
  minHeight: "22px",
  font: `500 18px/1.25 ${shellTokens.serif}`,
  color: "#fff3d2",
});
export const splitItemSub = style({
  margin: 0,
  font: `400 13.5px/1.4 ${shellTokens.sans}`,
  color: "rgba(210, 206, 196, 0.68)",
});
export const stageActionRow = style({
  width: "100%",
  marginTop: "2px",
  display: "flex",
  justifyContent: "center",
});
const stagePillBase = {
  boxSizing: "border-box" as const,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minWidth: "184px",
  height: "42px",
  padding: "0 22px",
  borderRadius: "999px",
  font: `500 14.5px/1 ${shellTokens.sans}`,
} as const;
export const stageActionButton = style({
  ...stagePillBase,
  appearance: "none",
  border: "1px solid #efe9d8",
  backgroundColor: "#efe9d8",
  color: "#111113",
  fontWeight: 600,
  cursor: "pointer",
  transition: "background-color 140ms ease, border-color 140ms ease, opacity 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: "#f7f2e6",
      borderColor: "#f7f2e6",
    },
    "&:disabled": {
      opacity: 0.72,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});
export const stageBuyButton = style({
  selectors: {
    "&&": {
      minWidth: "184px",
      minHeight: "42px",
      height: "42px",
      padding: "0 22px",
      borderRadius: "999px",
      fontSize: "14.5px",
    },
  },
});
export const defaultStatus = style({
  ...stagePillBase,
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(255, 255, 255, 0.035)",
  color: "rgba(238, 231, 219, 0.82)",
});
globalStyle(`${defaultStatus} svg`, {
  width: "15px",
  height: "15px",
  color: "#f2deb0",
  strokeWidth: 2.3,
});
export const stageStatusPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "38px",
  padding: "0 18px",
  borderRadius: "999px",
  border: "1px solid rgba(242, 222, 176, 0.34)",
  background: "rgba(38, 33, 24, 0.56)",
  color: "#f2deb0",
  font: `500 13px/1 ${shellTokens.sans}`,
});
export const splitBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "4px 10px",
  borderRadius: "999px",
  background: "rgba(16, 20, 29, 0.76)",
  border: "1px solid rgba(242, 222, 176, 0.36)",
  backdropFilter: "blur(8px)",
  color: "#f2deb0",
  font: `500 12px/1 ${shellTokens.sans}`,
  letterSpacing: "0.02em",
});
export const splitPane = style({
  position: "relative",
  height: "100%",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "24px 26px 20px",
  boxSizing: "border-box",
});
export const splitHeader = style({
  flexShrink: 0,
  paddingRight: "42px",
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});
export const splitHeading = style({
  margin: 0,
  font: `500 24px/1.15 ${shellTokens.serif}`,
  color: "#f4eee2",
});
export const splitSubheading = style({
  margin: 0,
  font: `400 14px/1.3 ${shellTokens.sans}`,
  color: "rgba(210, 206, 196, 0.62)",
});

/* Unified Cosmetics Category + Filter Controls ----------------------------- */

export const categoryRow = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexWrap: "wrap",
});
export const categoryPills = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexWrap: "wrap",
});
export const categoryPill = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "40px",
  padding: "0 17px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "rgba(255, 255, 255, 0.03)",
  color: "rgba(226, 224, 214, 0.8)",
  font: `500 15px/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 150ms ease, background-color 150ms ease, border-color 150ms ease",
  selectors: {
    "&:hover:not([aria-selected='true'])": {
      color: "#f2deb0",
      borderColor: "rgba(242, 222, 176, 0.35)",
      background: "rgba(242, 200, 117, 0.06)",
    },
    '&[aria-selected="true"]': {
      color: "#fff3d2",
      borderColor: "transparent",
    },
    "&:focus-visible": focus,
  },
});
export const pillPlate = style({
  position: "absolute",
  inset: -1,
  zIndex: 0,
  borderRadius: "999px",
  background:
    "linear-gradient(180deg, rgba(246, 233, 211, 0.18), rgba(214, 184, 124, 0.1))",
  boxShadow: "inset 0 0 0 1px rgba(242, 222, 176, 0.56)",
  pointerEvents: "none",
});
export const pillLabel = style({
  position: "relative",
  zIndex: 1,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
});
export const categoryDivider = style({
  width: "1px",
  height: "22px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});
export const effectsTrigger = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minHeight: "40px",
  padding: "0 16px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "rgba(255, 255, 255, 0.03)",
  color: "rgba(226, 224, 214, 0.82)",
  font: `500 15px/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 150ms ease, background-color 150ms ease, border-color 150ms ease",
  selectors: {
    "&:hover": {
      color: "#f2deb0",
      borderColor: "rgba(242, 222, 176, 0.35)",
      background: "rgba(242, 200, 117, 0.06)",
    },
    '&[data-active="true"]': {
      color: "#fff3d2",
      borderColor: "transparent",
    },
    "&:focus-visible": focus,
  },
});
globalStyle(`${effectsTrigger} svg`, {
  width: "16px",
  height: "16px",
  opacity: 0.78,
});

export const filterRow = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
  flexWrap: "wrap",
});
export const filterToggle = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  padding: "3px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "rgba(12, 15, 22, 0.68)",
  flexShrink: 0,
});
export const filterTab = style({
  position: "relative",
  appearance: "none",
  minHeight: "36px",
  padding: "0 20px",
  border: "1px solid transparent",
  borderRadius: "999px",
  background: "transparent",
  color: "rgba(226, 224, 214, 0.72)",
  font: `500 14.5px/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 150ms ease",
  selectors: {
    "&:hover:not([aria-selected='true'])": {
      color: "#f2deb0",
    },
    '&[aria-selected="true"]': {
      color: "#fff3d2",
    },
    "&:focus-visible": focus,
  },
});
export const searchWrap = style({
  flex: "1 1 200px",
  maxWidth: "300px",
  minWidth: "160px",
});

export const splitTabs = style({
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
  paddingBottom: "14px",
  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
});
export const splitTab = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  minHeight: "34px",
  padding: "0 12px",
  border: 0,
  borderRadius: "8px",
  background: "rgba(255, 255, 255, 0.035)",
  color: "rgba(226, 224, 214, 0.72)",
  font: `500 14px/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 160ms ease, background-color 160ms ease",
  selectors: {
    "&:hover:not([aria-selected='true'])": {
      color: "#f2deb0",
      background: "rgba(242, 200, 117, 0.08)",
    },
    '&[aria-selected="true"]': {
      color: "#fff3d2",
    },
    "&:focus-visible": focus,
  },
});
export const splitTabPlate = style({
  position: "absolute",
  inset: 0,
  borderRadius: "8px",
  background:
    "linear-gradient(180deg, rgba(246, 233, 211, 0.16), rgba(214, 184, 124, 0.09))",
  boxShadow: "inset 0 0 0 1px rgba(242, 222, 176, 0.48)",
  pointerEvents: "none",
});
export const splitTabInner = style({
  position: "relative",
  zIndex: 1,
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
});
globalStyle(`${splitTabInner} svg`, {
  width: "15px",
  height: "15px",
  flexShrink: 0,
});
export const splitGallery = style({
  flex: "1 1 0",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  "@media": {
    "(max-width: 820px)": {
      flex: "none",
      overflow: "visible",
    },
  },
});
export const splitFooter = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    justifyContent: "flex-end",
    paddingTop: "12px",
  },
]);

/* Gallery */
export const grid = style({
  flex: "1 1 0",
  minHeight: "210px",
  overflowY: "auto",
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  alignContent: "start",
  gap: "12px",
  padding: "2px 4px 10px 2px",
  scrollbarWidth: "thin",
  scrollbarColor: "#8d8168 transparent",
  "@media": {
    "(max-width: 820px)": {
      flex: "none",
      minHeight: 0,
      overflowY: "visible",
      gridTemplateColumns: "repeat(auto-fill, minmax(140px, 1fr))",
    },
  },
});
export const cosmeticTile = style({
  padding: "10px",
  gap: "8px",
  borderRadius: "12px",
  height: "100%",
});
export const cosmeticTileArtBox = style({
  aspectRatio: "4 / 4.2",
  padding: "10px",
  borderRadius: "9px",
});
export const tileBody = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "2px",
  width: "100%",
  textAlign: "center",
});
export const tileName = style({
  maxWidth: "100%",
  fontSize: "13px",
  fontWeight: 500,
  lineHeight: 1.25,
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  whiteSpace: "normal",
  overflowWrap: "break-word",
  color: "#eee7db",
});
export const tilePrice = style({
  fontSize: "12px",
  color: "rgba(233, 220, 192, 0.74)",
});
/** The tick on the active deck default. */
export const tick = style({
  position: "absolute",
  top: "7px",
  right: "7px",
  zIndex: 2,
  display: "grid",
  placeItems: "center",
  width: "22px",
  height: "22px",
  borderRadius: "50%",
  background: "#f2deb0",
  color: "#1c1508",
  boxShadow: "0 2px 6px #00000080",
});
globalStyle(`${tick} svg`, { width: "14px", height: "14px", strokeWidth: 2.8 });
export const empty = style({
  flex: 1,
  display: "grid",
  placeItems: "center",
  minHeight: "210px",
  margin: 0,
  font: `italic 18px/1.3 ${shellTokens.serif}`,
  color: "rgba(216, 205, 185, 0.72)",
});

/* How each kind of item is drawn, in a tile and in the preview. */
const sheen =
  "linear-gradient(135deg, #ffffff24, transparent 34%, transparent 66%, #00000038)";
export const card = style({
  display: "block",
  width: "100%",
  aspectRatio: "5 / 7",
  borderRadius: "7% / 5%",
  border: "1px solid #ffffff38",
  background: `${sheen}, ${look}`,
  backgroundSize: "cover",
  backgroundPosition: "center",
  boxShadow: "0 6px 18px #00000080",
});
export const die = style({
  position: "relative",
  display: "block",
  width: "62%",
  aspectRatio: "1",
  margin: "19% 0",
  borderRadius: "20%",
  border: "1px solid #ffffff40",
  background: `${sheen}, ${look}`,
  boxShadow: "0 8px 20px #00000099, inset 0 -6px 12px #00000040",
});
export const pip = style({
  position: "absolute",
  width: "16%",
  height: "16%",
  borderRadius: "50%",
  background: "#dcdcdc",
  // Dark on a light die and light on a dark one, whatever it is painted with.
  mixBlendMode: "difference",
  transform: "translate(-50%, -50%)",
});
export const mat = style({
  display: "block",
  width: "100%",
  aspectRatio: "16 / 10",
  margin: "20% 0",
  borderRadius: "5%",
  border: "1px solid #ffffff38",
  background: `${sheen}, ${look}`,
  backgroundSize: "cover",
  backgroundPosition: "center",
  boxShadow: "0 6px 18px #00000080",
});
/** A choice with nothing to draw: None, or an item whose artwork the source lacks. */
export const blank = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "5 / 7",
  borderRadius: "7% / 5%",
  border: "1px solid #ffffff2e",
  background: "linear-gradient(160deg,#141c26,#0b1118)",
  color: "#8f8a7c",
});
globalStyle(`${blank} svg`, { width: "34%", height: "34%", strokeWidth: 1.1 });

/** Live procedural wear preview frame for card & sleeve condition effects. */
export const wearFrame = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "5 / 7",
  borderRadius: "7% / 5%",
  border: "1px solid #ffffff2e",
  background: "radial-gradient(circle at 50% 45%, #1c2430, #0d1219 78%)",
  boxShadow: "0 6px 18px #00000080",
  overflow: "hidden",
});
export const wearCanvas = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "contain",
});

/** Crisp 16:10 playmat frame with custom merrowed or saddle-stitched edges (no surface sheen). */
export const playmatFrame = style({
  display: "block",
  width: "100%",
  aspectRatio: "16 / 10",
  margin: "20% 0",
  borderRadius: "5%",
  overflow: "hidden",
  background: "#10141a",
  boxShadow: "0 6px 18px #00000080, inset 0 0 0 1px #ffffff1a",
});
export const playmatCanvas = style({
  display: "block",
  width: "100%",
  height: "100%",
});

/** Studio 3D cosmetic render frame (sleeves, card backs, polyhedral dice sets, featured playmats). */
export const renderFrame = style({
  display: "block",
  width: "100%",
  aspectRatio: "4 / 3",
  borderRadius: "9px",
  overflow: "hidden",
  border: "1px solid rgba(255, 255, 255, 0.16)",
  background: "radial-gradient(circle at 50% 42%, #151d2a, #090d14 86%)",
  boxShadow: "0 8px 22px rgba(0, 0, 0, 0.55)",
  selectors: {
    '&[data-kind="playmat"]': {
      aspectRatio: "16 / 10",
    },
    '&[data-size="preview"]': {
      width: "100%",
      height: "auto",
      maxHeight: "268px",
      borderRadius: "12px",
      borderColor: "rgba(242, 222, 176, 0.28)",
      boxShadow: "0 14px 36px rgba(0, 0, 0, 0.68)",
    },
  },
});

export const renderImage = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "contain",
});

export const renderStage = style({
  width: "92%",
  height: "272px",
  display: "grid",
  placeItems: "center",
});

export const sleeve3dStage = style({
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  "@container": { [STACKED]: { height: "132px" } },
});

export const sleeveTileFrame = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "5 / 7",
  borderRadius: "7% / 5%",
  overflow: "hidden",
  boxShadow: "0 6px 18px #00000080",
});

export const diceTileFrame = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "1 / 1",
  overflow: "hidden",
});

export const sleeveTileCanvas = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "contain",
});

globalStyle(
  `${cosmeticTileArtBox} ${card}, ${cosmeticTileArtBox} ${blank}, ${cosmeticTileArtBox} ${wearFrame}, ${cosmeticTileArtBox} ${sleeveTileFrame}`,
  {
    height: "100%",
    width: "auto",
    aspectRatio: "5 / 7",
    borderRadius: "7px",
  },
);
globalStyle(`${cosmeticTileArtBox} ${diceTileFrame}`, {
  width: "100%",
  height: "auto",
  aspectRatio: "1 / 1",
});
globalStyle(`${cosmeticTileArtBox} ${playmatFrame}`, {
  width: "100% !important",
  height: "auto !important",
  aspectRatio: "16 / 10",
  margin: 0,
  borderRadius: "5px",
});
globalStyle(`${cosmeticTileArtBox} ${blank}[data-kind="playmat"]`, {
  width: "100% !important",
  height: "auto !important",
  aspectRatio: "16 / 10",
  borderRadius: "5px",
});

/* Preview stage */
export const stage = style({
  position: "relative",
  flex: "none",
  display: "grid",
  placeItems: "center",
  width: "100%",
  height: "100%",
  "@container": { [STACKED]: { width: "150px", height: "132px" } },
});
/** The soft pool of light the previewed item stands in. */
export const floor = style({
  position: "absolute",
  insetInline: "6%",
  bottom: "4%",
  height: "26%",
  borderRadius: "50%",
  background: "radial-gradient(closest-side, #5d7fb226, transparent)",
  pointerEvents: "none",
});
export const shown = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: "100%",
  height: "100%",
});
/** Three sleeves, fanned. The outer two open from behind the middle one. */
export const fan = style({
  position: "relative",
  width: "34%",
  aspectRatio: "5 / 7",
});
const spread = keyframes({ from: { transform: "rotate(0deg) translateX(0)" } });
export const fanned = style({
  position: "absolute",
  inset: 0,
  transformOrigin: "50% 120%",
  selectors: {
    '&[data-side="left"]': { transform: "rotate(-12deg) translateX(-58%)" },
    '&[data-side="right"]': { transform: "rotate(12deg) translateX(58%)" },
  },
  "@media": {
    [standardMotion]: {
      animation: `${spread} ${m.duration.hero * 0.7}s ${arrive} both`,
    },
  },
});
export const single = style({ width: "42%" });
export const bigDie = style({ width: "44%" });
export const bigMat = style({ width: "88%" });

/** A lettered action of the dialog footer (legacy AppearanceDialog). */
export const action = style({
  selectors: { "&&": { minHeight: "48px", padding: "0 28px" } },
  "@media": {
    [touch]: {
      selectors: { "&&": { minHeight: `max(48px, ${TOUCH_TARGET})` } },
    },
  },
});

/** Discreet top-right reroll control over a wear or playmat effect preview. */
export const seedControls = style({
  position: "absolute",
  top: "14px",
  right: "14px",
  zIndex: 4,
});
export const seedButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  height: "28px",
  padding: "0 10px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  background: "rgba(14, 17, 24, 0.56)",
  backdropFilter: "blur(8px)",
  color: "rgba(246, 242, 232, 0.72)",
  fontSize: "12px",
  fontWeight: 500,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(239, 233, 216, 0.38)",
      background: "rgba(20, 24, 34, 0.78)",
      color: "#f6f2e8",
    },
    "&:focus-visible": focus,
  },
});
globalStyle(`${seedButton} svg`, { width: "12px", height: "12px", opacity: 0.85 });

export const ownedFooter = style({
  gridColumn: "1 / -1",
  marginTop: "36px",
  paddingBottom: "22px",
  display: "flex",
  justifyContent: "center",
});
export const browseAllButton = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  height: "44px",
  padding: "0 24px",
  borderRadius: "999px",
  border: "1px solid rgba(242, 222, 176, 0.36)",
  background:
    "linear-gradient(180deg, rgba(242, 222, 176, 0.12) 0%, rgba(212, 179, 106, 0.06) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 246, 222, 0.2), 0 8px 22px rgba(0, 0, 0, 0.34), 0 0 18px rgba(212, 179, 106, 0.08)",
  color: "#fff3d2",
  font: `600 14px/1 ${shellTokens.sans}`,
  letterSpacing: "0.01em",
  cursor: "pointer",
  transition:
    "transform 180ms cubic-bezier(0.22, 1, 0.36, 1), border-color 180ms ease, background 180ms ease, box-shadow 200ms ease, color 160ms ease",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      zIndex: -1,
      borderRadius: "inherit",
      pointerEvents: "none",
      opacity: 0,
      background:
        "radial-gradient(150px circle at var(--spot-x, 50%) var(--spot-y, 50%), rgba(248, 214, 128, 0.36), rgba(218, 176, 86, 0.12) 45%, transparent 74%)",
      transition: "opacity 180ms ease",
    },
    "&:hover::before": {
      opacity: 1,
    },
    "&:hover": {
      transform: "translateY(-1px)",
      borderColor: "rgba(247, 226, 174, 0.72)",
      background:
        "linear-gradient(180deg, rgba(245, 226, 182, 0.18) 0%, rgba(212, 179, 106, 0.1) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.32), 0 12px 28px rgba(0, 0, 0, 0.42), 0 0 26px rgba(232, 194, 108, 0.24)",
      color: "#fff8e6",
    },
    "&:active": {
      transform: "translateY(0)",
    },
    "&:focus-visible": focus,
  },
});
export const browseAllArrow = style({
  width: "15px",
  height: "15px",
  color: "#f2deb0",
  flexShrink: 0,
  transition: "transform 200ms cubic-bezier(0.22, 1, 0.36, 1)",
});
globalStyle(`${browseAllButton}:hover ${browseAllArrow}`, {
  transform: "translate3d(3px, 0, 0)",
});
