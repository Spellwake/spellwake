import { keyframes, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerRight,
  dividerTokens,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

const COMPACT_CAL = "events (inline-size < 54rem)";
const NARROW = "events (inline-size < 36rem)";
const phone = ':root[data-device="phone"] &';
const compact = ':root[data-shell="compact"] &';

const champagne = t.ink.gold;
const ink = t.ink.primary;
const muted = t.ink.muted;
const edge = t.glass.border;
const rule = t.glass.divider;
const liveGreen = t.status.liveInk;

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
  overflowY: "hidden",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  selectors: {
    [compact]: { overflowY: "auto", paddingBottom: "130px" },
    [phone]: { overflowY: "auto", padding: "18px 16px 140px", gap: "14px" },
  },
  "@container": {
    [COMPACT_CAL]: {
      overflowY: "auto",
    },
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
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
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

export const bannerIconWrap = style([
  dividerRight,
  {
    zIndex: 2,
    display: "flex",
    alignItems: "center",
    paddingRight: "22px",
    "@container": {
      [NARROW]: { display: "none" },
    },
  },
]);

export const bannerIconBadge = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  width: "50px",
  height: "50px",
  borderRadius: "999px",
  border: "1px solid rgba(226, 196, 137, 0.34)",
  background:
    "radial-gradient(circle at 50% 45%, rgba(226, 196, 137, 0.16) 0%, rgba(12, 13, 18, 0.90) 72%)",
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
            "radial-gradient(circle at 50% 45%, rgba(232, 192, 114, 0.30) 0%, rgba(18, 19, 25, 0.92) 74%)",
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

export const bannerTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.18 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: ink,
});

export const bannerDetail = style({
  margin: 0,
  fontSize: t.type.sm,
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

const skeletonBreathe = keyframes({
  "0%, 100%": { opacity: 0.45 },
  "50%": { opacity: 0.8 },
});

const skeletonBarBase = {
  borderRadius: t.radius.sm,
  "@media": {
    [standardMotion]: {
      animation: `${skeletonBreathe} 1.8s ease-in-out infinite`,
    },
  },
} as const;

export const bannerSkeletonIcon = style({
  width: "50px",
  height: "50px",
  borderRadius: "999px",
  backgroundColor: t.glass.recessed,
  border: `1px solid ${t.glass.divider}`,
  "@media": {
    [standardMotion]: {
      animation: `${skeletonBreathe} 1.8s ease-in-out infinite`,
    },
  },
});

export const bannerSkeletonTitle = style({
  ...skeletonBarBase,
  height: "24px",
  width: "min(280px, 68%)",
  backgroundColor: t.chrome.hover,
});

export const bannerSkeletonDetail = style({
  ...skeletonBarBase,
  height: "14px",
  width: "min(360px, 84%)",
  backgroundColor: t.glass.divider,
});

export const bannerSkeletonPill = style({
  ...skeletonBarBase,
  width: t.size.toolbarAction,
  height: "48px",
  borderRadius: t.radius.pill,
  backgroundColor: t.glass.recessed,
  border: `1px solid ${t.glass.divider}`,
});

export const calendarSkeletonCell = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  padding: "11px 12px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  "@media": {
    [standardMotion]: {
      animation: `${skeletonBreathe} 1.8s ease-in-out infinite`,
    },
  },
});

export const calendarSkeletonTime = style({
  height: "12px",
  width: "44%",
  borderRadius: t.radius.sm,
  backgroundColor: t.glass.divider,
});

export const calendarSkeletonTitle = style({
  height: "15px",
  width: "82%",
  borderRadius: t.radius.sm,
  backgroundColor: t.chrome.hover,
});

export const calendarSkeletonMeta = style({
  height: "12px",
  width: "58%",
  borderRadius: t.radius.sm,
  backgroundColor: t.glass.divider,
});

export const srOnly = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
});

export const countdownPill = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "12px",
  minWidth: "232px",
  height: "48px",
  padding: "0 20px",
  borderRadius: t.radius.pill,
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  fontFamily: t.font.face,
  fontVariantNumeric: "tabular-nums",
});

export const countdownLabel = style({
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  whiteSpace: "nowrap",
  color: muted,
});

export const countdownUnits = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "6px",
  fontSize: t.type.md,
  fontWeight: 600,
  color: "#f6f2e9",
});

export const countdownUnit = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "2px",
});

export const countdownSuffix = style({
  fontSize: t.type.xs,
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
  width: t.size.compactAction,
  height: t.size.compactAction,
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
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
      backgroundColor: t.glass.elevated,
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
  height: t.size.compactAction,
  padding: "0 18px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.control,
  backdropFilter: t.glass.blurControl,
  WebkitBackdropFilter: t.glass.blurControl,
  color: ink,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  transition: "border-color 140ms ease, color 140ms ease, background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(226, 196, 137, 0.42)",
      backgroundColor: t.glass.elevated,
    },
    "&:disabled": {
      opacity: 0.35,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});

export const weekRangeSlot = style({
  position: "relative",
  minWidth: "196px",
  height: "34px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  overflow: "hidden",
});

export const weekRangeLabel = style({
  margin: 0,
  textAlign: "center",
  whiteSpace: "nowrap",
  font: `500 ${t.type.xl}/1.2 ${shellTokens.serif}`,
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
  color: "inherit",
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
  fontSize: t.type.sm,
  color: muted,
});

/* --------------------------------------------------------------------------
 * Full-Width 7-Day Weekly Calendar Grid
 * -------------------------------------------------------------------------- */
export const calendarShell = style({
  position: "relative",
  flex: "1 1 0",
  minHeight: "320px",
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.xl,
  border: `1px solid ${edge}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow: t.shadow.panel,
  overflow: "hidden",
  "@container": {
    [COMPACT_CAL]: {
      flex: "0 0 auto",
      minHeight: "auto",
    },
  },
});

export const calendarGrid = style({
  flex: 1,
  width: "100%",
  height: "100%",
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "repeat(7, minmax(0, 1fr))",
  willChange: "transform, opacity",
  "@container": {
    [COMPACT_CAL]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      height: "auto",
      minHeight: "auto",
    },
  },
});

export const dayColumn = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
  height: "100%",
  overflow: "hidden",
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
    "&:last-child::after": {
      display: "none",
    },
    '&[data-today="true"]': {
      background:
        "linear-gradient(180deg, rgba(226, 196, 137, 0.08) 0%, rgba(226, 196, 137, 0.02) 100%)",
    },
  },
  "@container": {
    [COMPACT_CAL]: {
      height: "auto",
      overflow: "visible",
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
        "&:last-child::after": {
          display: "none",
        },
      },
    },
  },
});

export const dayHeader = style({
  position: "relative",
  flexShrink: 0,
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
  fontSize: t.type.xs,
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
  fontSize: t.type.md,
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
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(180, 165, 130, 0.32) transparent",
  "@container": {
    [COMPACT_CAL]: {
      overflowY: "visible",
    },
  },
});

export const dayEmpty = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  margin: 0,
  textAlign: "center",
  fontSize: t.type.xs,
  color: "rgba(179, 171, 156, 0.42)",
  padding: "12px 0",
  selectors: {
    "&::before": {
      content: '""',
      flex: "2 1 0",
    },
    "&::after": {
      content: '""',
      flex: "3 1 0",
    },
  },
});

export const eventCell = style({
  appearance: "none",
  flexShrink: 0,
  width: "100%",
  minHeight: "124px",
  textAlign: "left",
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  padding: "13px 13px 12px",
  borderRadius: "12px",
  border: `1px solid ${edge}`,
  background:
    "linear-gradient(180deg, rgba(26, 28, 35, 0.84) 0%, rgba(18, 19, 25, 0.88) 100%)",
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
        "linear-gradient(180deg, rgba(34, 36, 45, 0.92) 0%, rgba(24, 26, 33, 0.95) 100%)",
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
  fontSize: t.type.xs,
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
  fontSize: t.type.xs,
  fontWeight: 600,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: champagne,
});

export const eventTitle = style({
  fontSize: t.type.md,
  fontWeight: 600,
  lineHeight: 1.26,
  color: ink,
  flexShrink: 0,
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
});

export const eventMeta = style({
  marginTop: "auto",
  display: "flex",
  alignItems: "center",
  gap: "5px",
  flexWrap: "wrap",
  minWidth: 0,
  fontSize: t.type.sm,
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

export const eventMetaStack = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "2px",
  minWidth: 0,
  width: "100%",
});

export const eventMetaOwnership = style({
  fontSize: t.type.xs,
  lineHeight: 1.25,
  color: muted,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
  maxWidth: "100%",
});

export const eventMetaCost = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  whiteSpace: "nowrap",
  lineHeight: 1.25,
});

/* --------------------------------------------------------------------------
 * SplitStageDialog Event Inspector Content
 * -------------------------------------------------------------------------- */
export const modalShowcase = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  width: "100%",
  height: "100%",
  padding: 0,
});

export const modalCardFrame = style({
  position: "relative",
  height: "100%",
  maxHeight: "312px",
  maxWidth: "100%",
  aspectRatio: "5 / 7",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});

export const modalPane = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  height: "100%",
  minHeight: 0,
  overflow: "hidden",
});

export const modalScrollBody = style({
  flex: "1 1 auto",
  minHeight: 0,
  overflowY: "auto",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  paddingRight: "2px",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const modalHead = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  paddingRight: "34px",
});

export const modalTitle = style({
  margin: 0,
  font: `500 ${t.type.display}/1.15 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: ink,
});

export const modalSubtitle = style({
  margin: 0,
  fontSize: t.type.sm,
  color: muted,
});

export const summaryCard = style({
  padding: "14px 16px",
  borderRadius: t.radius.lg,
  backgroundColor: t.glass.recessed,
  border: `1px solid ${rule}`,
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
  fontSize: t.type.sm,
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
  fontSize: t.type.md,
  fontWeight: 600,
  color: ink,
});

export const modalSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  marginTop: "8px",
});

export const modalSectionLabel = style({
  fontSize: t.type.xs,
  fontWeight: 500,
  color: muted,
});

export const modalFooter = style({
  flexShrink: 0,
  marginTop: "auto",
  paddingTop: "4px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "10px",
});

export const modalPrimaryBtn = style({
  appearance: "none",
  minWidth: "232px",
  height: "48px",
  padding: "0 20px",
  borderRadius: t.radius.pill,
  border: 0,
  backgroundColor: t.ink.ivory,
  color: t.ink.inverse,
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "7px",
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "background-color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: t.ink.ivoryHover,
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
    "&:focus-visible": focus,
  },
});
