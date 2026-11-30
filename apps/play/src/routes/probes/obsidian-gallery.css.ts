import { style, styleVariants } from "@vanilla-extract/css";
import { obsidianVars as v } from "@spellwake/ui/obsidian/tokens";

export const page = style({
  position: "fixed",
  inset: 0,
  overflowY: "auto",
  color: v.ink.primary,
  fontFamily: v.font.ui,
  fontSize: "19px",
  lineHeight: 1.45,
  backgroundColor: "#070a10",
  backgroundSize: "cover",
  backgroundPosition: "center",
});

export const pageBackdrop = styleVariants({
  hall: {
    backgroundImage: `
      linear-gradient(180deg, rgba(6, 9, 15, 0.24) 0%, rgba(6, 9, 15, 0.36) 100%),
      url("/__dev-refs/moonlit-hall-bg.jpg")
    `,
  },
  night: {
    backgroundImage:
      "radial-gradient(ellipse 72% 56% at 50% 0%, #171d2c 0%, #090c13 74%)",
  },
});

/* Compact Dev Switcher Bar ------------------------------------------------ */

export const modeStrip = style({
  position: "sticky",
  top: 0,
  zIndex: 55,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "8px 24px",
  background: "rgba(6, 9, 15, 0.84)",
  backdropFilter: "blur(24px) saturate(190%)",
  WebkitBackdropFilter: "blur(24px) saturate(190%)",
  borderBottom: `1px solid ${v.edge.hairline}`,
});

export const modeTabs = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "4px",
  borderRadius: v.radius.pill,
  background: "rgba(10, 14, 22, 0.7)",
  border: `1px solid ${v.edge.hairline}`,
});

export const statusReadout = style({
  fontSize: "16px",
  color: v.accent.brassDot,
  fontFamily: v.font.ui,
  maxWidth: "420px",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

/* Live Real-Shell Collection Canvas --------------------------------------- */

export const liveAppFrame = style({
  height: "calc(100vh - 64px)",
  minHeight: "640px",
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

export const navButtonReset = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  font: "inherit",
  cursor: "pointer",
});

export const liveRailWrap = style({
  width: "242px",
  flexShrink: 0,
  display: "flex",
});

/* Full Component Library Gallery ------------------------------------------ */

export const shell = style({
  maxWidth: "1480px",
  margin: "0 auto",
  padding: "28px 36px 84px",
  display: "flex",
  flexDirection: "column",
  gap: "36px",
});

export const topBar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "18px",
  paddingBottom: "22px",
  borderBottom: `1px solid ${v.edge.hairline}`,
});

export const titleBlock = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const title = style({
  margin: 0,
  fontFamily: v.font.display,
  fontSize: "38px",
  fontWeight: 500,
  letterSpacing: "-0.01em",
  color: v.ink.primary,
  textShadow: "0 2px 18px rgba(0, 0, 0, 0.72)",
});

export const subtitle = style({
  margin: 0,
  fontSize: "18px",
  color: v.ink.secondary,
  letterSpacing: "0.01em",
});

export const jumpBar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
  padding: "10px 14px",
  borderRadius: "14px",
  background:
    "linear-gradient(180deg, rgba(16, 22, 34, 0.56) 0%, rgba(9, 13, 21, 0.48) 100%)",
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.2), 0 12px 30px rgba(0, 0, 0, 0.36)",
});

export const jumpLink = style({
  display: "inline-flex",
  alignItems: "center",
  height: "38px",
  padding: "0 14px",
  borderRadius: "9px",
  color: v.ink.secondary,
  textDecoration: "none",
  fontSize: "17px",
  fontWeight: 500,
  transition: `background-color 140ms ${v.motion.ease}, color 140ms ${v.motion.ease}`,
  selectors: {
    "&:hover": {
      color: v.accent.brassDot,
      background: "rgba(255, 244, 214, 0.08)",
    },
  },
});

export const family = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  scrollMarginTop: "86px",
});

export const familyHeader = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "14px",
  paddingBottom: "10px",
  borderBottom: "1px solid rgba(248, 234, 204, 0.14)",
});

export const familyTitle = style({
  margin: 0,
  fontFamily: v.font.display,
  fontSize: "28px",
  fontWeight: 500,
  color: v.ink.primary,
  textShadow: "0 2px 12px rgba(0, 0, 0, 0.65)",
});

export const familyNote = style({
  margin: 0,
  fontSize: "17px",
  color: v.ink.secondary,
});

export const glassPanel = style({
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  padding: "24px 26px",
  borderRadius: "16px",
  background:
    "linear-gradient(180deg, rgba(16, 22, 34, 0.54) 0%, rgba(9, 13, 21, 0.46) 100%)",
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  border: `1px solid ${v.edge.hairline}`,
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.22), inset 0 -1px 0 rgba(0, 0, 0, 0.45), 0 16px 40px rgba(0, 0, 0, 0.38)",
});

export const subLabel = style({
  margin: 0,
  fontFamily: v.font.ui,
  fontSize: "14.5px",
  fontWeight: 600,
  letterSpacing: "0.12em",
  textTransform: "uppercase",
  color: v.accent.brassDot,
});

export const fontSampleDisplay = style({
  margin: 0,
  fontFamily: v.font.display,
  fontSize: "30px",
  fontWeight: 500,
  color: v.ink.primary,
  lineHeight: 1.2,
});

export const fontSampleUi = style({
  margin: 0,
  fontFamily: v.font.ui,
  fontSize: "20px",
  fontWeight: 500,
  color: v.ink.secondary,
  lineHeight: 1.4,
});

export const fontSampleMono = style({
  margin: 0,
  fontFamily: v.font.mono,
  fontSize: "19px",
  fontWeight: 600,
  color: v.accent.brassTop,
  fontVariantNumeric: "tabular-nums",
});

export const grid2 = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "22px",
  alignItems: "start",
  "@media": {
    "(max-width: 1020px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const grid3 = style({
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "20px",
  alignItems: "start",
  "@media": {
    "(max-width: 1020px)": {
      gridTemplateColumns: "1fr",
    },
  },
});

export const row = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "12px",
});

export const stack = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const refCard = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "14px",
  borderRadius: "16px",
  border: `1px solid ${v.edge.hairline}`,
  background:
    "linear-gradient(180deg, rgba(16, 22, 34, 0.56) 0%, rgba(9, 13, 21, 0.48) 100%)",
  backdropFilter: v.effect.frost,
  WebkitBackdropFilter: v.effect.frost,
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.2), 0 14px 36px rgba(0, 0, 0, 0.42)",
  color: v.ink.primary,
  textAlign: "left",
  cursor: "pointer",
  transition: `border-color 160ms ${v.motion.ease}, transform 160ms ${v.motion.ease}`,
  selectors: {
    "&:hover": {
      borderColor: v.edge.brass,
      transform: "translateY(-3px)",
    },
  },
});

export const refImgWrap = style({
  width: "100%",
  aspectRatio: "16 / 10",
  borderRadius: "10px",
  overflow: "hidden",
  background: "#0a0d14",
  border: "1px solid rgba(255, 244, 214, 0.1)",
});

export const refImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});

export const refMeta = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  paddingInline: "4px",
});

export const refName = style({
  fontFamily: v.font.display,
  fontSize: "20px",
  fontWeight: 500,
  color: v.ink.primary,
});

export const refTag = style({
  fontSize: "15px",
  color: v.accent.brassTop,
});

export const lightbox = style({
  position: "fixed",
  inset: 0,
  zIndex: 120,
  display: "grid",
  placeItems: "center",
  padding: "28px",
  background: "rgba(5, 8, 13, 0.84)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
});

export const lightboxCard = style({
  maxWidth: "min(1360px, 94vw)",
  maxHeight: "92vh",
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "18px",
  borderRadius: "18px",
  border: `1px solid ${v.edge.brass}`,
  background: "rgba(12, 16, 24, 0.84)",
  boxShadow: "0 28px 80px rgba(0, 0, 0, 0.76)",
});

export const lightboxImg = style({
  display: "block",
  maxWidth: "100%",
  maxHeight: "calc(92vh - 88px)",
  objectFit: "contain",
  borderRadius: "12px",
});

export const handPlayground = style({
  position: "relative",
  height: "250px",
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "center",
  paddingBottom: "8px",
  overflow: "visible",
});

export const handCard = style({
  appearance: "none",
  position: "relative",
  width: "152px",
  aspectRatio: "63 / 88",
  marginInline: "-18px",
  padding: 0,
  borderRadius: "11px",
  border: `1.5px solid ${v.edge.hairline}`,
  background: "#12161e",
  overflow: "hidden",
  cursor: "pointer",
  transformOrigin: "bottom center",
  boxShadow: "0 16px 36px rgba(0, 0, 0, 0.62)",
  transition: `transform 210ms ${v.motion.ease}, box-shadow 150ms ${v.motion.ease}, border-color 150ms ${v.motion.ease}`,
  selectors: {
    '&[data-playable="true"]': {
      borderColor: v.edge.teal,
      boxShadow: `0 0 0 1px ${v.edge.teal}, 0 0 20px rgba(94, 199, 196, 0.4), 0 16px 36px rgba(0, 0, 0, 0.62)`,
    },
    '&[data-hovered="true"]': {
      zIndex: 30,
      borderColor: v.edge.brass,
      boxShadow: `0 0 0 1.5px ${v.edge.brass}, 0 26px 52px rgba(0, 0, 0, 0.74)`,
    },
  },
});

export const handCardImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  pointerEvents: "none",
});

export const avatarGlyph = style({
  width: "100%",
  height: "100%",
  display: "grid",
  placeItems: "center",
  fontFamily: v.font.ui,
  fontSize: "16px",
  fontWeight: 700,
  color: "#f7ecd2",
  background:
    "radial-gradient(circle at 35% 30%, rgba(232, 192, 114, 0.44), rgba(18, 24, 36, 0.96))",
});
