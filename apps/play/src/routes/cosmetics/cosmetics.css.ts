import { createVar, globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  splitStageTokens as tokens,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * The unified Cosmetics and Appearance dialog, on the Play dialog's two tones:
 * the chosen item in a dark chamber, and the catalogue in the lighter pane.
 */

/** Where the chamber sits above the catalogue. A phone on its side fits both across. */
const stacked =
  "(max-width: 600px), (max-width: 820px) and (min-height: 471px)";
const short = "(max-height: 470px)";
const arrive = cssEase(m.ease.arrive);
const feedback = `${m.duration.feedback}s ${arrive}`;
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/** How an item is painted. Set per element, so one class draws every item. */
export const look = createVar();

/* Shell ------------------------------------------------------------------- */

export const modalShell = style({
  selectors: {
    "&&": {
      background: tokens.shellBg,
      borderColor: tokens.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    "&&::backdrop": {
      // Avoid live full-viewport Gaussian blur behind the 60fps 3D stage.
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      background: "rgba(6, 9, 14, 0.76)" /* token-allow: modal backdrop scrim */,
    },
    '&&[data-presentation="dialog"]': {
      width: "min(1080px, 92vw)",
      height: "min(760px, calc(100dvh - 36PX))",
      borderRadius: tokens.shellRadius,
      boxShadow: tokens.shellShadow,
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
  "@media": { [stacked]: { display: "block", overflowY: "auto" } },
});
globalStyle(`${modalShell}[data-chrome="bare"] > header`, {
  insetBlockStart: "22px",
  insetInlineEnd: "24px",
  zIndex: 5,
});
globalStyle(
  `${modalShell}[data-presentation="drawer"][data-chrome="bare"] > header`,
  {
    insetBlockStart: "14px",
    insetInlineEnd: "16px",
  },
);
// On a phone the chamber reaches the drawer's top edge, under its handle.
globalStyle(`${modalShell}[data-presentation="drawer"] > [data-dialog-body]`, {
  borderRadius: "19px 19px 0 0",
});
globalStyle(`${modalShell}[data-presentation="drawer"] > span:first-child`, {
  position: "absolute",
  zIndex: 5,
  top: 0,
});

export const modalBody = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 40%) minmax(0, 60%)",
  gridTemplateRows: "minmax(0, 1fr)",
  "@media": { [stacked]: { display: "block" } },
});

/* The chosen item's chamber ------------------------------------------------ */

export const showcaseChamber = style({
  position: "relative",
  isolation: "isolate",
  minWidth: 0,
  minHeight: 0,
  backgroundColor: tokens.showcaseBg,
  background: tokens.showcaseFallbackBg,
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      zIndex: 4,
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    // The item stays in view while the catalogue scrolls beneath it.
    [stacked]: {
      position: "sticky",
      zIndex: 3,
      top: 0,
      height: "356px",
      // Opaque, because the catalogue passes behind it.
      background: `${tokens.showcaseFallbackBg}, ${tokens.showcaseBg}`,
      selectors: {
        "&::after": {
          top: "auto",
          bottom: 0,
          left: "4px",
          right: "4px",
          width: "auto",
          height: "1px",
          background: dividerTokens.cutX,
        },
      },
    },
  },
});
export const showcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 60% 50% at 50% 50%, ${tint(t.ink.gold, 17)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});
export const splitShowcase = style({
  position: "relative",
  zIndex: 2,
  width: "100%",
  height: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
});
/** The room above the caption. Live canvases may draw past it, never over it. */
export const splitPreviewFrame = style({
  position: "relative",
  flex: "1 1 0",
  minHeight: 0,
  width: "100%",
  cursor: "grab",
  selectors: { "&:active": { cursor: "grabbing" } },
  "@media": {
    // Clear of the drawer's handle.
    [stacked]: { marginTop: "26px" },
    [short]: { marginTop: "14px" },
  },
});
export const stageTiltInner = style({
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: { "&:hover": { willChange: "transform" } },
});
globalStyle(`${splitPreviewFrame} canvas`, { cursor: "grab !important" });
globalStyle(`${splitPreviewFrame} canvas:active`, {
  cursor: "grabbing !important",
});

export const stageBottomOverlay = style({
  position: "relative",
  zIndex: 3,
  flexShrink: 0,
  width: "100%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "20px",
  padding: "0 28px 30px",
  pointerEvents: "none",
  "@media": {
    [stacked]: { padding: "0 22px 20px", gap: "14px" },
    [short]: { padding: "0 20px 16px", gap: "10px" },
  },
});
globalStyle(`${stageBottomOverlay} > *`, { pointerEvents: "auto" });
export const splitCaption = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "5px",
  maxWidth: "100%",
  textAlign: "center",
});
export const splitItemName = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${tokens.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  "@media": {
    [stacked]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
    [short]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
  },
});
/** What kind of thing it is, under its name. */
export const splitItemKind = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  "@media": { [short]: { display: "none" } },
});
/** One height for every state, so choosing an item never moves its name. */
export const stageActionRow = style({
  width: "100%",
  minHeight: t.size.control,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});
export const stageAction = style({
  selectors: { "&&": { width: "100%", minWidth: 0, paddingInline: "14px" } },
});
/** A fact rather than an action, so it is not drawn as a button. */
export const stageStatus = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  color: t.ink.secondary,
  font: `500 ${t.type.md}/1.2 ${t.font.face}`,
});
globalStyle(`${stageStatus} svg`, {
  width: "20px",
  height: "20px",
  color: t.ink.goldBright,
  strokeWidth: 2.3,
});

/** Reroll for a wear or playmat effect, in the chamber's corner. */
export const seedControls = style({
  position: "absolute",
  top: "20px",
  left: "20px",
  zIndex: 4,
});
export const seedButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  height: t.size.compactAction,
  padding: "0 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.control,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: t.chrome.selectedBorder,
      background: t.glass.elevated,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [touch]: { minHeight: TOUCH_TARGET },
    [standardMotion]: {
      transition: `border-color ${feedback}, background-color ${feedback}, color ${feedback}`,
    },
  },
});
globalStyle(`${seedButton} svg`, { width: "15px", height: "15px" });

/* The catalogue ------------------------------------------------------------- */

export const catalogPane = style({
  position: "relative",
  minHeight: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  padding: "24px 30px 0",
  backgroundColor: tokens.controlsBg,
  "@media": {
    [stacked]: { padding: "20px 22px 0" },
    [short]: { padding: "22px 24px 0", gap: "12px" },
  },
});
export const catalogHeader = style({
  display: "flex",
  alignItems: "center",
  minHeight: "38px",
  paddingInlineEnd: "44px",
  flexShrink: 0,
  "@media": { [stacked]: { minHeight: 0 } },
});
export const catalogTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
});

/** Categories, underlined like the app's other tabs, over a tapered rule. */
export const categoryRow = style([
  dividerBottom,
  {
    flexShrink: 0,
    minWidth: 0,
    display: "flex",
    alignItems: "stretch",
    // The first label lines up with the title above it.
    marginInline: "-12px",
    overflowX: "auto",
    scrollbarWidth: "none",
    selectors: { "&::-webkit-scrollbar": { display: "none" } },
  },
]);
export const categoryPills = style({
  display: "flex",
  alignItems: "stretch",
  flexShrink: 0,
});
const categoryTab = {
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: t.size.compact,
  padding: "0 12px",
  border: 0,
  borderRadius: `${t.radius.sm} ${t.radius.sm} 0 0`,
  background: "transparent",
  color: t.ink.muted,
  // Room for descenders, which a truncated label would clip.
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  whiteSpace: "nowrap",
  cursor: "pointer",
  "@media": {
    [touch]: { minHeight: `max(${t.size.compact}, ${TOUCH_TARGET})` },
    [standardMotion]: {
      transition: `color ${feedback}, background-color ${feedback}`,
    },
  },
} as const;
const categoryHover = {
  color: t.ink.goldBright,
  background: t.chrome.hover,
} as const;
export const categoryPill = style({
  ...categoryTab,
  flexShrink: 0,
  selectors: {
    "&:hover:not([aria-selected='true'])": categoryHover,
    '&[aria-selected="true"]': { color: t.ink.primary },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
  },
});
export const pillPlate = style({
  position: "absolute",
  insetInline: "8px",
  bottom: 0,
  height: "2px",
  borderRadius: t.radius.pill,
  background: `linear-gradient(90deg, ${tint(t.ink.gold, 35)}, ${t.ink.goldBright} 50%, ${tint(t.ink.gold, 35)})`,
  boxShadow: `0 0 12px ${tint(t.ink.gold, 55)}`,
  pointerEvents: "none",
});
export const pillLabel = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
  maxWidth: "100%",
  whiteSpace: "nowrap",
});
export const effectsLabel = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const categoryDivider = style({
  alignSelf: "center",
  width: "1px",
  height: "20px",
  marginInline: "6px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});
export const effectsTrigger = style({
  ...categoryTab,
  flex: "0 1 auto",
  minWidth: 0,
  selectors: {
    "&:hover": categoryHover,
    '&[data-active="true"]': { color: t.ink.primary },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
  },
});
globalStyle(`${effectsTrigger} svg`, {
  width: "16px",
  height: "16px",
  flexShrink: 0,
});

export const filterRow = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
});
export const searchWrap = style({
  flex: "1 1 200px",
  maxWidth: "300px",
  minWidth: 0,
});

export const splitGallery = style({
  flex: "1 1 0",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  "@media": { [stacked]: { flex: "none", overflow: "visible" } },
});

/* Gallery */
export const grid = style({
  flex: "1 1 0",
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  alignItems: "stretch",
  alignContent: "start",
  gap: "12px",
  // The focus ring needs room inside the scroller's edge.
  margin: "0 -10px 0 -4px",
  padding: "4px 10px 24px 4px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  "@media": {
    [stacked]: {
      flex: "none",
      margin: 0,
      padding: "0 0 24px",
      overflowY: "visible",
      gridTemplateColumns: "repeat(auto-fill, minmax(140px, 1fr))",
    },
  },
});
export const gridItem = style({
  display: "flex",
  minWidth: 0,
  height: "100%",
});
/** One recessed well per item, with the item standing straight in it. */
export const cosmeticTile = style({
  selectors: {
    "&&": {
      height: "100%",
      padding: "10px 10px 12px",
      gap: "6px",
      borderRadius: t.radius.lg,
      borderColor: tokens.paneDivider,
      backgroundColor: t.glass.recessed,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: "none",
      color: t.ink.primary,
    },
    '&&:hover:not([aria-pressed="true"])': {
      borderColor: t.color.formEdge,
      backgroundColor: t.chrome.hover,
    },
    '&&[aria-pressed="true"]': {
      borderColor: tint(t.ink.gold, 46),
      background: `radial-gradient(ellipse 84% 62% at 50% 42%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 3)}), ${t.glass.recessed}`,
    },
  },
});
export const cosmeticTileArtBox = style({
  selectors: {
    "&&": {
      aspectRatio: "4 / 3.55",
      padding: "2px",
      border: 0,
      borderRadius: 0,
      backgroundColor: "transparent",
    },
  },
});
export const cosmeticTileArtBoxCompact = style({
  selectors: {
    "&&": {
      aspectRatio: "1 / 0.82",
    },
  },
});
export const cosmeticTileArtBoxWide = style({
  selectors: {
    "&&": {
      aspectRatio: "16 / 10",
    },
  },
});
export const tileBody = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "3px",
  width: "100%",
  textAlign: "center",
});
export const tileName = style({
  maxWidth: "100%",
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  overflowWrap: "break-word",
  textWrap: "balance",
  color: t.ink.primary,
});
export const tilePrice = style({
  color: t.ink.gold,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
/** The tick on the active deck default. */
export const tick = style({
  position: "absolute",
  top: 0,
  right: 0,
  zIndex: 2,
  display: "grid",
  placeItems: "center",
  width: "26px",
  height: "26px",
  borderRadius: t.radius.pill,
  background: t.ink.goldBright,
  color: t.ink.inverse,
});
globalStyle(`${tick} svg`, { width: "15px", height: "15px", strokeWidth: 2.8 });
export const empty = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  minHeight: "210px",
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  selectors: {
    "&::before": { content: '""', flex: "2 1 0" },
    "&::after": { content: '""', flex: "3 1 0" },
  },
});
export const ownedFooter = style({
  gridColumn: "1 / -1",
  flexShrink: 0,
  paddingBlock: "20px 8px",
  display: "flex",
  justifyContent: "center",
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
  border: `1px dashed ${tint(t.ink.ivory, 26)}`,
  background: tint(t.ink.ivory, 2),
  color: t.ink.quiet,
});
globalStyle(`${blank} svg`, { width: "34%", height: "34%", strokeWidth: 1.1 });

/** Live 3D wear preview frame for card & sleeve condition effects (transparent, no inner box). */
export const wearFrame = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "5 / 7",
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
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "16 / 10",
  margin: "20% 0",
  overflow: "hidden",
});
export const playmatCanvas = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "contain",
});

/** Studio 3D cosmetic render frame (sleeves, card backs, polyhedral dice sets, featured playmats). */
export const renderFrame = style({
  display: "block",
  width: "100%",
  aspectRatio: "4 / 3",
  borderRadius: t.radius.md,
  overflow: "hidden",
  border: `1px solid ${t.color.formEdge}`,
  background: "radial-gradient(circle at 50% 42%, #151d2a, #090d14 86%)",
  boxShadow: t.shadow.card,
  selectors: {
    '&[data-kind="playmat"]': {
      aspectRatio: "16 / 10",
    },
    '&[data-size="preview"]': {
      width: "100%",
      height: "auto",
      maxHeight: "268px",
      borderRadius: t.radius.lg,
      borderColor: tint(t.ink.gold, 28),
      boxShadow: t.shadow.panel,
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
  position: "absolute",
  top: "50%",
  left: 0,
  width: "100%",
  height: "100%",
  transform: "translateY(-50%)",
  display: "grid",
  placeItems: "center",
});

export const sleeveTileFrame = style({
  display: "grid",
  placeItems: "center",
  width: "100%",
  aspectRatio: "5 / 7",
  overflow: "hidden",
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
    borderRadius: t.radius.sm,
  },
);
globalStyle(`${cosmeticTileArtBox} ${diceTileFrame}`, {
  height: "100%",
  width: "auto",
  maxWidth: "100%",
  aspectRatio: "1 / 1",
});
globalStyle(`${cosmeticTileArtBox} ${playmatFrame}`, {
  width: "100% !important",
  height: "auto !important",
  aspectRatio: "16 / 10",
  margin: 0,
  borderRadius: t.radius.sm,
});
globalStyle(`${cosmeticTileArtBox} ${blank}[data-kind="playmat"]`, {
  width: "100% !important",
  height: "auto !important",
  aspectRatio: "16 / 10",
  borderRadius: t.radius.sm,
});

/* Preview stage */
export const stage = style({
  position: "relative",
  flex: "none",
  display: "grid",
  placeItems: "center",
  width: "100%",
  height: "100%",
});
/** The soft pool of light the previewed item stands in. */
export const floor = style({
  position: "absolute",
  insetInline: "6%",
  bottom: "4%",
  height: "26%",
  borderRadius: "50%",
  background: `radial-gradient(closest-side, ${tint(t.ink.gold, 10)}, transparent)`,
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
