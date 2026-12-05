import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

const COMPACT_CAL = "events (inline-size < 54rem)";
const NARROW = "events (inline-size < 36rem)";
const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';

const champagne = "#e2c489";
const ink = "#f4efe4";
const muted = "#b3ab9c";
const edge = "rgba(255, 255, 255, 0.10)";
const rule = "rgba(255, 255, 255, 0.08)";
const liveGreen = "#6ee7b7";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const page = style({
  containerName: "events",
  containerType: "inline-size",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "18px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 32px`,
  selectors: {
    [compact]: { paddingBottom: "130px" },
    [phone]: { padding: "18px 16px 140px", gap: "14px" },
  },
});

/* --------------------------------------------------------------------------
 * Top Hero Banner (Supply-style atmospheric glass + live CTA or countdown)
 * -------------------------------------------------------------------------- */
export const banner = style({
  position: "relative",
  overflow: "hidden",
  isolation: "isolate",
  flexShrink: 0,
  display: "grid",
  gridTemplateColumns: "auto minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "14px 22px",
  minHeight: "90px",
  padding: "16px 24px",
  border: `1px solid ${edge}`,
  borderRadius: "16px",
  background:
    "linear-gradient(100deg, rgba(22, 24, 32, 0.90) 0%, rgba(16, 19, 27, 0.84) 52%, rgba(13, 16, 23, 0.88) 100%)",
  backdropFilter: "blur(18px) saturate(135%)",
  WebkitBackdropFilter: "blur(18px) saturate(135%)",
  boxShadow:
    "inset 0 1px 0 rgba(226, 196, 137, 0.22), 0 16px 40px rgba(0, 0, 0, 0.44)",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      inset: 0,
      background:
        "radial-gradient(300px 140px at 48px 50%, rgba(226, 196, 137, 0.20) 0%, rgba(226, 196, 137, 0.06) 44%, transparent 74%)",
      pointerEvents: "none",
      zIndex: 0,
    },
  },
  "@container": {
    [NARROW]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gap: "12px",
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
  transition: "opacity 260ms ease",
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
      opacity: 0.46,
    },
  },
  "@container": {
    [NARROW]: {
      width: "100%",
      selectors: {
        '&[data-loaded="true"]': {
          opacity: 0.24,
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
  borderRight: `1px solid ${rule}`,
  "@container": {
    [NARROW]: { display: "none" },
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
  width: "22px",
  height: "22px",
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
  gap: "4px",
});

export const bannerTitleRow = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexWrap: "wrap",
});

export const bannerTitle = style({
  margin: 0,
  font: `500 24px/1.18 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: ink,
});

export const bannerDetail = style({
  margin: 0,
  fontSize: "15px",
  color: muted,
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "6px",
});

export const bannerRight = style({
  position: "relative",
  zIndex: 2,
  display: "flex",
  alignItems: "center",
  gap: "10px",
  flexShrink: 0,
});

export const livePill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "3px 10px",
  borderRadius: "999px",
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: liveGreen,
  backgroundColor: "rgba(110, 231, 183, 0.12)",
  border: "1px solid rgba(110, 231, 183, 0.34)",
  selectors: {
    "&::before": {
      content: '""',
      width: "6px",
      height: "6px",
      borderRadius: "50%",
      backgroundColor: liveGreen,
      boxShadow: "0 0 8px rgba(110, 231, 183, 0.7)",
    },
  },
});

export const upcomingPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "3px 10px",
  borderRadius: "999px",
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: champagne,
  backgroundColor: "rgba(226, 196, 137, 0.12)",
  border: "1px solid rgba(226, 196, 137, 0.28)",
});

export const fullPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "3px 10px",
  borderRadius: "999px",
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: "#f2c97d",
  backgroundColor: "rgba(242, 201, 125, 0.14)",
  border: "1px solid rgba(242, 201, 125, 0.34)",
});

export const endedPill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "3px 10px",
  borderRadius: "999px",
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: muted,
  backgroundColor: "rgba(255, 255, 255, 0.06)",
  border: `1px solid ${edge}`,
});

export const countdownPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "12px",
  height: "44px",
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(14, 15, 20, 0.78)",
  backdropFilter: "blur(14px)",
  WebkitBackdropFilter: "blur(14px)",
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
});

export const countdownLabel = style({
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: muted,
});

export const countdownUnits = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "6px",
  fontSize: "16px",
  fontWeight: 600,
  color: "#f6f2e9",
});

export const countdownUnit = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "2px",
});

export const countdownSuffix = style({
  fontSize: "12px",
  fontWeight: 500,
  color: muted,
});

export const countdownSep = style({
  color: "rgba(255, 255, 255, 0.24)",
  fontWeight: 400,
});

/* --------------------------------------------------------------------------
 * Calendar Navigation Bar
 * -------------------------------------------------------------------------- */
export const calToolbar = style({
  flexShrink: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  flexWrap: "wrap",
});

export const calNav = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
});

export const navIconBtn = style({
  appearance: "none",
  padding: 0,
  margin: 0,
  width: "36px",
  height: "36px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(18, 21, 29, 0.78)",
  color: ink,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  lineHeight: 0,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.42)",
      backgroundColor: "rgba(26, 30, 40, 0.94)",
    },
    "&:disabled": {
      opacity: 0.35,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const todayBtn = style({
  appearance: "none",
  height: "36px",
  padding: "0 16px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(18, 21, 29, 0.78)",
  color: ink,
  font: `500 14px/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.42)",
      backgroundColor: "rgba(26, 30, 40, 0.94)",
    },
    "&:disabled": {
      opacity: 0.35,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const weekRangeLabel = style({
  margin: 0,
  minWidth: "172px",
  textAlign: "center",
  font: `500 20px/1.2 ${shellTokens.serif}`,
  fontVariantNumeric: "tabular-nums",
  color: ink,
  letterSpacing: "-0.01em",
});

export const inlineCoin = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  fontVariantNumeric: "tabular-nums",
  fontWeight: 600,
  color: ink,
  whiteSpace: "nowrap",
});

export const inlineCoinImg = style({
  width: "16px",
  height: "16px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
  filter: "drop-shadow(0 1px 3px rgba(0, 0, 0, 0.45))",
});

export const tzLabel = style({
  fontSize: "14px",
  color: muted,
});

/* --------------------------------------------------------------------------
 * Full-Width 7-Day Weekly Calendar Grid
 * -------------------------------------------------------------------------- */
export const calendarGrid = style({
  flex: 1,
  minHeight: "420px",
  display: "grid",
  gridTemplateColumns: "repeat(7, minmax(0, 1fr))",
  borderRadius: "16px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(14, 17, 24, 0.76)",
  backdropFilter: "blur(18px)",
  WebkitBackdropFilter: "blur(18px)",
  boxShadow: "0 18px 42px rgba(0, 0, 0, 0.38)",
  overflow: "hidden",
  "@container": {
    [COMPACT_CAL]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      minHeight: "auto",
    },
  },
});

export const dayColumn = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  borderRight: `1px solid ${rule}`,
  selectors: {
    "&:last-child": {
      borderRight: 0,
    },
    '&[data-today="true"]': {
      background:
        "linear-gradient(180deg, rgba(226, 196, 137, 0.08) 0%, rgba(226, 196, 137, 0.02) 100%)",
    },
  },
  "@container": {
    [COMPACT_CAL]: {
      borderRight: 0,
      borderBottom: `1px solid ${rule}`,
      selectors: {
        "&:last-child": {
          borderBottom: 0,
        },
      },
    },
  },
});

export const dayHeader = style({
  position: "relative",
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "8px",
  padding: "14px 14px 12px",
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
  },
});

export const dayName = style({
  fontSize: "13px",
  fontWeight: 600,
  letterSpacing: "0.07em",
  textTransform: "uppercase",
  color: muted,
  selectors: {
    [`${dayColumn}[data-today="true"] &`]: {
      color: champagne,
    },
  },
});

export const dayDate = style({
  fontSize: "17px",
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
  color: ink,
  selectors: {
    [`${dayColumn}[data-today="true"] &`]: {
      color: champagne,
    },
  },
});

export const dayEvents = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "12px 10px 16px",
  flex: 1,
});

export const dayEmpty = style({
  margin: "auto 0",
  textAlign: "center",
  fontSize: "12px",
  color: "rgba(179, 171, 156, 0.42)",
  padding: "12px 0",
});

export const eventCell = style({
  appearance: "none",
  width: "100%",
  textAlign: "left",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "13px 13px 12px",
  borderRadius: "12px",
  border: `1px solid rgba(255, 255, 255, 0.12)`,
  background:
    "linear-gradient(180deg, rgba(31, 36, 49, 0.86) 0%, rgba(22, 26, 36, 0.90) 100%)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 8px 20px rgba(0, 0, 0, 0.28)",
  color: ink,
  fontFamily: t.font.face,
  cursor: "pointer",
  transition:
    "border-color 150ms ease, background 150ms ease, box-shadow 150ms ease, opacity 150ms ease, transform 150ms ease",
  selectors: {
    "&:hover": {
      borderColor: "rgba(226, 196, 137, 0.48)",
      background:
        "linear-gradient(180deg, rgba(40, 46, 62, 0.94) 0%, rgba(28, 33, 46, 0.96) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(226, 196, 137, 0.16), 0 12px 26px rgba(0, 0, 0, 0.36)",
      transform: "translateY(-1px)",
    },
    "&:focus-visible": focus,
    '&[data-state="open"]': {
      borderColor: "rgba(110, 231, 183, 0.52)",
      background:
        "linear-gradient(180deg, rgba(24, 52, 46, 0.82) 0%, rgba(18, 36, 33, 0.88) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(110, 231, 183, 0.18), 0 10px 24px rgba(0, 0, 0, 0.32), 0 0 22px rgba(110, 231, 183, 0.10)",
    },
    '&[data-state="open"]:hover': {
      borderColor: "rgba(110, 231, 183, 0.80)",
      background:
        "linear-gradient(180deg, rgba(28, 60, 53, 0.90) 0%, rgba(21, 43, 39, 0.94) 100%)",
    },
    '&[data-state="full"]': {
      borderColor: "rgba(242, 201, 125, 0.48)",
      background:
        "linear-gradient(180deg, rgba(48, 39, 25, 0.78) 0%, rgba(34, 27, 18, 0.86) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(242, 201, 125, 0.16), 0 10px 24px rgba(0, 0, 0, 0.30)",
    },
    '&[data-state="full"]:hover': {
      borderColor: "rgba(242, 201, 125, 0.74)",
      background:
        "linear-gradient(180deg, rgba(56, 46, 30, 0.88) 0%, rgba(40, 32, 21, 0.92) 100%)",
    },
    '&[data-state="ended"]': {
      opacity: 0.44,
    },
    '&[data-state="ended"]:hover': {
      opacity: 0.88,
    },
  },
});

export const eventCellTop = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "6px",
});

export const eventTime = style({
  fontSize: "13px",
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
  color: muted,
});

export const eventLiveDot = style({
  width: "8px",
  height: "8px",
  borderRadius: "50%",
  backgroundColor: liveGreen,
  boxShadow: "0 0 8px rgba(110, 231, 183, 0.75)",
  flexShrink: 0,
});

export const eventEnteredTag = style({
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: champagne,
});

export const eventTitle = style({
  fontSize: "15px",
  fontWeight: 600,
  lineHeight: 1.26,
  color: ink,
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
});

export const eventMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  flexWrap: "wrap",
  fontSize: "13px",
  color: muted,
  selectors: {
    [`${eventCell}[data-state="open"] &`]: {
      color: liveGreen,
      fontWeight: 500,
    },
    [`${eventCell}[data-state="full"] &`]: {
      color: "#f2c97d",
      fontWeight: 500,
    },
  },
});

/* --------------------------------------------------------------------------
 * SplitStageDialog Event Inspector Content
 * -------------------------------------------------------------------------- */
export const modalShowcase = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "14px",
  width: "100%",
  height: "100%",
  padding: "12px",
});

export const modalCrest = style({
  width: "124px",
  height: "124px",
  borderRadius: "999px",
  border: "1px solid rgba(226, 196, 137, 0.34)",
  background:
    "radial-gradient(circle at 50% 42%, rgba(226, 196, 137, 0.18) 0%, rgba(16, 19, 27, 0.88) 74%)",
  boxShadow:
    "0 18px 42px rgba(0, 0, 0, 0.45), inset 0 1px 0 rgba(255, 244, 218, 0.22)",
  display: "grid",
  placeItems: "center",
  color: champagne,
});

export const modalSetSymbol = style({
  width: "60px",
  height: "60px",
  backgroundColor: champagne,
  maskRepeat: "no-repeat",
  maskPosition: "center",
  maskSize: "contain",
  WebkitMaskRepeat: "no-repeat",
  WebkitMaskPosition: "center",
  WebkitMaskSize: "contain",
});

export const modalPane = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  height: "100%",
  minHeight: 0,
});

export const modalHead = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
});

export const modalTitle = style({
  margin: 0,
  font: `500 26px/1.15 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: ink,
});

export const modalSubtitle = style({
  margin: 0,
  fontSize: "14px",
  color: muted,
});

export const packControlCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "12px 14px",
  borderRadius: "14px",
  backgroundColor: "rgba(14, 17, 24, 0.62)",
  border: "1px solid rgba(255, 255, 255, 0.08)",
});

export const packControlCopy = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const packControlTitle = style({
  fontSize: "14px",
  fontWeight: 500,
  color: ink,
});

export const packControlHint = style({
  fontSize: "12px",
  color: muted,
});

export const pillStepper = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "3px",
  borderRadius: "999px",
  backgroundColor: "rgba(25, 29, 39, 0.92)",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  flexShrink: 0,
});

export const pillStepBtn = style({
  appearance: "none",
  padding: 0,
  width: "28px",
  height: "28px",
  borderRadius: "999px",
  border: 0,
  backgroundColor: "rgba(255, 255, 255, 0.07)",
  color: ink,
  fontSize: "16px",
  lineHeight: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  cursor: "pointer",
  transition: "background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: "rgba(226, 196, 137, 0.24)",
    },
    "&:disabled": {
      opacity: 0.3,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const pillStepVal = style({
  minWidth: "42px",
  textAlign: "center",
  fontVariantNumeric: "tabular-nums",
  fontSize: "13px",
  fontWeight: 600,
  color: ink,
});

export const summaryCard = style({
  padding: "14px 16px",
  borderRadius: "14px",
  backgroundColor: "rgba(14, 17, 24, 0.56)",
  border: "1px solid rgba(255, 255, 255, 0.07)",
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  margin: 0,
});

export const summaryRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  fontSize: "14px",
  color: muted,
});

export const summaryVal = style({
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "5px",
  color: ink,
  fontWeight: 500,
  fontVariantNumeric: "tabular-nums",
});

export const summaryTotalRow = style({
  marginTop: "2px",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  fontSize: "15px",
  fontWeight: 600,
  color: ink,
});

export const modalSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const modalSectionLabel = style({
  fontSize: "12px",
  fontWeight: 500,
  color: muted,
});

export const rosterList = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  maxHeight: "140px",
  overflowY: "auto",
});

export const rosterRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  padding: "7px 10px",
  borderRadius: "8px",
  backgroundColor: "rgba(14, 17, 24, 0.65)",
  border: `1px solid ${rule}`,
  fontSize: "12px",
  color: ink,
});

export const rosterSelf = style({
  color: champagne,
  fontWeight: 600,
});

export const modalFooter = style({
  marginTop: "auto",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
});

export const modalPrimaryBtn = style({
  appearance: "none",
  width: "100%",
  height: "46px",
  borderRadius: "999px",
  border: 0,
  backgroundColor: "#ebe4d5",
  color: "#14171f",
  font: `600 14px/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  cursor: "pointer",
  transition: "background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: "#f6f0e4",
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const modalCancelLink = style({
  appearance: "none",
  border: 0,
  background: "transparent",
  color: muted,
  font: `500 13px/1 ${t.font.face}`,
  padding: "6px 12px",
  cursor: "pointer",
  transition: "color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      color: ink,
    },
    "&:focus-visible": focus,
  },
});
