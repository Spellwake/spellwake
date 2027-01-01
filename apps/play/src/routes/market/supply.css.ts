import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { stageEmpty } from "../../components/stage-empty.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

/**
 * Market Supply, as approved (SP-01 to SP-10): the vote banner, search and
 * Availability, a gallery of pack-product tiles three across, and the Buy
 * packs and Supply vote dialogs. Lengths are in the approved references'
 * pixel scale. The gallery narrows to two across, then one, by its own width.
 */
const TWO = "supply (inline-size < 52rem)";
const ONE = "supply (inline-size < 34rem)";
const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';
const champagne = "#e2c489";
const edge = t.glass.border;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "supply",
  containerType: "inline-size",
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  overflow: "hidden",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 0`,
  selectors: {
    [phone]: { padding: "18px 18px 0", gap: "14px" },
  },
});
export const galleryScroll = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: "2px 4px 32px 2px",
  selectors: {
    [compact]: { paddingBottom: "130px" },
    [phone]: { paddingBottom: "140px" },
  },
});
globalStyle(`${galleryScroll}:has(> ${stageEmpty})`, {
  paddingTop: 0,
  paddingBottom: 0,
});
globalStyle(`${galleryScroll} > ${stageEmpty}`, {
  marginTop: "-20px",
  marginBottom: 0,
});
globalStyle(`:root[data-device="phone"] ${galleryScroll} > ${stageEmpty}`, {
  marginTop: "-14px",
  marginBottom: 0,
});

export const banner = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "auto minmax(0,1fr) auto",
  alignItems: "center",
  gap: "12px 22px",
  minHeight: "88px",
  padding: "16px 24px",
  border: `1px solid ${edge}`,
  borderRadius: "16px",
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow:
    "inset 0 1px 0 rgba(226, 196, 137, 0.24), 0 16px 40px rgba(0, 0, 0, 0.44)",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      background:
        "radial-gradient(300px 140px at 48px 50%, rgba(226, 196, 137, 0.24) 0%, rgba(226, 196, 137, 0.08) 44%, transparent 74%)",
      pointerEvents: "none",
      zIndex: 0,
    },
  },
  "@container": {
    [ONE]: {
      gridTemplateColumns: "auto minmax(0,1fr)",
      gap: "12px 16px",
      padding: "16px",
    },
  },
});
export const bannerBackdropArt = style({
  position: "absolute",
  top: 0,
  right: 0,
  bottom: 0,
  width: "62%",
  objectFit: "cover",
  objectPosition: "center 28%",
  opacity: 0,
  transition: "opacity 240ms ease",
  filter: "saturate(0.92) contrast(1.04)",
  maskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  WebkitMaskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  pointerEvents: "none",
  userSelect: "none",
  zIndex: 0,
  selectors: {
    '&[data-loaded="true"]': {
      opacity: 0.54,
    },
  },
  "@container": {
    [ONE]: {
      width: "100%",
      selectors: {
        '&[data-loaded="true"]': {
          opacity: 0.28,
        },
      },
    },
  },
});
export const bannerTrailCanvas = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  pointerEvents: "none",
  mixBlendMode: "screen",
  zIndex: 1,
});
export const bannerIconWrap = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  paddingRight: "22px",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@container": {
    [ONE]: {
      paddingRight: 0,
      selectors: {
        "&::after": { display: "none" },
      },
    },
  },
});
export const bannerIconBadge = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: "50px",
  height: "50px",
  borderRadius: "999px",
  border: "1px solid rgba(226, 196, 137, 0.34)",
  background:
    "radial-gradient(circle at 50% 45%, rgba(226, 196, 137, 0.16) 0%, rgba(16, 19, 27, 0.90) 72%)",
  boxShadow:
    "0 0 24px rgba(226, 196, 137, 0.28), inset 0 1px 0 rgba(255, 244, 218, 0.20)",
  color: champagne,
  transition:
    "border-color 180ms ease, box-shadow 180ms ease, background 180ms ease",
  "@media": {
    "(hover: hover)": {
      selectors: {
        "&:hover": {
          borderColor: "rgba(232, 192, 114, 0.82)",
          background:
            "radial-gradient(circle at 50% 45%, rgba(232, 192, 114, 0.30) 0%, rgba(20, 22, 30, 0.92) 74%)",
          boxShadow: `0 0 12px 1px ${shellTokens.glow}aa, 0 0 32px rgba(232, 192, 114, 0.52), inset 0 1px 0 rgba(255, 244, 218, 0.36)`,
        },
      },
    },
  },
});
export const bannerIcon = style({
  width: "24px",
  height: "24px",
  color: champagne,
  transition: "filter 180ms ease, color 180ms ease",
  selectors: {
    [`${bannerIconBadge}:hover &`]: {
      color: "#f7e2b0",
      filter: `drop-shadow(0 0 10px ${shellTokens.glow}dd)`,
    },
  },
});
export const bannerCopy = style({
  position: "relative",
  zIndex: 2,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "5px",
});
export const bannerTitleRow = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px 12px",
  minWidth: 0,
});
export const bannerTitle = style({
  margin: 0,
  font: `${t.type.xl}/1.15 ${shellTokens.serif}`,
  fontWeight: 500,
  color: shellTokens.ink,
  "@container": { [ONE]: { fontSize: t.type.lg } },
});
export const bannerBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "5px 12px",
  borderRadius: "999px",
  border: "1px solid rgba(226, 196, 137, 0.34)",
  backgroundColor: "rgba(226, 196, 137, 0.12)",
  color: "#ead2a0",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});
export const bannerDetail = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 400,
  lineHeight: 1.25,
  color: "#b8b3a6",
  "@container": { [ONE]: { fontSize: t.type.xs } },
});
export const bannerAction = style({
  position: "relative",
  zIndex: 2,
  whiteSpace: "nowrap",
  "@container": { [ONE]: { gridColumn: "1 / -1", width: "100%", minWidth: 0 } },
});

export const toolbar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
  margin: 0,
});
export const search = style({
  flex: "1 1 280px",
  minWidth: "220px",
  maxWidth: "440px",
  "@container": {
    [ONE]: { flex: "1 1 100%", maxWidth: "none" },
  },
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
export const filterControls = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "10px",
  marginLeft: "auto",
  "@container": {
    [TWO]: { marginLeft: 0 },
    [ONE]: { width: "100%" },
  },
});
export const filterSelect = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [ONE]: { flex: "1 1 100%", width: "auto", minWidth: 0 },
  },
});
export const productTypeSelect = style({
  width: t.size.toolbarSelectMd,
  flexShrink: 0,
  "@container": {
    [ONE]: { flex: "1 1 100%", width: "auto", minWidth: 0 },
  },
});

export const gallery = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(336px, 1fr))",
  gap: "16px",
  "@container": {
    [ONE]: { gridTemplateColumns: "minmax(0, 1fr)", gap: "14px" },
  },
});
export const tileItem = style({
  display: "flex",
  minWidth: 0,
});
export const tile = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
  padding: "14px",
  borderRadius: "16px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: "0 16px 40px rgba(0, 0, 0, 0.40)",
  cursor: "pointer",
  textAlign: "left",
  font: "inherit",
  color: "inherit",
  transition: "border-color 160ms ease, box-shadow 160ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(226, 196, 137, 0.30)",
      boxShadow: "0 20px 48px rgba(0, 0, 0, 0.52)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: "rgba(239, 233, 216, 0.45)",
      backgroundColor: "rgba(24, 24, 30, 0.86)",
      boxShadow:
        "0 18px 42px rgba(0, 0, 0, 0.54), inset 0 0 0 1px rgba(239, 233, 216, 0.16)",
    },
    '&[data-sold-out="true"]': {
      backgroundColor: "rgba(12, 13, 18, 0.66)",
      borderColor: t.glass.divider,
    },
    '&[data-sold-out="true"]:hover': {
      borderColor: "rgba(255, 255, 255, 0.14)",
    },
  },
});
export const stageBox = style({
  position: "relative",
  width: "100%",
  aspectRatio: "4 / 3.05",
  padding: "14px",
  borderRadius: "12px",
  backgroundColor: "rgba(7, 8, 12, 0.62)",
  border: "1px solid rgba(255, 255, 255, 0.06)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  overflow: "hidden",
  perspective: "780px",
});
export const stageMedia = style({
  width: "100%",
  height: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  selectors: {
    "&:hover": { willChange: "transform" },
  },
});
export const copy = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  minWidth: 0,
  flex: 1,
});
export const name = style({
  margin: 0,
  font: `24px/1.18 ${shellTokens.serif}`,
  fontWeight: 500,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    '[data-sold-out="true"] &': {
      color: "rgba(246, 242, 232, 0.48)",
    },
  },
});
export const metaRow = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "12px",
  minWidth: 0,
});
export const product = style({
  fontFamily: t.font.face,
  fontSize: "17px",
  lineHeight: 1.25,
  color: t.color.muted,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  selectors: {
    '[data-sold-out="true"] &': {
      color: "rgba(172, 166, 154, 0.54)",
    },
  },
});
export const remaining = style({
  margin: 0,
  flexShrink: 0,
  fontFamily: t.font.mono,
  fontSize: "17px",
  fontWeight: 500,
  lineHeight: 1.2,
  fontVariantNumeric: "tabular-nums",
  color: "#d4cdbe",
  selectors: {
    '[data-sold-out="true"] &': {
      color: "rgba(172, 166, 154, 0.48)",
    },
  },
});
export const footerRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  marginTop: "6px",
  paddingTop: "12px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});
export const price = style({
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  fontFamily: t.font.face,
  fontSize: "21px",
  fontWeight: 600,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  color: shellTokens.ink,
  selectors: {
    '[data-sold-out="true"] &': {
      color: "rgba(172, 166, 154, 0.42)",
    },
  },
});
export const tileAction = style({
  flexShrink: 0,
  selectors: {
    "&&": {
      minWidth: "118px",
      height: t.size.compact,
      paddingInline: "20px",
      fontSize: t.type.md,
      borderRadius: "999px",
    },
  },
});
export const setFallbackSymbol = style({
  width: "56px",
  height: "56px",
  display: "block",
  backgroundColor: "rgba(246, 242, 232, 0.34)",
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
});
export const setFallbackCode = style({
  font: `32px/1 ${shellTokens.serif}`,
  color: "rgba(246, 242, 232, 0.30)",
  letterSpacing: "0.04em",
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });
export const spinner = style({
  display: "inline-block",
  flex: "none",
  width: "30px",
  height: "30px",
  borderRadius: "50%",
  border: "3px solid #ffffff26",
  borderTopColor: "#e9dcc4",
  "@media": { [standardMotion]: { animation: `${spin} 1s linear infinite` } },
});
export const smallSpinner = style([spinner, { width: "22px", height: "22px" }]);
export const appending = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  padding: "34px 0 0",
  font: `500 19px/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});
export const quiet = style({
  display: "grid",
  placeItems: "center",
  minHeight: "40vh",
  // The library's empty states size their words from here: a 28px title.
  fontSize: t.type.xs,
});
export const loading = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  font: `500 20px/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});

/** Buy packs. */
export const buyItem = style({
  display: "grid",
  gridTemplateColumns: "minmax(0,150px) minmax(0,1fr)",
  gap: "28px",
  alignItems: "start",
  padding: "10px 0 16px",
  selectors: {
    [phone]: {
      gridTemplateColumns: "minmax(0,110px) minmax(0,1fr)",
      gap: "18px",
    },
  },
});
export const buyArt = style({ display: "block" });
export const buyCopy = style({
  display: "grid",
  gap: "8px",
  paddingTop: "24px",
  font: `24px/1.25 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
globalStyle(`${buyCopy} p`, { margin: 0 });
export const buyName = style({ fontSize: "32px" });
export const row = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  padding: "12px 4px",
  font: `26px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});
export const rowLabel = style({ flex: "none" });
export const rowControl = style({ minWidth: 0 });
export const rowError = style({
  margin: "0 4px 6px",
  font: `500 18px/1.25 ${t.font.face}`,
  color: "#ff9d7a",
});
export const changed = style({
  position: "relative",
  margin: "0 4px",
  padding: "8px 0 0",
  font: `400 18px/1.25 ${t.font.face}`,
  color: champagne,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});
export const total = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  fontSize: "30px",
});
export const totalNote = style({
  font: `400 17px/1.25 ${t.font.face}`,
  color: "#d8cfbd",
});
export const lastKnown = style({ color: "#b9b2a3" });
export const struck = style({ color: "#b9b2a3", fontSize: "24px" });
export const stageLine = style({
  margin: "12px 0 0",
  textAlign: "center",
  font: `500 19px/1.3 ${t.font.face}`,
  selectors: {
    '&[data-tone="unknown"]': { color: "#e2c27f" },
    '&[data-tone="known"]': { color: shellTokens.ink },
  },
});

/** Supply vote quiet icon (used in VoteDialog empty/unavailable states). */
export const voteQuietIcon = style({
  width: "48px",
  height: "48px",
  color: champagne,
});
