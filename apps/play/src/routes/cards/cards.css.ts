import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTop,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

/**
 * Collection Cards, as approved (CLC-01 to CLC-08): a gallery with an
 * inspector on its right. Lengths are in the pixel scale of the approved
 * references. The compact frame (phones and upright tablets) drops the side
 * inspector; a chosen card opens it in a dialog instead.
 */
const compact = ':root[data-shell="compact"] &';
const phone = ':root[data-device="phone"] &';
const phoneLandscape =
  ':root[data-device="phone"][data-orientation="landscape"] &';
const arrive = cssEase(m.ease.arrive);
const champagne = "#e7cf9f";
const rule = "#a698774c";
const selectedEdge = "#f2deb0";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
} as const;
/** Toolbar breakpoints by the gallery's own width, in design pixels as rem. */
const TOOLBAR_TWO_ROWS = "cards (inline-size < 46rem)";

export const page = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0,1fr) 372px",
  selectors: { [compact]: { gridTemplateColumns: "minmax(0,1fr)" } },
});
export const main = style({
  containerName: "cards",
  containerType: "inline-size",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 0`,
  selectors: { [phone]: { padding: "22px 22px 0" } },
});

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
  boxShadow: "none",
});
export const toolbarSpacer = style({
  flex: "1 1 0",
  minWidth: "4px",
  "@container": { [TOOLBAR_TWO_ROWS]: { display: "none" } },
});
export const sortWrap = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": { [TOOLBAR_TWO_ROWS]: { flex: "1 1 160px", width: "auto" } },
});
globalStyle(`${toolbar} > *`, { minWidth: 0 });

/** The Filters trigger: quiet smoked-glass capsule matching Market Listings. */
export const filtersButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "8px",
  minBlockSize: "48px",
  padding: "0 16px",
  border: `1px solid ${t.glass.border}`,
  borderRadius: "999px",
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: "#b8b3a6",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(255, 255, 255, 0.24)",
      color: "#f5f1e6",
    },
    "&:focus-visible": focus,
    '&[aria-expanded="true"]': {
      borderColor: "rgba(239, 233, 216, 0.72)",
      color: "#f8f4ea",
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
  paddingTop: "18px",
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
  color: champagne,
  font: `500 18px/1.2 ${t.font.face}`,
  textDecoration: "underline",
  textUnderlineOffset: "4px",
  whiteSpace: "nowrap",
  cursor: "pointer",
  selectors: { "&:focus-visible": focus },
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
  marginInline: "-20px",
  paddingInline: "20px",
  WebkitMaskImage:
    "linear-gradient(180deg,transparent 0,#000 30px,#000 calc(100% - 28px),transparent 100%)",
  maskImage:
    "linear-gradient(180deg,transparent 0,#000 30px,#000 calc(100% - 28px),transparent 100%)",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
    [phone]: {
      marginInline: "-22px",
      paddingInline: "22px",
      scrollPaddingBottom: "140px",
    },
  },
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
  color: shellTokens.ink,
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
      borderColor: selectedEdge,
      boxShadow: "0 0 28px #f2deb02e",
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
  padding: "4px 10px 5px",
  borderRadius: "10px",
  border: `1px solid ${champagne}`,
  background: "#0b0f14",
  color: shellTokens.ink,
  font: `21px/1 ${shellTokens.serif}`,
  textAlign: "center",
  boxShadow: "0 4px 12px #0009",
});
export const caption = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  paddingInline: "14px",
});
export const name = style({
  font: `25px/1.15 ${shellTokens.serif}`,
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
  background: "#10151c",
  boxShadow: "0 10px 26px #000a",
  selectors: {
    '&[data-square-corners="true"]': {
      borderRadius: "0px",
    },
    '&[data-border="white"]': {
      boxShadow: "inset 0 0 0 3px #ede9de, 0 10px 26px #000a",
    },
    '&[data-border="silver"]': {
      boxShadow: "inset 0 0 0 3px #b8bec8, 0 10px 26px #000a",
    },
    '&[data-border="gold"]': {
      boxShadow: "inset 0 0 0 3px #c9a24b, 0 10px 26px #000a",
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
  background: "rgba(10, 12, 16, 0.56)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  textAlign: "center",
});

export const contentWarningText = style({
  margin: 0,
  color: "#e6dec8",
  font: `500 ${t.type.xs}/1.35 ${shellTokens.sans}`,
  textShadow: "0 1px 6px rgba(0, 0, 0, 0.85)",
});

export const contentWarningButton = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: "34px",
  padding: "6px 16px",
  borderRadius: "999px",
  border: "1px solid rgba(231, 207, 159, 0.42)",
  background: "rgba(14, 15, 20, 0.84)",
  color: "#f5f1e6",
  font: `600 ${t.type.xs}/1 ${shellTokens.sans}`,
  cursor: "pointer",
  userSelect: "none",
  transition: "border-color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(231, 207, 159, 0.82)",
      background: "rgba(24, 26, 34, 0.92)",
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
  borderRadius: "4px",
  border: "1px solid rgba(246, 206, 110, 0.85)",
  background: "linear-gradient(180deg, #1b1710ee, #0d0b08f2)",
  color: "#f7d98b",
  font: `700 ${t.type.xs}/1.1 ${shellTokens.sans}`,
  letterSpacing: "0.08em",
  boxShadow: "0 2px 10px rgba(0, 0, 0, 0.72)",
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
  font: `italic 22px/1.25 ${shellTokens.serif}`, /* token-allow: legacy card fallback serif scale */
});
export const placeholderIcon = style({
  width: "44px",
  height: "44px",
  flexShrink: 0,
  opacity: 0.55,
});
export const placeholderName = style({
  fontStyle: "normal",
  color: shellTokens.ink,
  overflowWrap: "anywhere",
});

/** The inspector: the chosen card large, its name and count, and its owned printings. */
export const inspector = style({
  position: "relative",
  overflow: "hidden",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "0",
  padding: "40px 26px 24px 32px",
  backgroundColor: t.glass.panel,
  backgroundImage:
    "radial-gradient(120% 85% at 50% 34%, rgba(255, 255, 255, 0.04) 0%, transparent 68%)",
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  borderLeft: `1px solid ${t.glass.border}`,
  selectors: {
    [compact]: { display: "none" },
    "&[data-covered]": { visibility: "hidden" },
  },
});
export const inspectorBody = style({
  position: "relative",
  zIndex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});
export const flip = style({
  marginTop: "16px",
  alignSelf: "center",
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "center",
  gap: "10px",
});
export const inspectorHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  margin: "26px 0 0",
  selectors: {
    [`${inspectorBody}[data-in-dialog] &`]: { display: "none" },
  },
});
export const inspectorTitleGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});
export const inspectorOracleSubtitle = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const rowFlavorName = style({
  font: `400 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.secondary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});
export const copiesBadge = style({
  flexShrink: 0,
  minWidth: "46px",
  padding: "5px 11px 6px",
  borderRadius: "10px",
  border: `1px solid ${champagne}`,
  background: "#0b0f14",
  color: shellTokens.ink,
  font: `21px/1 ${shellTokens.serif}`,
  textAlign: "center",
  boxShadow: "0 4px 12px #0009",
});
export const otherPrintingsNote = style({
  margin: "4px 0 0",
  font: `${t.type.sm}/1.3 ${t.font.face}`,
  color: t.color.muted,
});
export const printingsHeading = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  margin: "24px 0 12px",
  font: `23px/1.2 ${shellTokens.serif}`,
  fontWeight: 400,
  color: shellTokens.ink,
  selectors: {
    "&::after": {
      content: '""',
      flex: 1,
      height: "1px",
      background:
        "linear-gradient(90deg, rgba(215, 183, 124, 0.42), rgba(255, 244, 214, 0.14) 65%, transparent 100%)",
    },
  },
});
export const rows = style({
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  margin: 0,
  padding: "2px 10px 2px 2px",
  marginRight: "-10px",
  overflowY: "auto",
  maxHeight: "320px",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
});
export const row = style({
  appearance: "none",
  display: "grid",
  gridTemplateColumns: "16px 58px minmax(0,1fr) max-content",
  alignItems: "center",
  gap: "0 10px",
  width: "100%",
  minHeight: "70px",
  padding: "6px 10px 6px 6px",
  border: "1.5px solid transparent",
  borderBottomColor: rule,
  borderRadius: "10px",
  background: "none",
  color: shellTokens.ink,
  textAlign: "left",
  cursor: "pointer",
  selectors: {
    "&:hover:not([aria-checked='true'])": {
      background: "rgba(242, 200, 117, 0.06)",
    },
    "&:focus-visible": focus,
    '&[aria-checked="true"]': {
      borderColor: selectedEdge,
      background: "rgba(242, 222, 176, 0.11)",
    },
  },
  "@media": { [touch]: { minHeight: `max(70px, ${TOUCH_TARGET})` } },
});
export const tick = style({ width: "16px", height: "16px", color: champagne });
/** The printing's artwork: the top of its face, as a small square. */
export const thumb = style({
  width: "58px",
  height: "52px",
  borderRadius: "4px",
  objectFit: "cover",
  objectPosition: "50% 35%",
  background: "#1a222c",
});
export const thumbBlank = style({
  width: "58px",
  height: "52px",
  borderRadius: "4px",
  border: "1px solid #ffffff1f",
  background: "linear-gradient(170deg, #1d2631, #0f141a)",
});
export const rowText = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
  overflow: "hidden",
  font: `18px/1.2 ${shellTokens.serif}`,
  whiteSpace: "nowrap",
});
export const rowPrimary = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
});
export const rowCopies = style({
  minWidth: "38px",
  padding: "4px 9px 5px",
  borderRadius: "8px",
  border: "1px solid rgba(215, 183, 124, 0.36)",
  background: "rgba(65, 48, 29, 0.38)",
  color: "#f0dfc0",
  font: `17px/1 ${shellTokens.serif}`,
  textAlign: "center",
  whiteSpace: "nowrap",
});

export const center = style({
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateRows: "2fr auto 3fr",
  justifyItems: "center",
  selectors: {
    "&::before": { content: '""' },
    "&::after": { content: '""' },
  },
});
const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  width: "38px",
  height: "38px",
  borderRadius: "50%",
  border: "3px solid #ffffff26",
  borderTopColor: "#e9dcc4",
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});
export const smallSpinner = style([spinner, { width: "24px", height: "24px" }]);
export const loading = style({
  display: "grid",
  justifyItems: "center",
  gap: "20px",
  font: `500 22px/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});
/** An empty state with its icon, at the empty state's own type sizes. */
export const empty = style({
  display: "grid",
  justifyItems: "center",
  gap: "8px",
});
export const appending = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "0 0 40px",
  font: `500 19px/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});
export const artStatus = style({
  position: "absolute",
  inset: 0,
  display: "grid",
  placeContent: "center",
  justifyItems: "center",
  gap: "16px",
  background: "#0d1218e6",
  color: shellTokens.ink,
  font: `500 19px/1.2 ${t.font.face}`,
});

/** Filters: a bounded panel over the inspector, as approved (CLC-03). */
export const panel = style({
  position: "absolute",
  zIndex: 5,
  top: "10px",
  right: "12px",
  bottom: "24px",
  width: "396px",
  display: "flex",
  flexDirection: "column",
  border: `1px solid ${t.glass.border}`,
  borderRadius: "16px",
  backgroundColor: t.glass.elevated,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "0 24px 64px rgba(0, 0, 0, 0.64)",
});
export const panelHead = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    padding: "20px 18px 14px 26px",
  },
]);
export const panelTitle = style({
  margin: 0,
  font: `30px/1.1 ${shellTokens.serif}`,
  fontWeight: 500,
  color: "#f6f2e8",
});
export const close = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "36px",
  height: "36px",
  padding: 0,
  border: "1px solid rgba(255, 255, 255, 0.08)",
  borderRadius: "9px",
  background: "rgba(255, 255, 255, 0.05)",
  color: "#c8c2b6",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.12)",
      borderColor: "rgba(255, 255, 255, 0.18)",
      color: "#f6f2e8",
    },
    "&:focus-visible": focus,
  },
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
  scrollbarGutter: "stable",
  padding: "4px 20px 10px 26px",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.22) transparent",
});
export const panelFoot = style([
  dividerTop,
  {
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
      background: HAIRLINE_CUT_X,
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
  font: `25px/1.1 ${shellTokens.serif}`,
  fontWeight: 400,
  color: shellTokens.ink,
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
  scrollbarColor: "#71674f transparent",
});
export const setOption = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingInlineEnd: "6px",
});
export const setIcon = style({
  width: "18px",
  height: "18px",
  objectFit: "contain",
  flexShrink: 0,
  filter: "brightness(0) invert(0.84) sepia(0.18) saturate(0.75)",
  opacity: 0.82,
});
export const setCode = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  color: champagne,
  opacity: 0.78,
  flexShrink: 0,
});
export const quiet = style({
  margin: 0,
  font: `400 18px/1.35 ${t.font.face}`,
  color: "#cfc4b1",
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
    '&[aria-pressed="true"]': { opacity: 1, borderColor: selectedEdge },
  },
  "@media": { [touch]: { width: TOUCH_TARGET, height: TOUCH_TARGET } },
});
globalStyle(`${symbol} img`, { width: "100%", height: "100%" });
/** Card type: a field-like trigger holding the chosen types, opening a checklist. */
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
  font: `500 17px/1.35 ${t.font.face}`,
  color: "#ff9d7a",
});

/** A toast's place, above the dock on phones. */
export const notice = style({
  position: "absolute",
  zIndex: 6,
  right: "24px",
  bottom: "24px",
  selectors: { [phone]: { right: "16px", left: "16px", bottom: "120px" } },
});
