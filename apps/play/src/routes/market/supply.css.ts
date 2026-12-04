import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";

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
const edge = "rgba(255, 255, 255, 0.11)";
const rule = "rgba(255, 255, 255, 0.08)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "supply",
  containerType: "inline-size",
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
  background:
    "linear-gradient(100deg, rgba(22, 24, 32, 0.90) 0%, rgba(16, 19, 27, 0.84) 52%, rgba(13, 16, 23, 0.88) 100%)",
  backdropFilter: "blur(18px) saturate(135%)",
  WebkitBackdropFilter: "blur(18px) saturate(135%)",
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
  opacity: 0.54,
  filter: "saturate(0.92) contrast(1.04)",
  maskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  WebkitMaskImage:
    "linear-gradient(90deg, transparent 0%, rgba(0, 0, 0, 0.58) 34%, rgba(0, 0, 0, 0.96) 72%, rgba(0, 0, 0, 0.55) 100%)",
  pointerEvents: "none",
  userSelect: "none",
  zIndex: 0,
  "@container": {
    [ONE]: { width: "100%", opacity: 0.28 },
  },
});
export const bannerIconWrap = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  paddingRight: "22px",
  borderRight: `1px solid ${rule}`,
  "@container": {
    [ONE]: { paddingRight: 0, borderRight: 0 },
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
});
export const bannerIcon = style({
  width: "24px",
  height: "24px",
  color: champagne,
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
  font: `24px/1.15 ${shellTokens.serif}`,
  fontWeight: 500,
  color: shellTokens.ink,
  "@container": { [ONE]: { fontSize: "21px" } },
});
export const bannerBadge = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "4px 11px",
  borderRadius: "999px",
  border: "1px solid rgba(226, 196, 137, 0.34)",
  backgroundColor: "rgba(226, 196, 137, 0.12)",
  color: "#ead2a0",
  fontFamily: t.font.face,
  fontSize: "13px",
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
});
export const bannerDetail = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: "15px",
  fontWeight: 400,
  lineHeight: 1.25,
  color: "#b8b3a6",
  "@container": { [ONE]: { fontSize: "14px" } },
});
export const bannerAction = style({
  position: "relative",
  zIndex: 2,
  whiteSpace: "nowrap",
  "@container": { [ONE]: { gridColumn: "1 / -1", width: "100%" } },
});

export const toolbar = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "12px 14px",
  margin: 0,
});
export const search = style({
  flex: "1 1 260px",
  maxWidth: "400px",
  minWidth: 0,
  "@container": {
    [ONE]: { flex: "1 1 100%", maxWidth: "none" },
  },
});
export const filterControls = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "12px",
  marginLeft: "auto",
  "@container": {
    [TWO]: { marginLeft: 0 },
    [ONE]: { width: "100%" },
  },
});
export const filterSelect = style({
  minWidth: "216px",
  "@container": {
    [ONE]: { flex: "1 1 100%", minWidth: 0 },
  },
});
export const productTypeSelect = style({
  minWidth: "260px",
  "@container": {
    [ONE]: { flex: "1 1 100%", minWidth: 0 },
  },
});

export const gallery = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "16px",
  "@container": {
    [TWO]: { gridTemplateColumns: "repeat(2, minmax(0, 1fr))" },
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
  background: "rgba(17, 21, 29, 0.80)",
  backdropFilter: "blur(18px) saturate(135%)",
  WebkitBackdropFilter: "blur(18px) saturate(135%)",
  boxShadow: "0 16px 40px rgba(0, 0, 0, 0.40)",
  cursor: "pointer",
  textAlign: "left",
  font: "inherit",
  color: "inherit",
  transition: "border-color 160ms ease, box-shadow 160ms ease, transform 160ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(226, 196, 137, 0.30)",
      boxShadow: "0 20px 48px rgba(0, 0, 0, 0.52)",
      transform: "translateY(-2px)",
    },
    "&:focus-visible": focus,
    '&[data-selected="true"]': {
      borderColor: "rgba(239, 233, 216, 0.45)",
      backgroundColor: "rgba(24, 24, 30, 0.86)",
      boxShadow:
        "0 18px 42px rgba(0, 0, 0, 0.54), inset 0 0 0 1px rgba(239, 233, 216, 0.16)",
    },
    '&[data-sold-out="true"]': {
      background: "rgba(14, 17, 24, 0.72)",
      borderColor: "rgba(255, 255, 255, 0.08)",
    },
    '&[data-sold-out="true"]:hover': {
      transform: "none",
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
  transform:
    "rotateX(var(--sw-tilt-x, 0deg)) rotateY(var(--sw-tilt-y, 0deg)) scale(var(--sw-tilt-scale, 1))",
  transition: "transform 160ms cubic-bezier(0.22, 1, 0.36, 1)",
  willChange: "transform",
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
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  marginTop: "6px",
  paddingTop: "12px",
  borderTop: `1px solid ${rule}`,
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
      minWidth: "112px",
      height: "44px",
      paddingInline: "20px",
      fontSize: "16px",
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
  font: `22px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const quiet = style({
  display: "grid",
  placeItems: "center",
  minHeight: "40vh",
  // The library's empty states size their words from here: a 28px title.
  fontSize: "12px",
});
export const loading = style({
  display: "flex",
  alignItems: "center",
  gap: "16px",
  font: `24px/1.2 ${shellTokens.serif}`,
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
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  padding: "12px 4px",
  borderTop: `1px solid ${rule}`,
  font: `26px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const rowLabel = style({ flex: "none" });
export const rowControl = style({ minWidth: 0 });
export const rowError = style({
  margin: "0 4px 6px",
  font: `21px/1.25 ${shellTokens.serif}`,
  color: "#ff9d7a",
});
export const changed = style({
  margin: "0 4px",
  padding: "8px 0 0",
  borderTop: `1px solid ${rule}`,
  font: `italic 21px/1.25 ${shellTokens.serif}`,
  color: champagne,
});
export const total = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  fontSize: "30px",
});
export const totalNote = style({
  font: `italic 20px/1.2 ${shellTokens.serif}`,
  color: "#d8cfbd",
});
export const lastKnown = style({ color: "#b9b2a3" });
export const struck = style({ color: "#b9b2a3", fontSize: "24px" });
export const stageLine = style({
  margin: "12px 0 0",
  textAlign: "center",
  font: `22px/1.3 ${shellTokens.serif}`,
  selectors: {
    '&[data-tone="unknown"]': { color: "#e2c27f" },
    '&[data-tone="known"]': { color: shellTokens.ink },
  },
});

/** Supply vote. */
export const vote = style({
  display: "grid",
  gap: "18px",
  minWidth: 0,
});
export const voteHead = style({
  margin: 0,
  display: "flex",
  justifyContent: "space-between",
  gap: "16px",
  flexWrap: "wrap",
  paddingBottom: "12px",
  borderBottom: `1px solid ${rule}`,
  font: `24px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const candidates = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(5, minmax(0,1fr))",
  gap: "14px",
  maxHeight: "min(330px, 46dvh)",
  overflowY: "auto",
  overscrollBehavior: "contain",
  "@media": {
    "(max-width: 900px)": { gridTemplateColumns: "repeat(3, minmax(0,1fr))" },
  },
  // The list scrolls in its own bounded area, as approved, so the count and Save stay below it.
  selectors: {
    [phone]: {
      gridTemplateColumns: "repeat(2, minmax(0,1fr))",
      maxHeight: "min(330px, 40dvh)",
    },
  },
});
export const placeholder = style({
  height: "132px",
  borderRadius: "10px",
  background: "linear-gradient(180deg,#2a2e33,#1d2126)",
});
export const candidate = style({
  appearance: "none",
  position: "relative",
  width: "100%",
  minHeight: "132px",
  display: "grid",
  alignContent: "center",
  justifyItems: "center",
  gap: "8px",
  padding: "30px 10px 16px",
  border: `1px solid #6e6656`,
  borderRadius: "10px",
  background: "linear-gradient(180deg,#10151b,#0b0f14)",
  color: shellTokens.ink,
  textAlign: "center",
  cursor: "pointer",
  selectors: {
    '&[aria-checked="true"]': {
      borderColor: champagne,
      boxShadow: `inset 0 0 0 1px ${champagne}55`,
      background: "linear-gradient(180deg,#1c1f22,#141719)",
    },
    "&:disabled": { opacity: 0.55, cursor: "default" },
    "&:focus-visible": focus,
  },
});
export const box = style({
  position: "absolute",
  top: "12px",
  left: "12px",
  display: "grid",
  placeItems: "center",
  width: "26px",
  height: "26px",
  border: `1.5px solid ${champagne}`,
  borderRadius: "4px",
  color: "#1a1408",
  selectors: {
    [`${candidate}[aria-checked="true"] &`]: { background: champagne },
  },
});
globalStyle(`${box} svg`, { width: "20px", height: "20px", strokeWidth: 3 });
export const candidateCode = style({
  font: `19px/1 ${shellTokens.serif}`,
  letterSpacing: "0.04em",
  color: "#d8cfbd",
});
export const candidateName = style({
  font: `23px/1.15 ${shellTokens.serif}`,
  overflowWrap: "anywhere",
});
export const voteNoMatch = style({
  margin: 0,
  padding: "40px 0",
  textAlign: "center",
  font: `italic 24px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const voteFoot = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  flexWrap: "wrap",
  paddingTop: "14px",
  borderTop: `1px solid ${rule}`,
  font: `24px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
export const voteFootNote = style([voteFoot, { margin: 0 }]);
export const saveVote = style({
  selectors: { "&&": { minWidth: "230px", fontSize: "24px" } },
  "@media": {
    "(pointer: coarse)": { selectors: { "&&": { minHeight: "44PX" } } },
  },
});
export const voteQuiet = style({
  display: "grid",
  justifyItems: "center",
  gap: "14px",
  padding: "60px 0",
  font: `26px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
globalStyle(`${voteQuiet} p`, { margin: 0 });
export const voteQuietIcon = style({
  width: "48px",
  height: "48px",
  color: champagne,
});
export const results = style({
  width: "100%",
  borderCollapse: "collapse",
  border: `1px solid ${rule}`,
  borderRadius: "10px",
  font: `24px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
globalStyle(`${results} th, ${results} td`, {
  padding: "12px 20px",
  textAlign: "left",
  fontWeight: 400,
  borderBottom: `1px solid ${rule}`,
});
globalStyle(`${results} thead th`, { background: "#1a1e22", color: "#e3dccb" });
globalStyle(`${results} td`, { textAlign: "center" });
globalStyle(`${results} thead th:not(:first-child)`, { textAlign: "center" });
