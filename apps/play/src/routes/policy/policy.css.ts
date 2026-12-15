import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const STACKED = "policy-modal (inline-size < 46rem)";
const arrive = cssEase(m.ease.arrive);

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* Standalone public route (/privacy, /terms, /policy) --------------------- */

export const pageScene = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding:
    "max(20px, env(safe-area-inset-top, 0px)) max(16px, env(safe-area-inset-right, 0px)) max(20px, env(safe-area-inset-bottom, 0px)) max(16px, env(safe-area-inset-left, 0px))",
});

export const pageFrame = style({
  width: "min(1040px, 100%)",
  height: "min(760px, 100%)",
  display: "flex",
  flexDirection: "column",
  gap: "12px",
});

export const pageTopBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-start",
});

export const pageBackLink = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "6px 10px",
  borderRadius: t.radius.md,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  textDecoration: "none",
  selectors: {
    "&:hover": {
      color: t.ink.primary,
      backgroundColor: t.glass.control,
    },
    "&:focus-visible": focus,
  },
  "@media": {
    [standardMotion]: {
      transition: `color 140ms ${arrive}, background-color 140ms ${arrive}`,
    },
  },
});

export const pageShell = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  borderRadius: stage.shellRadius,
  border: `1px solid ${stage.shellBorder}`,
  backgroundColor: stage.shellBg,
  background: stage.shellBg,
  boxShadow: stage.shellShadow,
});

/* Modal shell (exact sibling of Account Settings Split-Stage modal) ------- */

export const modalShell = style({
  selectors: {
    "&&": {
      width: "min(1040px, calc(100vw - 32px))",
      height: "min(700px, calc(100dvh - 36PX))",
      borderRadius: stage.shellRadius,
      border: `1px solid ${stage.shellBorder}`,
      backgroundColor: stage.shellBg,
      background: stage.shellBg,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
      boxShadow: stage.shellShadow,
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
});

globalStyle(`${modalShell}[data-presentation="drawer"] > [data-dialog-body]`, {
  overflowY: "hidden",
});

globalStyle(`${modalShell}[data-chrome="bare"] > header`, {
  insetBlockStart: "20px",
  insetInlineEnd: "22px",
  zIndex: 4,
});

globalStyle(
  `${modalShell}[data-presentation="drawer"][data-chrome="bare"] > header`,
  {
    insetBlockStart: "14px",
    insetInlineEnd: "16px",
  },
);

/* Two-column split layout ------------------------------------------------- */

export const splitContainer = style({
  containerName: "policy-modal",
  containerType: "inline-size",
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const splitRoot = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "276px minmax(0, 1fr)",
  "@container": {
    [STACKED]: {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto minmax(0, 1fr)",
    },
  },
});

/* Left navigation & outline rail ------------------------------------------ */

export const rail = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  minHeight: 0,
  padding: "28px 20px 24px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  borderInlineEnd: `1px solid ${stage.paneDivider}`,
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(215, 183, 124, 0.24) transparent",
  userSelect: "none",
  WebkitUserSelect: "none",
  "@container": {
    [STACKED]: {
      padding: "18px 20px 14px",
      borderInlineEnd: 0,
      borderBottom: `1px solid ${stage.paneDivider}`,
      overflowY: "visible",
    },
  },
});

export const logoWrap = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  paddingBlock: "2px 22px",
  "@container": {
    [STACKED]: {
      paddingBlock: "0 12px",
    },
  },
});

export const logo = style({
  width: "30px",
  height: "35px",
  objectFit: "contain",
  "@container": {
    [STACKED]: {
      width: "24px",
      height: "28px",
    },
  },
});

export const docTabs = style({
  display: "flex",
  flexDirection: "column",
  gap: "4px",
  "@container": {
    [STACKED]: {
      flexDirection: "row",
      flexWrap: "wrap",
      justifyContent: "center",
      gap: "6px",
    },
  },
});

export const docTab = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  alignItems: "center",
  gap: "10px",
  width: "100%",
  padding: "10px 12px 10px 16px",
  border: 0,
  borderRadius: "8px",
  background: "transparent",
  color: t.color.muted,
  fontFamily: shellTokens.serif,
  fontSize: "16px",
  fontWeight: 400,
  lineHeight: 1.25,
  textAlign: "left",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `color 180ms ${arrive}, background-color 180ms ${arrive}`,
    },
  },
  selectors: {
    "&:hover": {
      color: shellTokens.ink,
      backgroundColor: "rgba(255, 248, 232, 0.04)",
    },
    "&:focus-visible": focus,
    '&[aria-selected="true"]': {
      color: shellTokens.active,
      fontWeight: 500,
    },
  },
  "@container": {
    [STACKED]: {
      width: "auto",
      padding: "8px 12px",
      fontSize: "14px",
    },
  },
});

export const docTabActiveBg = style({
  position: "absolute",
  inset: 0,
  zIndex: -1,
  borderRadius: "8px",
  background:
    "linear-gradient(90deg, rgba(215, 183, 124, 0.14) 0%, rgba(215, 183, 124, 0.03) 72%, transparent 100%)",
  pointerEvents: "none",
});

export const docTabActiveBar = style({
  position: "absolute",
  left: 0,
  top: "6px",
  bottom: "6px",
  width: "2px",
  borderRadius: "2px",
  background: shellTokens.line,
  boxShadow: "0 0 10px rgba(232, 192, 114, 0.65)",
  pointerEvents: "none",
  "@container": {
    [STACKED]: {
      left: "10px",
      right: "10px",
      top: "auto",
      bottom: 0,
      width: "auto",
      height: "2px",
    },
  },
});

export const docTabDiamond = style({
  width: "6px",
  height: "6px",
  flexShrink: 0,
  transform: "rotate(45deg)",
  backgroundColor: "transparent",
  border: "1px solid transparent",
  "@media": {
    [standardMotion]: {
      transition: `background-color 180ms ${arrive}, box-shadow 180ms ${arrive}`,
    },
  },
  selectors: {
    [`${docTab}[aria-selected="true"] &`]: {
      backgroundColor: shellTokens.line,
      boxShadow: "0 0 8px rgba(232, 192, 114, 0.72)",
    },
  },
  "@container": {
    [STACKED]: {
      display: "none",
    },
  },
});

export const railDivider = style({
  height: "1px",
  marginBlock: "20px 18px",
  flexShrink: 0,
  background: dividerTokens.cutX,
  "@container": {
    [STACKED]: {
      display: "none",
    },
  },
});

export const outlineGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  "@container": {
    [STACKED]: {
      display: "none",
    },
  },
});

export const outlineLabel = style({
  margin: "0 0 8px",
  paddingInline: "16px",
  fontFamily: shellTokens.sans,
  fontSize: "11px",
  fontWeight: 600,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: "rgba(189, 181, 167, 0.56)",
});

export const outlineLink = style({
  position: "relative",
  display: "block",
  width: "100%",
  padding: "6px 12px 6px 16px",
  border: 0,
  borderRadius: "6px",
  background: "transparent",
  color: "rgba(189, 181, 167, 0.76)",
  fontFamily: shellTokens.sans,
  fontSize: "13px",
  fontWeight: 400,
  lineHeight: 1.35,
  textAlign: "left",
  cursor: "pointer",
  "@media": {
    [standardMotion]: {
      transition: `color 160ms ${arrive}, background-color 160ms ${arrive}`,
    },
  },
  selectors: {
    "&:hover": {
      color: shellTokens.ink,
      backgroundColor: "rgba(255, 248, 232, 0.035)",
    },
    "&:focus-visible": focus,
    '&[data-active="true"]': {
      color: "#d7b77c",
      fontWeight: 500,
    },
  },
});

export const outlineActiveTick = style({
  position: "absolute",
  left: "4px",
  top: "7px",
  bottom: "7px",
  width: "2px",
  borderRadius: "2px",
  background: "#d7b77c",
  pointerEvents: "none",
});

/* Right reading pane ------------------------------------------------------ */

export const readerPane = style({
  position: "relative",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  backgroundColor: stage.controlsBg,
});

export const readingScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  padding: "36px 48px 44px 44px",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(215, 183, 124, 0.28) transparent",
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
  },
  "@container": {
    [STACKED]: {
      padding: "24px 22px 32px",
    },
  },
});

export const readingContent = style({
  maxWidth: "62ch",
});

export const docHeading = style({
  margin: 0,
  paddingRight: "36px",
  fontFamily: shellTokens.serif,
  fontSize: "30px",
  fontWeight: 500,
  lineHeight: 1.18,
  letterSpacing: "-0.015em",
  color: shellTokens.ink,
  "@container": {
    [STACKED]: {
      fontSize: "25px",
    },
  },
});

export const lead = style({
  margin: "12px 0 0",
  fontFamily: shellTokens.sans,
  fontSize: "14.5px",
  lineHeight: 1.62,
  color: t.color.muted,
});

/* Plain-English "At a glance" summary card -------------------------------- */

export const summaryCard = style({
  marginTop: "22px",
  padding: "16px 20px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 244, 214, 0.10)",
  background: "rgba(12, 16, 23, 0.48)",
  scrollMarginTop: "24px",
});

export const summaryHeading = style({
  margin: "0 0 10px",
  fontFamily: shellTokens.serif,
  fontSize: "14px",
  fontWeight: 500,
  letterSpacing: "0.01em",
  color: "#d7b77c",
});

export const summaryList = style({
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "grid",
  gap: "8px",
});

export const summaryItem = style({
  position: "relative",
  paddingLeft: "18px",
  fontFamily: shellTokens.sans,
  fontSize: "13.5px",
  lineHeight: 1.5,
  color: "rgba(238, 231, 219, 0.90)",
});

globalStyle(`${summaryItem}::before`, {
  content: '""',
  position: "absolute",
  left: "2px",
  top: "0.52em",
  width: "5px",
  height: "5px",
  background: "#d7b77c",
  transform: "rotate(45deg)",
});

/* Document sections ------------------------------------------------------- */

export const part = style({
  position: "relative",
  marginTop: "28px",
  paddingTop: "24px",
  scrollMarginTop: "24px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const partHeading = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "19px",
  fontWeight: 500,
  lineHeight: 1.28,
  color: "#e6cfa0",
  "@container": {
    [STACKED]: {
      fontSize: "17.5px",
    },
  },
});

export const body = style({
  margin: "10px 0 0",
  fontFamily: shellTokens.sans,
  fontSize: "14px",
  lineHeight: 1.65,
  color: "rgba(238, 231, 219, 0.86)",
});

export const promises = style({
  margin: "12px 0 0",
  padding: 0,
  listStyle: "none",
  display: "grid",
  gap: "10px",
});

export const promise = style({
  position: "relative",
  paddingLeft: "20px",
  fontFamily: shellTokens.sans,
  fontSize: "14px",
  lineHeight: 1.6,
  color: "rgba(238, 231, 219, 0.86)",
});

export const itemTitle = style({
  fontWeight: 600,
  color: shellTokens.ink,
});

/** Small gold diamond marker matching Spellwake's shell vocabulary. */
globalStyle(`${promise}::before`, {
  content: '""',
  position: "absolute",
  left: "3px",
  top: "0.56em",
  width: "5px",
  height: "5px",
  background: "#d7b77c",
  transform: "rotate(45deg)",
});

/** Required third-party legal wording, recessed with a brushed-gold left rule. */
export const quoted = style({
  margin: "12px 0 0",
  padding: "14px 18px",
  borderLeft: "2px solid #d7b77c",
  borderRadius: "0 8px 8px 0",
  background: "rgba(10, 14, 20, 0.72)",
  fontFamily: shellTokens.sans,
  fontSize: "13.5px",
  lineHeight: 1.6,
  color: shellTokens.ink,
});

export const linkRow = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "18px",
  marginTop: "10px",
});

export const link = style({
  display: "inline-block",
  marginTop: "10px",
  fontFamily: shellTokens.sans,
  fontSize: "13.5px",
  lineHeight: 1.4,
  color: "#d7b77c",
  textDecoration: "underline",
  textUnderlineOffset: "3px",
  textDecorationThickness: "1px",
  overflowWrap: "anywhere",
  selectors: {
    [`${linkRow} &`]: { marginTop: 0 },
    "&:hover": { color: shellTokens.active },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "3px",
      borderRadius: "2px",
    },
  },
});
