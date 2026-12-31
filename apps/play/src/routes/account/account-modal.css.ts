import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottom,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const compact = ':root[data-shell="compact"] &';
const STACKED = "account-modal (inline-size < 46rem)";
const LEDGER_COMPACT = "account-right (inline-size < 28rem)";
const arrive = cssEase(m.ease.arrive);

const hairline = "rgba(248, 234, 204, 0.14)";
const hairlineStrong = "rgba(232, 196, 122, 0.46)";
const subtleHover = "rgba(255, 248, 232, 0.045)";
const quietInk = t.color.muted;
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/* Modal shell ------------------------------------------------------------- */

export const modalShell = style({
  selectors: {
    "&&": {
      width: "1020px",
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
    [compact]: {
      width: "min(460px, calc(100% - 24px))",
      height: "min(90dvh, 760PX)",
    },
  },
});

globalStyle(`${modalShell} > [data-dialog-body]`, {
  containerName: "account-modal",
  containerType: "inline-size",
  padding: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

globalStyle(
  `${modalShell}[data-presentation="drawer"] > [data-dialog-body], :root[data-shell="compact"] ${modalShell} > [data-dialog-body]`,
  {
    overflowY: "auto",
    overscrollBehavior: "contain",
  },
);

globalStyle(`${modalShell}[data-chrome="bare"] > header`, {
  insetBlockStart: "22px",
  insetInlineEnd: "24px",
  zIndex: 4,
});

globalStyle(`${modalShell}[data-presentation="drawer"][data-chrome="bare"] > header`, {
  insetBlockStart: "14px",
  insetInlineEnd: "16px",
});

/* Two-column split container ---------------------------------------------- */

export const splitRoot = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 36%) minmax(0, 64%)",
  "@container": {
    [STACKED]: {
      flex: "none",
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto auto",
    },
  },
});

/* Left pane: Atmospheric player card -------------------------------------- */

export const heroPane = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  padding: "24px 16px 28px",
  overflow: "hidden",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      insetInlineEnd: 0,
      width: "1px",
      zIndex: 4,
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@container": {
    [STACKED]: {
      gap: "12px",
      padding: "24px 20px 22px",
      selectors: {
        "&::after": {
          top: "auto",
          bottom: 0,
          insetInlineStart: "4px",
          insetInlineEnd: "4px",
          width: "auto",
          height: "1px",
          background: dividerTokens.cutX,
        },
      },
    },
  },
});

export const heroContent = style({
  position: "relative",
  zIndex: 1,
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "18px",
  "@container": {
    [STACKED]: {
      gap: "12px",
    },
  },
});

export const heroPortraitSlot = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
  borderRadius: "50%",
});

export const heroUsername = style({
  margin: "-14px 0 0",
  maxWidth: "100%",
  textAlign: "center",
  font: `500 30px/1.18 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: shellTokens.ink,
  textShadow: "0 2px 18px rgba(0, 0, 0, 0.72)",
  overflowWrap: "anywhere",
  "@container": {
    [STACKED]: {
      marginTop: "-8px",
      fontSize: "26px",
    },
  },
});

export const heroActionSlot = style({
  minHeight: "44px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});

export const restrictionFooter = style({
  position: "absolute",
  left: "20px",
  right: "20px",
  bottom: "22px",
  zIndex: 1,
  display: "flex",
  justifyContent: "center",
  "@container": {
    [STACKED]: {
      position: "static",
      marginTop: "6px",
    },
  },
});

export const restrictionBadge = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  maxWidth: "100%",
  padding: "6px 13px",
  borderRadius: "999px",
  border: "1px solid rgba(232, 196, 122, 0.28)",
  background: "rgba(212, 165, 92, 0.12)",
  backdropFilter: "blur(8px)",
  color: "rgba(244, 218, 164, 0.94)",
  font: `500 ${t.type.sm}/1.15 ${t.font.face}`,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12)",
});

export const restrictionDot = style({
  width: "5px",
  height: "5px",
  borderRadius: "50%",
  background: "#dfa84f",
  boxShadow: "0 0 8px rgba(223, 168, 79, 0.55)",
  flexShrink: 0,
});

export const heroAction = style({
  selectors: {
    "&&": {
      height: t.size.compact,
      paddingInline: "22px",
      fontSize: t.type.md,
      fontFamily: t.font.face,
      fontWeight: 500,
      letterSpacing: "0.005em",
      borderColor: "rgba(248, 234, 204, 0.34)",
      background:
        "linear-gradient(180deg, rgba(16, 22, 34, 0.64) 0%, rgba(9, 13, 21, 0.74) 100%)",
      boxShadow:
        "inset 0 1px 0 rgba(255, 248, 228, 0.20), 0 10px 26px rgba(0, 0, 0, 0.48)",
    },
    "&&:enabled:hover": {
      borderColor: hairlineStrong,
      background:
        "linear-gradient(180deg, rgba(28, 36, 52, 0.78) 0%, rgba(14, 19, 29, 0.84) 100%)",
    },
  },
  "@media": {
    [touch]: {
      selectors: { "&&": { minHeight: `max(44px, ${TOUCH_TARGET})` } },
    },
  },
});

/* Right pane: Overview & in-place sub-views ------------------------------- */

export const rightPane = style({
  containerName: "account-right",
  containerType: "inline-size",
  position: "relative",
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  padding: "24px 36px 20px",
  backgroundColor: stage.controlsBg,
  background: stage.controlsBg,
  "@container": {
    [STACKED]: {
      padding: "22px 22px 24px",
    },
  },
});

export const paneMotion = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const viewHeader = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "42px",
  paddingInlineEnd: "44px",
  flexShrink: 0,
});

export const viewTitle = style({
  margin: 0,
  font: `500 34px/1.12 ${shellTokens.serif}`,
  letterSpacing: "-0.015em",
  color: shellTokens.ink,
  "@container": {
    [STACKED]: {
      fontSize: "28px",
    },
  },
});

export const subViewHeader = style([
  dividerBottom,
  {
    display: "flex",
    alignItems: "center",
    gap: "12px",
    minHeight: "42px",
    paddingInlineEnd: "44px",
    paddingBottom: "16px",
    flexShrink: 0,
  },
]);

export const backButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  height: t.size.compactAction,
  padding: "0 12px 0 8px",
  borderRadius: "8px",
  border: `1px solid transparent`,
  background: "transparent",
  color: quietInk,
  font: `500 ${t.type.sm}/1 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      color: shellTokens.ink,
      background: subtleHover,
      borderColor: hairline,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.42,
      cursor: "default",
    },
  },
  "@media": {
    [touch]: { minHeight: `max(${t.size.compactAction}, ${TOUCH_TARGET})` },
    [standardMotion]: {
      transition: `color ${m.duration.feedback}s ${arrive}, background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const subViewTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const subViewDivider = style({
  width: "1px",
  height: "18px",
  background: dividerTokens.cutY,
  flexShrink: 0,
});

/* Overview: Avatar frame picker ------------------------------------------- */

export const overviewScroll = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(212, 182, 121, 0.36) transparent",
});

export const frameSection = style({
  marginTop: "12px",
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const sectionLabel = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.2 ${t.font.face}`,
  color: shellTokens.ink,
  letterSpacing: "0.005em",
});

export const carouselWrap = style({
  display: "flex",
  alignItems: "center",
  gap: "8px",
  minWidth: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const frameCarousel = style({
  position: "relative",
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexWrap: "nowrap",
  alignItems: "stretch",
  gap: "10px",
  overflowX: "auto",
  scrollSnapType: "x proximity",
  padding: "2px 4px 4px",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": {
      display: "none",
    },
  },
});

export const carouselNav = style({
  appearance: "none",
  flexShrink: 0,
  width: "46px",
  height: "46px",
  padding: 0,
  marginBottom: "18px",
  borderRadius: "999px",
  display: "grid",
  placeItems: "center",
  lineHeight: 0,
  border: `1px solid rgba(248, 234, 204, 0.28)`,
  background: "rgba(14, 19, 28, 0.86)",
  backdropFilter: "blur(10px)",
  WebkitBackdropFilter: "blur(10px)",
  color: shellTokens.ink,
  boxShadow: "0 6px 18px rgba(0, 0, 0, 0.48)",
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": {
      borderColor: hairlineStrong,
      color: shellTokens.active,
      background: "rgba(24, 32, 46, 0.94)",
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.26,
      cursor: "default",
    },
  },
  "@media": {
    [touch]: {
      width: `max(46px, ${TOUCH_TARGET})`,
      height: `max(46px, ${TOUCH_TARGET})`,
    },
    [standardMotion]: {
      transition: `border-color ${m.duration.feedback}s ${arrive}, background-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}, opacity ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const carouselNavIconPrev = style({
  display: "block",
  transform: "translateX(-1px)",
});

export const carouselNavIconNext = style({
  display: "block",
  transform: "translateX(1px)",
});

export const frameOption = style({
  appearance: "none",
  position: "relative",
  flex: "0 0 auto",
  scrollSnapAlign: "center",
  minWidth: "152px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  padding: "8px 10px 10px",
  borderRadius: "12px",
  border: "1px solid transparent",
  background: "transparent",
  color: shellTokens.ink,
  userSelect: "none",
  WebkitUserSelect: "none",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: subtleHover,
      borderColor: hairline,
    },
    "&:focus-visible": focus,
    '&[aria-checked="true"]': {
      background:
        "linear-gradient(180deg, rgba(232, 196, 122, 0.08) 0%, rgba(232, 196, 122, 0.02) 100%)",
      borderColor: "rgba(232, 196, 122, 0.30)",
    },
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${m.duration.feedback}s ${arrive}, border-color ${m.duration.feedback}s ${arrive}, opacity ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const framePreviewWrap = style({
  position: "relative",
  display: "grid",
  placeItems: "center",
});

export const frameCheck = style({
  position: "absolute",
  right: "4px",
  bottom: "4px",
  zIndex: 2,
  width: "26px",
  height: "26px",
  borderRadius: "999px",
  display: "grid",
  placeItems: "center",
  background: "linear-gradient(180deg, #fae5b2 0%, #c89a4d 100%)",
  color: "#151008",
  border: "2px solid #0d1118",
  boxShadow: "0 3px 10px rgba(0, 0, 0, 0.58)",
});

export const frameLabel = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  color: quietInk,
  textAlign: "center",
  selectors: {
    [`${frameOption}[aria-checked="true"] &`]: {
      color: shellTokens.active,
    },
    [`${frameOption}:hover:not(:disabled) &`]: {
      color: shellTokens.ink,
    },
  },
});

/* Overview: Hairline-divided settings rows -------------------------------- */

export const rowList = style([
  dividerTop,
  {
    marginTop: "12px",
    display: "flex",
    flexDirection: "column",
  },
]);

const baseRow = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "56px",
  padding: "8px 6px",
} as const;

export const staticRow = style([
  dividerBottom,
  {
    ...baseRow,
  },
]);

export const interactiveRow = style([
  dividerBottom,
  {
    ...baseRow,
    appearance: "none",
    width: "100%",
    border: 0,
    borderRadius: "6px",
  background: "transparent",
  color: shellTokens.ink,
  textAlign: "start",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: subtleHover,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.42,
      cursor: "default",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${m.duration.feedback}s ${arrive}, color ${m.duration.feedback}s ${arrive}`,
    },
  },
  },
]);

export const dangerRow = style({
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(148, 42, 34, 0.14)",
    },
  },
});

export const rowLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  minWidth: 0,
});

export const rowIcon = style({
  width: "24px",
  height: "24px",
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  color: "rgba(246, 233, 211, 0.84)",
});

export const dangerIcon = style({
  color: "rgba(232, 152, 140, 0.82)",
});

export const patreonMark = style({
  display: "block",
  width: "21px",
  height: "21px",
  color: "currentColor",
});

export const rowCopy = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const rowTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.2 ${t.font.face}`,
  color: shellTokens.ink,
});

export const dangerRowTitle = style({
  color: "#e6b4ac",
});

export const rowStatus = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: quietInk,
});

export const rowActionButton = style({
  selectors: {
    "&&": {
      height: t.size.compactAction,
      paddingInline: "18px",
      fontSize: t.type.sm,
      fontFamily: t.font.face,
      fontWeight: 500,
      flexShrink: 0,
    },
  },
  "@media": {
    [touch]: {
      selectors: { "&&": { minHeight: `max(${t.size.compactAction}, ${TOUCH_TARGET})` } },
    },
  },
});

export const linkAction = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: t.size.compactAction,
  padding: "0 10px",
  border: "1px solid transparent",
  borderRadius: "8px",
  background: "transparent",
  color: shellTokens.ink,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  flexShrink: 0,
  selectors: {
    "&:hover:not(:disabled)": {
      color: shellTokens.active,
      background: subtleHover,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.38,
      cursor: "default",
    },
  },
  "@media": {
    [touch]: { minHeight: `max(${t.size.compactAction}, ${TOUCH_TARGET})` },
    [standardMotion]: {
      transition: `color ${m.duration.feedback}s ${arrive}, background-color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const chevronIcon = style({
  color: quietInk,
  flexShrink: 0,
  selectors: {
    [`${interactiveRow}:hover:not(:disabled) &`]: {
      color: shellTokens.ink,
    },
  },
});

/* Sub-View 1: Change Artwork ---------------------------------------------- */

export const subViewBody = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  paddingTop: "18px",
});

export const artSearchField = style({});
globalStyle(`${artSearchField} input`, {
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 400,
});

export const artGrid = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(min(100%, 152px), 1fr))",
  alignContent: "start",
  gap: "12PX",
  margin: "16px -6px 0",
  padding: "4px 6px 8px",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(212, 182, 121, 0.36) transparent",
});

export const artScrollViewport = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  margin: "16px -6PX 0",
  padding: "4PX 6PX 8PX",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(212, 182, 121, 0.36) transparent",
  "@container": {
    [STACKED]: {
      flex: "none",
      height: "min(52dvh, 420PX)",
    },
  },
});

export const artVirtualCanvas = style({
  position: "relative",
  width: "100%",
});

export const artVirtualWindow = style({
  position: "absolute",
  top: 0,
  left: 0,
  right: 0,
  display: "grid",
  alignContent: "start",
});

export const artTile = style({
  appearance: "none",
  display: "flex",
  flexDirection: "column",
  gap: "5PX",
  padding: 0,
  border: 0,
  background: "transparent",
  color: shellTokens.ink,
  textAlign: "start",
  cursor: "pointer",
  selectors: { "&:focus-visible": { outline: "none" } },
});

export const artCaption = style({
  display: "flex",
  flexDirection: "column",
  gap: "2PX",
  minHeight: "32PX",
  overflow: "hidden",
});

export const artFrame = style({
  position: "relative",
  display: "block",
  width: "100%",
  aspectRatio: "626 / 457",
  overflow: "hidden",
  borderRadius: "8px",
  border: `1px solid ${hairline}`,
  outline: "2px solid transparent",
  outlineOffset: "1px",
  background: "#0d131c",
  selectors: {
    [`${artTile}:hover &`]: { outlineColor: "rgba(242, 222, 176, 0.62)" },
    [`${artTile}:focus-visible &`]: { outlineColor: t.color.focus },
  },
  "@media": {
    [standardMotion]: {
      transition: `outline-color ${m.duration.feedback}s ${arrive}`,
    },
  },
});

export const artImageSkeleton = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  display: "block",
});

globalStyle(`${artFrame} > img`, {
  position: "relative",
  zIndex: 1,
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  opacity: 0,
  "@media": {
    [standardMotion]: {
      transition: `opacity ${m.duration.settle}s ${arrive}`,
    },
  },
});

globalStyle(`${artFrame} > img[data-loaded="true"]`, {
  opacity: 1,
});

globalStyle(`${artTile}:hover ${artFrame} > img[data-loaded="true"]`, {
  "@media": {
    [standardMotion]: {
      transform: "scale(1.04)",
      transition: `opacity ${m.duration.settle}s ${arrive}, transform ${m.duration.scene}s ${arrive}`,
    },
  },
});

export const artName = style({
  font: `500 13PX/1.25 ${t.font.face}`,
  color: shellTokens.ink,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const artArtist = style({
  font: `400 11.5PX/1.2 ${t.font.face}`,
  color: quietInk,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const artSkeletonFrame = style({
  width: "100%",
  aspectRatio: "626 / 457",
  borderRadius: "8px",
  overflow: "hidden",
});

export const emptyBox = style({
  flex: 1,
  minHeight: "200px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  padding: "16px",
  textAlign: "center",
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

export const emptyTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.face}`,
  color: shellTokens.ink,
});

export const emptySub = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: quietInk,
});

export const cropContainer = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
});

export const cropStage = style({
  position: "relative",
  width: "min(100%, 300px)",
  aspectRatio: "1",
  flexShrink: 1,
  minHeight: "180PX",
  overflow: "hidden",
  borderRadius: "10px",
  border: `1px solid ${hairlineStrong}`,
  background: "#05080c",
  cursor: "grab",
  touchAction: "none",
  boxShadow: "0 14px 34px rgba(0, 0, 0, 0.52)",
  selectors: {
    "&:active": { cursor: "grabbing" },
    "&:focus-visible": focus,
  },
});

export const cropShade = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  background:
    "radial-gradient(circle closest-side, transparent calc(100% - 1.5px), rgba(5, 8, 12, 0.68) 100%)",
});

export const cropGuide = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  borderRadius: "50%",
  border: "1.5px solid rgba(250, 236, 206, 0.88)",
  backgroundImage:
    "linear-gradient(to right, transparent calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% + 0.5px), transparent calc(33.33% + 0.5px), transparent calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% + 0.5px), transparent calc(66.66% + 0.5px)), linear-gradient(to bottom, transparent calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% + 0.5px), transparent calc(33.33% + 0.5px), transparent calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% + 0.5px), transparent calc(66.66% + 0.5px))",
});

export const cropCredit = style({
  margin: 0,
  maxWidth: "100%",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: quietInk,
  textAlign: "center",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const cropControls = style({
  width: "min(100%, 380px)",
});

export const subViewFooter = style({
  marginTop: "auto",
  paddingTop: "18px",
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "12px",
  flexShrink: 0,
});

/* Sub-View 2: Purchase History -------------------------------------------- */

export const ledger = style({
  position: "relative",
  flex: "1 1 auto",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  overflowY: "auto",
  border: `1px solid ${hairline}`,
  borderRadius: "10px",
  background: "rgba(7, 10, 16, 0.56)",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(212, 182, 121, 0.36) transparent",
  selectors: { "&:focus-visible": focus },
});

export const ledgerEmptyBox = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  textAlign: "center",
  paddingInline: "20px",
  selectors: {
    "&::before": {
      content: '""',
      flex: "4 1 0",
    },
    "&::after": {
      content: '""',
      flex: "6 1 0",
    },
  },
});

export const ledgerTable = style({
  width: "100%",
  display: "flex",
  flexDirection: "column",
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

export const ledgerHeader = style([
  dividerBottom,
  {
    position: "sticky",
    top: 0,
    zIndex: 1,
    fontSize: t.type.xs,
    fontWeight: 600,
    letterSpacing: "0.06em",
    textTransform: "uppercase",
    color: quietInk,
    background: "rgba(12, 14, 20, 0.92)",
    backdropFilter: "blur(12px)",
    WebkitBackdropFilter: "blur(12px)",
    "@container": {
      [LEDGER_COMPACT]: {
        position: "absolute",
        width: "1px",
        height: "1px",
        overflow: "hidden",
        clipPath: "inset(50%)",
      },
    },
  },
]);

export const ledgerBody = style({
  display: "flex",
  flexDirection: "column",
});

export const ledgerRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto auto auto",
  alignItems: "center",
  gap: "0 20px",
  padding: "12px 16px",
  minHeight: "48px",
  "@container": {
    [LEDGER_COMPACT]: {
      gridTemplateColumns: "minmax(0, 1fr) auto",
      gridTemplateAreas: '"item amount" "date status"',
      gap: "4px 12px",
      padding: "12px 14px",
      minHeight: "auto",
    },
  },
});

globalStyle(`${ledgerBody} ${ledgerRow} + ${ledgerRow}`, {
  position: "relative",
});

globalStyle(`${ledgerBody} ${ledgerRow} + ${ledgerRow}::before`, {
  content: '""',
  position: "absolute",
  top: 0,
  left: "12px",
  right: "12px",
  height: "1px",
  background:
    "linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.1) 18%, rgba(255, 255, 255, 0.1) 82%, transparent)",
});

export const ledgerItem = style({
  minWidth: 0,
  overflowWrap: "anywhere",
  fontWeight: 500,
  color: shellTokens.ink,
  "@container": { [LEDGER_COMPACT]: { gridArea: "item" } },
});

export const ledgerDate = style({
  color: quietInk,
  whiteSpace: "nowrap",
  "@container": { [LEDGER_COMPACT]: { gridArea: "date" } },
});

export const ledgerAmount = style({
  whiteSpace: "nowrap",
  color: shellTokens.ink,
  "@container": { [LEDGER_COMPACT]: { gridArea: "amount", justifySelf: "end" } },
});

export const ledgerStatusCell = style({
  whiteSpace: "nowrap",
  "@container": { [LEDGER_COMPACT]: { gridArea: "status", justifySelf: "end" } },
});

export const ledgerStatus = style({
  display: "inline-block",
  padding: "4px 10px",
  borderRadius: "999px",
  fontSize: t.type.xs,
  fontWeight: 500,
  border: `1px solid ${hairline}`,
  background: "rgba(255, 248, 232, 0.04)",
  color: "#e6d8bd",
});

export const ledgerStatusPaid = style({
  borderColor: "rgba(130, 206, 152, 0.34)",
  background: "rgba(67, 158, 96, 0.14)",
  color: "#b7f0c7",
});

export const ledgerMore = style({ height: "1px" });

export const skeletonRows = style({
  display: "grid",
  gap: "14px",
  padding: "18px",
});

/* Sub-View 3: Danger Zone & Deletion Requested ---------------------------- */

export const dangerCard = style({
  padding: "22px 24px",
  borderRadius: "12px",
  border: "1px solid rgba(226, 112, 95, 0.30)",
  background: "rgba(56, 18, 14, 0.24)",
  display: "flex",
  flexDirection: "column",
  gap: "18px",
});

export const dangerCardRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "14px 20px",
});

export const dangerCopy = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
  minWidth: 0,
  flex: "1 1 260px",
});

export const dangerTitle = style({
  margin: 0,
  font: `500 ${t.type.lg}/1.25 ${t.font.face}`,
  color: "#f5c2b9",
});

export const bodyText = style({
  margin: 0,
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
  color: shellTokens.ink,
});

export const quietText = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: quietInk,
});

export const dangerConfirmBar = style([
  dividerTop,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    flexWrap: "wrap",
    gap: "12px",
    paddingTop: "16px",
  },
]);

export const dangerConfirmActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  marginLeft: "auto",
});

export const dangerAction = style({
  selectors: {
    "&&": {
      height: t.size.compact,
      paddingInline: "18px",
      fontSize: t.type.md,
      borderColor: "rgba(226, 112, 95, 0.48)",
      color: "#f4a799",
      background: "rgba(92, 24, 18, 0.36)",
    },
    "&&:enabled:hover": {
      borderColor: "rgba(235, 134, 118, 0.72)",
      background: "rgba(128, 34, 24, 0.54)",
      color: "#ffd6ce",
    },
  },
});

export const dangerConfirm = style({
  selectors: {
    "&&": {
      height: t.size.compact,
      paddingInline: "18px",
      fontSize: t.type.md,
      borderColor: "#e9a08f",
      color: "#fff3ea",
      background: "linear-gradient(180deg, #9b2a1f 0%, #7a1d15 100%)",
    },
    "&&:enabled:hover": {
      background: "linear-gradient(180deg, #b03226 0%, #8b221a 100%)",
    },
  },
});

export const requestedCard = style({
  marginTop: "22px",
  padding: "22px 24px",
  borderRadius: "12px",
  border: `1px solid ${hairline}`,
  background: "rgba(255, 248, 232, 0.03)",
});

/* Loading & feedback ------------------------------------------------------ */

export const loadingStack = style({
  marginTop: "24px",
  display: "flex",
  flexDirection: "column",
  gap: "24px",
});

export const loadingCircles = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(120px, 160px))",
  justifyItems: "center",
  gap: "16px",
});

export const loadingRows = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "16px",
    paddingTop: "12px",
  },
]);

export const notice = style({
  position: "absolute",
  right: "20px",
  bottom: "18px",
  zIndex: 5,
  width: "min(calc(100% - 40px), 380px)",
  pointerEvents: "none",
});

export const audioGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const audioControl = style({
  width: "180px",
  maxWidth: "46%",
});
