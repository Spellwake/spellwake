import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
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
export const pageSolo = style([
  page,
  {
    gridTemplateColumns: "minmax(0,1fr)",
  },
]);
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
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: "rgba(255, 255, 255, 0.11)",
  boxShadow: "none",
});
globalStyle(`${search} input`, {
  height: "100%",
  border: 0,
  backgroundColor: "transparent",
  fontFamily: t.font.face,
  fontSize: "16px",
  boxShadow: "none",
});
export const toolbarSpacer = style({
  flex: "1 1 0",
  minWidth: "4px",
  "@container": { [TOOLBAR_TWO_ROWS]: { display: "none" } },
});
export const sortWrap = style({
  width: "220px",
  flexShrink: 0,
  "@container": { [TOOLBAR_TWO_ROWS]: { flex: "1 1 160px", width: "auto" } },
});
globalStyle(`${sortWrap} button`, {
  height: "48px",
  minHeight: "48px",
  borderRadius: "999px",
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  borderColor: "rgba(255, 255, 255, 0.11)",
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
  border: "1px solid rgba(255, 255, 255, 0.11)",
  borderRadius: "999px",
  backgroundColor: "rgba(14, 15, 20, 0.74)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  color: "#b8b3a6",
  fontFamily: t.font.face,
  fontSize: "16px",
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
  font: `22px/1.2 ${shellTokens.serif}`,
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
  cursor: "pointer",
  selectors: { "&:focus-visible": { outline: "none" } },
});
export const tileFace = style({
  position: "relative",
  display: "block",
  padding: 0,
  borderRadius: "5.5% / 4%",
  border: "2px solid transparent",
  transform:
    "perspective(780px) rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  willChange: "transform",
  selectors: {
    [`${tile}[aria-pressed="true"] &`]: {
      borderColor: selectedEdge,
      boxShadow: "0 0 28px #f2deb02e",
    },
    [`${tile}:focus-visible &`]: {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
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

const foilSweep = keyframes({
  "0%": { backgroundPosition: "0% 50%" },
  "50%": { backgroundPosition: "100% 50%" },
  "100%": { backgroundPosition: "0% 50%" },
});

/**
 * Calibrated CSS optical foil overlays for grid tiles & pack reveals across
 * all 17 foil finishes (distinct per treatment, zero WebGL overhead).
 */
export const foilOverlay = style({
  position: "absolute",
  inset: 0,
  borderRadius: "inherit",
  pointerEvents: "none",
  mixBlendMode: "color-dodge",
  opacity: 0.56,
  selectors: {
    '&[data-foil="traditional"]': {
      background:
        "linear-gradient(122deg, transparent 16%, rgba(18, 214, 146, 0.42) 32%, rgba(36, 186, 252, 0.48) 46%, rgba(164, 62, 244, 0.44) 60%, rgba(250, 184, 48, 0.42) 74%, transparent 88%)",
      backgroundSize: "220% 220%",
    },
    '&[data-foil="etched"]': {
      mixBlendMode: "overlay",
      opacity: 0.72,
      background:
        "repeating-linear-gradient(45deg, rgba(242, 184, 96, 0.08) 0 2px, transparent 2px 5px), linear-gradient(128deg, rgba(40, 26, 12, 0.28) 0%, rgba(235, 174, 88, 0.52) 48%, rgba(154, 172, 198, 0.22) 72%, rgba(28, 18, 10, 0.34) 100%)",
      boxShadow: "inset 0 0 0 2px rgba(218, 166, 92, 0.55)",
    },
    '&[data-foil="galaxy"]': {
      opacity: 0.74,
      background:
        "radial-gradient(circle at 26% 30%, rgba(114, 224, 255, 0.62) 0%, transparent 18%), radial-gradient(circle at 72% 46%, rgba(210, 108, 255, 0.58) 0%, transparent 22%), radial-gradient(circle at 46% 74%, rgba(255, 198, 92, 0.42) 0%, transparent 20%), linear-gradient(135deg, rgba(24, 96, 232, 0.38), rgba(140, 32, 224, 0.34), rgba(18, 196, 168, 0.36))",
      backgroundSize: "170% 170%",
    },
    '&[data-foil="surge"]': {
      opacity: 0.72,
      background:
        "repeating-linear-gradient(-38deg, transparent 0 10px, rgba(168, 236, 255, 0.44) 10px 16px, rgba(144, 118, 255, 0.32) 16px 21px, transparent 21px 34px), linear-gradient(115deg, rgba(220, 240, 255, 0.22), rgba(74, 206, 248, 0.40), rgba(196, 134, 255, 0.28))",
      backgroundSize: "200% 200%",
    },
    '&[data-foil="fractured"]': {
      opacity: 0.68,
      background:
        "conic-gradient(from 42deg at 36% 38%, rgba(30, 228, 190, 0.48), transparent 14%, rgba(164, 92, 255, 0.48) 28%, transparent 42%, rgba(255, 198, 66, 0.48) 58%, transparent 72%, rgba(56, 192, 255, 0.46) 86%, transparent 100%), conic-gradient(from 195deg at 68% 62%, rgba(255, 106, 174, 0.42), transparent 18%, rgba(80, 224, 255, 0.46) 44%, transparent 66%)",
    },
    '&[data-foil="halo"]': {
      opacity: 0.7,
      background:
        "repeating-radial-gradient(ellipse at 50% 38%, rgba(24, 212, 148, 0.42) 0 8px, rgba(36, 118, 242, 0.36) 8px 16px, rgba(154, 48, 228, 0.34) 16px 24px, rgba(246, 168, 36, 0.32) 24px 32px)",
    },
    '&[data-foil="gilded"]': {
      mixBlendMode: "screen",
      opacity: 0.64,
      background:
        "linear-gradient(132deg, rgba(255, 224, 130, 0.08) 12%, rgba(255, 204, 78, 0.46) 46%, rgba(255, 244, 196, 0.56) 52%, rgba(212, 142, 32, 0.34) 64%, rgba(255, 214, 112, 0.12) 88%)",
      boxShadow:
        "inset 0 0 0 3px rgba(242, 188, 68, 0.78), inset 0 0 18px rgba(242, 188, 68, 0.34)",
      backgroundSize: "210% 210%",
    },
    '&[data-foil="neon_ink"]': {
      mixBlendMode: "screen",
      opacity: 0.76,
      background:
        "linear-gradient(128deg, rgba(8, 6, 16, 0.25) 0%, rgba(255, 36, 174, 0.46) 36%, rgba(20, 224, 255, 0.42) 64%, rgba(8, 6, 16, 0.28) 100%)",
      boxShadow:
        "inset 0 0 0 2px rgba(255, 76, 196, 0.78), inset 0 0 20px rgba(255, 42, 178, 0.36)",
      backgroundSize: "200% 200%",
    },
    '&[data-foil="pattern_foil"]': {
      mixBlendMode: "color-dodge",
      opacity: 0.7,
      background:
        "repeating-linear-gradient(60deg, rgba(110, 226, 255, 0.28) 0 3px, transparent 3px 12px), repeating-linear-gradient(-60deg, rgba(245, 200, 92, 0.28) 0 3px, transparent 3px 12px), linear-gradient(130deg, rgba(36, 152, 232, 0.3), rgba(226, 178, 68, 0.32))",
      backgroundSize: "190% 190%",
    },
    '&[data-foil="double_rainbow"]': {
      mixBlendMode: "color-dodge",
      opacity: 0.78,
      background:
        "linear-gradient(118deg, transparent 10%, rgba(255, 72, 134, 0.5) 26%, rgba(255, 208, 62, 0.52) 40%, rgba(44, 232, 168, 0.52) 54%, rgba(62, 174, 255, 0.52) 68%, rgba(196, 86, 255, 0.5) 82%, transparent 94%), linear-gradient(242deg, transparent 18%, rgba(255, 228, 128, 0.38) 50%, transparent 82%)",
      boxShadow: "inset 0 0 0 2px rgba(255, 214, 108, 0.72)",
      backgroundSize: "240% 240%",
    },
    '&[data-foil="confetti"]': {
      mixBlendMode: "color-dodge",
      opacity: 0.76,
      background:
        "radial-gradient(circle at 22% 28%, rgba(244, 114, 182, 0.62) 0 4px, transparent 5px), radial-gradient(circle at 74% 34%, rgba(56, 189, 248, 0.62) 0 4px, transparent 5px), radial-gradient(circle at 48% 66%, rgba(250, 204, 21, 0.58) 0 4px, transparent 5px), linear-gradient(128deg, rgba(244, 114, 182, 0.34), rgba(56, 189, 248, 0.38), rgba(167, 139, 250, 0.34))",
      backgroundSize: "180% 180%",
    },
    '&[data-foil="oil_slick"]': {
      mixBlendMode: "screen",
      opacity: 0.74,
      background:
        "linear-gradient(132deg, rgba(8, 10, 16, 0.36) 0%, rgba(16, 185, 129, 0.44) 32%, rgba(59, 130, 246, 0.42) 54%, rgba(168, 85, 247, 0.42) 76%, rgba(8, 10, 16, 0.36) 100%)",
      boxShadow: "inset 0 0 0 2px rgba(52, 211, 153, 0.62)",
      backgroundSize: "210% 210%",
    },
    '&[data-foil="textured"]': {
      mixBlendMode: "color-dodge",
      opacity: 0.7,
      background:
        "repeating-radial-gradient(circle at 50% 44%, rgba(96, 165, 250, 0.28) 0 4px, transparent 4px 10px), linear-gradient(125deg, rgba(96, 165, 250, 0.34), rgba(192, 132, 252, 0.34), rgba(52, 211, 153, 0.32))",
      backgroundSize: "190% 190%",
    },
    '&[data-foil="raised_foil"]': {
      mixBlendMode: "screen",
      opacity: 0.68,
      background:
        "linear-gradient(130deg, rgba(251, 191, 36, 0.14) 16%, rgba(251, 191, 36, 0.48) 48%, rgba(254, 243, 199, 0.56) 54%, rgba(217, 119, 6, 0.28) 72%, transparent 90%)",
      boxShadow: "inset 0 0 0 2px rgba(251, 191, 36, 0.76)",
      backgroundSize: "210% 210%",
    },
    '&[data-foil="ripple"]': {
      mixBlendMode: "color-dodge",
      opacity: 0.72,
      background:
        "repeating-radial-gradient(circle at 32% 34%, rgba(56, 189, 248, 0.36) 0 6px, transparent 6px 14px), repeating-radial-gradient(circle at 72% 62%, rgba(125, 211, 252, 0.34) 0 6px, transparent 6px 14px), linear-gradient(120deg, rgba(56, 189, 248, 0.3), rgba(165, 243, 252, 0.34))",
      backgroundSize: "190% 190%",
    },
    '&[data-foil="first_place"]': {
      mixBlendMode: "screen",
      opacity: 0.74,
      background:
        "linear-gradient(126deg, rgba(120, 72, 12, 0.26) 8%, rgba(250, 204, 21, 0.56) 44%, rgba(254, 249, 195, 0.68) 52%, rgba(234, 179, 8, 0.44) 66%, rgba(120, 72, 12, 0.24) 92%)",
      boxShadow:
        "inset 0 0 0 3px rgba(250, 204, 21, 0.88), inset 0 0 20px rgba(250, 204, 21, 0.38)",
      backgroundSize: "220% 220%",
    },
    '&[data-foil="silver_scroll"]': {
      mixBlendMode: "screen",
      opacity: 0.7,
      background:
        "linear-gradient(128deg, rgba(71, 85, 105, 0.24) 10%, rgba(203, 213, 225, 0.54) 46%, rgba(248, 250, 252, 0.66) 54%, rgba(148, 163, 184, 0.36) 70%, rgba(71, 85, 105, 0.22) 92%)",
      boxShadow:
        "inset 0 0 0 3px rgba(203, 213, 225, 0.82), inset 0 0 18px rgba(226, 232, 240, 0.32)",
      backgroundSize: "220% 220%",
    },
  },
  "@media": {
    [standardMotion]: {
      animation: `${foilSweep} 7.5s ease-in-out infinite`,
    },
  },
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

export const foilTag = style({
  position: "absolute",
  top: "8px",
  left: "8px",
  zIndex: 2,
  padding: "2px 8px 3px",
  borderRadius: "999px",
  border: "1px solid rgba(242, 222, 176, 0.45)",
  background: "rgba(9, 13, 20, 0.78)",
  backdropFilter: "blur(6px)",
  color: "#f2e7d0",
  font: `600 11px/1.2 ${shellTokens.sans}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  pointerEvents: "none",
});
export const serialBadge = style({
  position: "absolute",
  bottom: "10px",
  left: "10px",
  zIndex: 2,
  padding: "3px 8px",
  borderRadius: "4px",
  border: "1px solid rgba(246, 206, 110, 0.85)",
  background: "linear-gradient(180deg, #1b1710ee, #0d0b08f2)",
  color: "#f7d98b",
  font: `700 11px/1.1 ${shellTokens.sans}`,
  letterSpacing: "0.08em",
  boxShadow: "0 2px 10px rgba(0, 0, 0, 0.72)",
  pointerEvents: "none",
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
  border: "1px solid #ffffff1f",
  borderRadius: "inherit",
  background:
    "radial-gradient(120% 70% at 50% 20%, #24303d, transparent 70%), linear-gradient(170deg, #1a222c, #0c1117)",
  color: "#d8ccb7",
  textAlign: "center",
  font: `italic 22px/1.25 ${shellTokens.serif}`,
});
export const placeholderIcon = style({
  width: "36%",
  height: "auto",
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
  background:
    "radial-gradient(120% 85% at 50% 34%, rgba(28, 35, 50, 0.78) 0%, rgba(16, 19, 26, 0.92) 68%, rgba(11, 13, 19, 0.96) 100%)",
  borderLeft: "1px solid rgba(255, 255, 255, 0.09)",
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
export const inspectorFace = style({
  position: "relative",
  width: "268px",
  maxWidth: "100%",
  flexShrink: 0,
  transition: `transform ${m.duration.settle}s ${arrive}`,
  selectors: {
    [`${inspectorBody}[data-in-dialog] &`]: {
      width: "min(62%, 300px)",
      margin: "0 auto",
    },
    '&[data-rotation="90"]': {
      transform: "rotate(90deg) scale(0.76)",
    },
    '&[data-rotation="180"]': {
      transform: "rotate(180deg)",
    },
  },
});
export const flip = style({
  marginTop: "16px",
  alignSelf: "flex-start",
  display: "flex",
  flexWrap: "wrap",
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
export const inspectorName = style({
  margin: 0,
  minWidth: 0,
  font: `40px/1.12 ${shellTokens.serif}`,
  fontWeight: 400,
  color: shellTokens.ink,
  overflowWrap: "anywhere",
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
  font: `14px/1.3 ${t.font.face}`,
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
export const emptyIcon = style({
  width: "48px",
  height: "48px",
  color: champagne,
  marginBottom: "4px",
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
  font: `27px/1.2 ${shellTokens.serif}`,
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
  font: `22px/1.2 ${shellTokens.serif}`,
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
  font: `22px/1.2 ${shellTokens.serif}`,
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
  border: "1px solid rgba(255, 255, 255, 0.12)",
  borderRadius: "16px",
  background: "rgba(21, 25, 35, 0.94)",
  backdropFilter: "blur(22px) saturate(140%)",
  WebkitBackdropFilter: "blur(22px) saturate(140%)",
  boxShadow: "0 24px 64px rgba(0, 0, 0, 0.64)",
});
export const panelHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  padding: "20px 18px 14px 26px",
  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
});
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
export const panelFoot = style({
  padding: "16px 26px 20px",
  borderTop: "1px solid rgba(255, 255, 255, 0.08)",
});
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
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});
export const facetLabel = style({
  margin: 0,
  font: `25px/1.1 ${shellTokens.serif}`,
  fontWeight: 400,
  color: shellTokens.ink,
});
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
  font: `600 11.5px/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  color: champagne,
  opacity: 0.78,
  flexShrink: 0,
});
export const quiet = style({
  margin: 0,
  font: `italic 21px/1.3 ${shellTokens.serif}`,
  color: "#cfc4b1",
});

/** Color or Color identity: two segments, animated sliding warm-ivory pill. */
export const segments = style({
  position: "relative",
  display: "grid",
  gridTemplateColumns: "auto auto",
  padding: "3px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  borderRadius: "999px",
  background: "#10131a",
});
export const segment = style({
  position: "relative",
  appearance: "none",
  minHeight: "34px",
  padding: "0 13px",
  border: 0,
  borderRadius: "999px",
  background: "none",
  color: "#aca69a",
  fontFamily: t.font.face,
  fontSize: "13.5px",
  fontWeight: 500,
  whiteSpace: "nowrap",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  transition: "color 160ms ease, background-color 160ms ease",
  selectors: {
    "&:hover": { color: "#f6f2e8" },
    "&:focus-visible": focus,
    '&[aria-checked="true"]': {
      backgroundColor: "#efe9d8",
      color: "#14120e",
      fontWeight: 600,
    },
  },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
export const segmentThumb = style({
  position: "absolute",
  inset: 0,
  borderRadius: "999px",
  background: "#efe9d8",
  zIndex: 0,
  pointerEvents: "none",
});
export const segmentLabel = style({
  position: "relative",
  zIndex: 1,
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
export const colorNote = style([quiet, { textAlign: "center" }]);

/** Card type: a field-like trigger holding the chosen types, opening a checklist. */
export const typeTrigger = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minHeight: "50px",
  padding: "6px 16px 6px 10px",
  border: `1px solid ${t.color.formEdge}`,
  borderRadius: "10px",
  background: "#0b1016",
  color: shellTokens.ink,
  font: `22px/1 ${shellTokens.serif}`,
  textAlign: "left",
  cursor: "pointer",
  selectors: { "&:focus-visible": focus },
  "@media": { [touch]: { minHeight: TOUCH_TARGET } },
});
export const typeChosen = style({
  flex: 1,
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
  minWidth: 0,
});
export const typePill = style({
  padding: "5px 12px",
  borderRadius: "8px",
  border: "1px solid #ffffff33",
  background: "#ffffff12",
  font: `20px/1 ${shellTokens.serif}`,
});
export const typeAny = style({ paddingLeft: "6px", color: "#cfc4b1" });
export const typeList = style({
  display: "grid",
  gridTemplateColumns: "1fr 1fr",
  gap: "8px 14px",
  padding: "12px 14px",
  border: `1px solid ${t.color.formEdge}`,
  borderRadius: "10px",
  background: "#0b1016",
});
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
  font: `italic 21px/1.3 ${shellTokens.serif}`,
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
