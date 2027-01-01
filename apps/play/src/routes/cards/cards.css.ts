import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { inspectorSettle } from "../../components/stage/split-stage.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * Collection Cards: a gallery beside a two-tone inspector. The chosen card
 * stands in the dark chamber, and its printings sit in the lighter pane below.
 * The compact frame (phones and upright tablets) opens the same inspector in a
 * dialog instead.
 */
const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const phoneLandscape =
  ':root[data-device="phone"][data-orientation="landscape"] &';
/** A dialog on a phone held sideways. */
const short = "(min-width: 641px) and (max-height: 470px)";
const arrive = cssEase(m.ease.arrive);
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
} as const;
const hairline = {
  content: '""',
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  height: "1px",
  background: dividerTokens.cutX,
  pointerEvents: "none",
} as const;
/** A recessed card for lists and facts. */
const well = {
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
} as const;
/** Toolbar breakpoints by the gallery's own width, in design pixels as rem. */
const TOOLBAR_TWO_ROWS = "cards (inline-size < 46rem)";

export const toolbar = style({
  position: "relative",
  zIndex: 2,
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
});
export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": { [TOOLBAR_TWO_ROWS]: { flex: "1 1 100%", maxWidth: "none" } },
});
globalStyle(`${search} > div > div`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: t.radius.md,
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
  boxShadow: "none",
});
export const toolbarSpacer = style({
  flex: "1 1 0",
  minWidth: "4px",
  "@container": { [TOOLBAR_TWO_ROWS]: { display: "none" } },
});
export const sortWrap = style({
  width: t.size.toolbarSelectLg,
  flexShrink: 0,
  "@container": { [TOOLBAR_TWO_ROWS]: { flex: "1 1 160px", width: "auto" } },
});
export const toolbarAction = style({
  height: "48px",
  minHeight: "48px",
  whiteSpace: "nowrap",
  flexShrink: 0,
  selectors: {
    "&&": { minWidth: t.size.toolbarAction },
  },
  "@container": {
    [TOOLBAR_TWO_ROWS]: {
      flex: "1 1 160px",
      selectors: { "&&": { minWidth: 0 } },
    },
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
globalStyle(`:where(${toolbar}) > *`, { minWidth: 0 });

/** The Filters trigger: a quiet smoked-glass capsule. */
export const filtersButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minBlockSize: "48px",
  padding: "0 16px",
  border: `1px solid ${t.glass.border}`,
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: tint(t.ink.ivory, 26),
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
    '&[aria-expanded="true"]': {
      borderColor: t.chrome.selectedBorder,
      color: t.ink.primary,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
export const chevron = style({ width: "16px", height: "16px", flexShrink: 0 });
export const filtersCount = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.recessed,
  color: t.ink.secondary,
  fontSize: t.type.xs,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  selectors: {
    [`${filtersButton}[aria-expanded="true"] &`]: {
      backgroundColor: t.glass.border,
      color: t.ink.primary,
    },
  },
});

export const chips = style({
  flexShrink: 0,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "14px 18px",
  selectors: {
    [phone]: {
      flexWrap: "nowrap",
      overflowX: "auto",
      scrollbarWidth: "none",
      marginInline: "-22px",
      paddingInline: "22px",
    },
  },
});
export const clearFilters = style({
  appearance: "none",
  marginLeft: "auto",
  padding: "6px 2px",
  border: 0,
  background: "none",
  color: t.ink.gold,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  textDecoration: "underline",
  textUnderlineOffset: "4px",
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: { "&:focus-visible": focus },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});

/** Fixed tiles: wider windows gain columns instead of stretching the cards. */
export const grid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(232px, 1fr))",
  gap: "26px 22px",
  padding: "10px 8px 48px",
  listStyle: "none",
  margin: 0,
  selectors: {
    [compact]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(196px, 1fr))",
    },
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      gap: "20px 14px",
      padding: "10px 4px 140px",
    },
    [phoneLandscape]: {
      gridTemplateColumns: "repeat(auto-fill, minmax(164px, 1fr))",
      padding: "10px 4px 40px",
    },
  },
});

/** One card: its face, its total count and caption, as one keyboard target. */
export const tile = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  alignItems: "stretch",
  gap: "10px",
  width: "100%",
  padding: 0,
  border: 0,
  background: "none",
  color: t.ink.primary,
  textAlign: "left",
  cursor: "grab",
  selectors: {
    "&:active": { cursor: "grabbing" },
    "&:focus-visible": { outline: "none" },
  },
});
export const tileFace = style({
  position: "relative",
  display: "block",
  padding: 0,
  borderRadius: "5.5% / 4%",
  border: "2px solid transparent",
  transform:
    "perspective(780px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  selectors: {
    [`${tile}:hover &`]: {
      willChange: "transform",
    },
    [`${tile}[aria-pressed="true"] &`]: {
      borderColor: t.ink.ivory,
      boxShadow: `0 0 28px ${tint(t.ink.gold, 20)}`,
    },
    [`${tile}:focus-visible &`]: {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
      willChange: "transform",
    },
  },
  "@media": {
    // Motion only where the person has not asked for less.
    [standardMotion]: {
      transition: `border-color ${m.duration.settle}s ${arrive}, transform 160ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow ${m.duration.settle}s ${arrive}`,
    },
  },
});
export const count = style({
  position: "absolute",
  right: "-4px",
  bottom: "-6px",
  minWidth: "44px",
  padding: "6px 11px",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.ivory, 30)}`,
  background: stage.showcaseBg,
  color: t.ink.primary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "center",
  boxShadow: t.shadow.card,
});
export const caption = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  paddingInline: "10px",
});
export const name = style({
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.28 ${t.font.display}`,
  letterSpacing: "-0.005em",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const oracleSubtitle = style({
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
/** Top-right sparkle notification dot for newly acquired cards in the grid. */
export const newCardDot = style({
  top: "-3px",
  right: "-3px",
  zIndex: 4,
});

/** A card face, at the printed proportions. */
export const face = style({
  position: "relative",
  display: "block",
  width: "100%",
  aspectRatio: "63 / 88",
  borderRadius: "4.6% / 3.3%",
  overflow: "hidden",
  background: stage.showcaseBg,
  boxShadow: t.shadow.card,
  selectors: {
    '&[data-square-corners="true"]': {
      borderRadius: "0px",
    },
    '&[data-border="white"]': {
      boxShadow: `inset 0 0 0 3px #ede9de, ${t.shadow.card}`,
    },
    '&[data-border="silver"]': {
      boxShadow: `inset 0 0 0 3px #b8bec8, ${t.shadow.card}`,
    },
    '&[data-border="gold"]': {
      boxShadow: `inset 0 0 0 3px #c9a24b, ${t.shadow.card}`,
    },
    '&[data-interactive-stage="true"]': {
      overflow: "visible",
      background: "transparent",
      boxShadow: "none",
    },
  },
});
export const faceImage = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
  objectFit: "cover",
});

export const faceImageBlurred = style({
  filter: "blur(18px) brightness(0.55)",
  transform: "scale(1.1)",
  pointerEvents: "none",
});

export const contentWarningOverlay = style({
  position: "absolute",
  inset: 0,
  zIndex: 3,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  padding: "12%",
  borderRadius: "inherit",
  background: t.glass.recessed,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  textAlign: "center",
});

export const contentWarningText = style({
  margin: 0,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.35 ${t.font.face}`,
  textShadow: "0 1px 6px rgba(0, 0, 0, 0.85)",
});

export const contentWarningButton = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "34px",
  padding: "6px 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.color.goldEdge}`,
  background: t.glass.elevated,
  color: t.ink.primary,
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  cursor: "pointer",
  userSelect: "none",
  transition: "border-color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: t.color.focus,
      background: stage.controlsBg,
    },
    "&:focus-visible": focus,
  },
});

/** WebGL2 foil still rendered through the shared 18-treatment GLSL shader. */
export const foilStillImage = style({
  position: "absolute",
  inset: 0,
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
  objectFit: "cover",
  pointerEvents: "none",
});

export const foilCanvasHost = style({
  position: "absolute",
  inset: "-16%",
  borderRadius: 0,
  overflow: "visible",
  background: "transparent",
  opacity: 0,
  cursor: "grab",
  selectors: {
    "&[data-ready]": { opacity: 1 },
  },
});

export const foilCanvas = style({
  display: "block",
  width: "100%",
  height: "100%",
});

export const serialBadge = style({
  position: "absolute",
  bottom: "10px",
  left: "10px",
  zIndex: 2,
  padding: "4px 9px",
  borderRadius: t.radius.sm,
  border: `1px solid ${tint(t.ink.gold, 72)}`,
  background: tint(stage.showcaseBg, 94),
  color: t.ink.goldBright,
  font: `700 ${t.type.xs}/1.1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  boxShadow: t.shadow.card,
  pointerEvents: "none",
});
const pendingShimmer = keyframes({
  "0%": { transform: "translateX(-115%)" },
  "100%": { transform: "translateX(115%)" },
});
/** Card-wireframe skeleton with a smooth diagonal shimmer while artwork resolves. */
export const pendingSurface = style({
  position: "absolute",
  inset: 0,
  borderRadius: "inherit",
  overflow: "hidden",
  padding: "5%",
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "3%",
  background:
    "linear-gradient(155deg, rgba(255, 255, 255, 0.055) 0%, rgba(16, 20, 29, 0.62) 52%, rgba(9, 12, 18, 0.82) 100%)",
  border: `1px solid ${t.glass.border}`,
  boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.08)",
  pointerEvents: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      inset: 0,
      background:
        "linear-gradient(110deg, transparent 26%, rgba(255, 250, 236, 0.09) 50%, transparent 74%)",
      transform: "translateX(-115%)",
      pointerEvents: "none",
    },
  },
  "@media": {
    [standardMotion]: {
      selectors: {
        "&::after": {
          animation: `${pendingShimmer} 1.65s cubic-bezier(0.4, 0, 0.2, 1) infinite`,
        },
      },
    },
  },
});
export const pendingTitleBar = style({
  height: "5.2%",
  minHeight: "8px",
  borderRadius: t.radius.sm,
  background: "rgba(255, 255, 255, 0.065)",
  border: "1px solid rgba(255, 255, 255, 0.05)",
});
export const pendingArt = style({
  flex: "0 0 47%",
  borderRadius: t.radius.md,
  background:
    "radial-gradient(85% 85% at 50% 42%, rgba(242, 222, 176, 0.065) 0%, rgba(255, 255, 255, 0.02) 70%, transparent 100%)",
  border: "1px solid rgba(255, 255, 255, 0.07)",
});
export const pendingTypeBar = style({
  height: "4%",
  minHeight: "6px",
  width: "68%",
  borderRadius: t.radius.sm,
  background: "rgba(255, 255, 255, 0.055)",
});
export const pendingRules = style({
  flex: 1,
  borderRadius: t.radius.md,
  padding: "5%",
  display: "flex",
  flexDirection: "column",
  gap: "9%",
  background: "rgba(255, 255, 255, 0.025)",
  border: "1px solid rgba(255, 255, 255, 0.05)",
});
export const pendingLine = style({
  height: "14%",
  minHeight: "4px",
  maxHeight: "7px",
  borderRadius: t.radius.pill,
  background: "rgba(255, 255, 255, 0.06)",
});
/** Where artwork is missing, loading or unavailable: a quiet card-sized frame. */
export const placeholder = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeContent: "center",
  justifyItems: "center",
  gap: "12px",
  padding: "12%",
  border: `1px solid ${t.glass.border}`,
  borderRadius: "inherit",
  background:
    "radial-gradient(120% 70% at 50% 20%, #24303d, transparent 70%), linear-gradient(170deg, #1a222c, #0c1117)", /* token-allow: missing-card fallback art frame */
  color: t.ink.secondary,
  textAlign: "center",
  font: `italic 22px/1.25 ${t.font.display}`, /* token-allow: legacy card fallback serif scale */
});
export const placeholderIcon = style({
  width: "44px",
  height: "44px",
  flexShrink: 0,
  opacity: 0.55,
});
export const placeholderName = style({
  fontStyle: "normal",
  color: t.ink.primary,
  overflowWrap: "anywhere",
});

/** The frame around the side inspector, as the shared split stage draws it. */
export const inspectorFrame = style({
  selectors: {
    "&&": {
      borderColor: stage.shellBorder,
      borderRadius: stage.shellRadius,
      backgroundColor: stage.showcaseBg,
      backgroundImage: "none",
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: t.shadow.panel,
    },
  },
});
globalStyle(`${inspectorFrame} > ${inspectorSettle}`, { padding: 0 });

export const split = style({
  position: "relative",
  isolation: "isolate",
  flex: "1 0 auto",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  "@media": {
    [short]: {
      selectors: {
        "&[data-in-dialog]": {
          display: "grid",
          gridTemplateColumns: "minmax(0, 0.9fr) minmax(0, 1.1fr)",
        },
      },
    },
  },
});
/** The chosen card's chamber: the card over its own artwork, named at the foot. */
export const showcase = style({
  position: "relative",
  zIndex: 1,
  flexShrink: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "18px 24px 20px",
  selectors: {
    [`${split}[data-in-dialog] &`]: {
      padding: "10px 20px 20px",
    },
  },
  "@media": {
    [short]: {
      selectors: {
        [`${split}[data-in-dialog] &`]: { justifyContent: "center" },
        [`${split}[data-in-dialog] &::after`]: {
          content: '""',
          position: "absolute",
          zIndex: 4,
          top: "4px",
          bottom: "4px",
          left: "auto",
          right: 0,
          width: "1px",
          height: "auto",
          background: dividerTokens.cutY,
          pointerEvents: "none",
        },
      },
    },
  },
});
export const showcaseGlow = style({
  position: "absolute",
  zIndex: 0,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 58% 52% at 50% 46%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 4)} 52%, transparent)`,
  pointerEvents: "none",
});
globalStyle(`${showcase} > :not([aria-hidden])`, {
  position: "relative",
  zIndex: 1,
});
export const flip = style({
  alignSelf: "center",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "10px",
});
export const identity = style({
  maxWidth: "100%",
  marginTop: "14px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  textAlign: "center",
});
export const title = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
});
export const identityMeta = style({
  margin: 0,
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textWrap: "balance",
});
/** The printings list beneath the card, over the full-bleed backdrop. */
export const details = style({
  position: "relative",
  zIndex: 1,
  flex: "1 0 auto",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "14px 22px 24px",
  "@media": {
    [short]: {
      selectors: {
        [`${split}[data-in-dialog] &`]: {
          backgroundColor: stage.controlsBg,
        },
      },
    },
  },
});
/** In a dialog the sheet's own body scrolls, edge to edge. */
export const inspectorDialog = style({});
globalStyle(`${inspectorDialog} > [data-dialog-body]`, { padding: 0 });

/** Custom Cards names its card above the same printings list. */
export const inspectorHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  margin: 0,
});
export const rowFlavorName = style({
  color: t.ink.secondary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const printings = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
});
export const printingsHeading = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  selectors: {
    "&::after": {
      content: '""',
      flex: "1 1 auto",
      height: "1px",
      background: `linear-gradient(90deg, ${tint(t.ink.gold, 42)}, ${tint(t.ink.goldBright, 14)} 65%, transparent 100%)`,
      pointerEvents: "none",
    },
  },
});
export const rows = style({
  ...well,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: "4px",
  overflowY: "auto",
  maxHeight: "328px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  selectors: {
    // A dialog already scrolls, so its list shows every printing.
    [`${split}[data-in-dialog] &`]: { maxHeight: "none" },
  },
});
export const row = style({
  position: "relative",
  appearance: "none",
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "58px minmax(0,1fr) 16px max-content",
  alignItems: "center",
  gap: "0 12px",
  width: "100%",
  minHeight: "66px",
  padding: "7px 14px 7px 7px",
  border: "1px solid transparent",
  borderRadius: t.radius.md,
  background: "none",
  color: t.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "& + &::before": { ...hairline, top: "-1px" },
    "&:hover:not([aria-checked='true'])": { background: t.chrome.hover },
    "&:focus-visible": { ...focus, outlineOffset: "-2px" },
    '&[aria-checked="true"]': {
      borderColor: t.chrome.selectedBorder,
      background: t.chrome.selected,
    },
    // The chosen row's own edge stands in for the slits around it.
    '&[aria-checked="true"]::before, &[aria-checked="true"] + &::before': {
      display: "none",
    },
  },
  "@media": { [touch]: { minHeight: `max(66px, ${TOUCH_TARGET})` } },
});
export const tick = style({
  width: "16px",
  height: "16px",
  color: t.ink.ivory,
});
/** The printing's artwork: the top of its face, as a small square. */
export const thumb = style({
  width: "58px",
  height: "50px",
  borderRadius: t.radius.sm,
  objectFit: "cover",
  objectPosition: "50% 35%",
  background: stage.showcaseBg,
});
export const thumbBlank = style({
  width: "58px",
  height: "50px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: stage.showcaseBg,
});
export const rowText = style({
  display: "flex",
  flexDirection: "column",
  gap: "5px",
  minWidth: 0,
  overflow: "hidden",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});
export const rowPrimary = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
  color: t.ink.primary,
});
export const rowCopies = style({
  minWidth: "28px",
  color: t.ink.secondary,
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  whiteSpace: "nowrap",
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const smallSpinner = style({
  width: "24px",
  height: "24px",
  borderRadius: "50%",
  border: `3px solid ${t.glass.border}`,
  borderTopColor: t.ink.ivory,
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});
export const artStatus = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeContent: "center",
  justifyItems: "center",
  gap: "16px",
  background: tint(stage.showcaseBg, 90),
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
});

/** Filters: a bounded panel over the inspector. */
export const panel = style({
  position: "absolute",
  zIndex: 5,
  top: "10px",
  right: "12px",
  bottom: "24px",
  width: "404px",
  display: "flex",
  flexDirection: "column",
  border: `1px solid ${stage.shellBorder}`,
  borderRadius: stage.shellRadius,
  backgroundColor: stage.controlsBg,
  boxShadow: stage.shellShadow,
  overflow: "hidden",
});
export const panelHead = style([
  dividerBottom,
  {
    flexShrink: 0,
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "12px",
    padding: "18px 18px 16px 26px",
    backgroundColor: stage.showcaseBg,
  },
]);
export const panelTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  outline: "none",
});
export const close = style({
  appearance: "none",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  padding: 0,
  border: `1px solid ${stage.paneDivider}`,
  borderRadius: t.radius.md,
  background: t.color.surface,
  color: t.ink.secondary,
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover": {
      background: t.color.hover,
      borderColor: t.color.formEdge,
      color: t.ink.primary,
    },
    "&:focus-visible": focus,
  },
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
});
globalStyle(`${close} svg`, {
  width: "18px",
  height: "18px",
  display: "block",
  flexShrink: 0,
});
export const panelScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarGutter: "stable",
  padding: "4px 18px 10px 26px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
export const panelFoot = style([
  dividerTop,
  {
    flexShrink: 0,
    padding: "16px 26px 20px",
  },
]);
globalStyle(`${panelFoot} > button`, { width: "100%" });

export const facet = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "18px 0",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&:last-child::after": { display: "none" },
  },
});
export const facetHead = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});
export const facetSwitchRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "14px",
});
export const facetLabel = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});
export const facetSwitchLabel = style([
  facetLabel,
  { cursor: "pointer" },
]);
// Menus in a facet (Format, Finish) take its width; the colour symbols keep theirs.
globalStyle(`${facet} > div > button[role="combobox"]`, { width: "100%" });
export const setList = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  maxHeight: "176px",
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});
export const setOption = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingInlineEnd: "6px",
});
export const quiet = style({
  margin: 0,
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
});

export const symbols = style({ display: "flex", gap: "14px" });
export const symbol = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "46px",
  height: "46px",
  padding: "3px",
  border: "2px solid transparent",
  borderRadius: "50%",
  background: "none",
  cursor: "pointer",
  opacity: 0.6,
  selectors: {
    "&:hover": { opacity: 0.85 },
    "&:focus-visible": focus,
    '&[aria-pressed="true"]': { opacity: 1, borderColor: t.ink.ivory },
  },
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
});
globalStyle(`${symbol} img`, { width: "100%", height: "100%" });
export const rarities = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "10px 18px",
});
export const range = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "16px",
});
export const rangeError = style({
  margin: 0,
  color: t.status.dangerInk,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
});
