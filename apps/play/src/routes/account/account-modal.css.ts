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
import { cssEase, motionLanguage as m } from "../../lib/motion";

const STACKED = "account-modal (inline-size < 46rem)";
/** Four columns squeeze an item's name below this. */
const LEDGER_COMPACT = "account-right (inline-size < 34rem)";
const arrive = cssEase(m.ease.arrive);
const feedback = `${m.duration.feedback}s ${arrive}`;
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;
const scroller = {
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
} as const;
/** A recessed card that groups related rows. */
const well = {
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
} as const;

/* Modal shell ------------------------------------------------------------- */

/** Opaque two-tone shell, shared with the in-match Settings dialog. */
export const modalShell = style({
  selectors: {
    "&&": {
      width: "min(1020px, 94vw)",
      height: "min(820px, calc(100dvh - 36PX))",
      borderColor: stage.shellBorder,
      backgroundColor: stage.shellBg,
      background: stage.shellBg,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    '&&[data-presentation="drawer"]': {
      width: "100%",
      height: "min(92dvh, 760PX)",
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

/** Account settings: the chamber reaches the drawer's top edge, under its handle. */
export const splitShell = style({});
globalStyle(`${splitShell}[data-presentation="drawer"] > [data-dialog-body]`, {
  borderRadius: "19px 19px 0 0",
});
globalStyle(`${splitShell}[data-presentation="drawer"] > span:first-child`, {
  position: "absolute",
  zIndex: 5,
  top: 0,
});

/* Two-column split container ---------------------------------------------- */

export const splitRoot = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 37%) minmax(0, 63%)",
  gridTemplateRows: "minmax(0, 1fr)",
  "@container": {
    [STACKED]: {
      flex: "none",
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto auto",
    },
  },
});

/* Left pane: the player, in their own chamber ------------------------------ */

export const heroPane = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  minWidth: 0,
  padding: "28px 28px 30px",
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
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
  "@media": {
    "(max-height: 470px)": { padding: "20px 20px 18px" },
  },
  "@container": {
    [STACKED]: {
      padding: "30px 22px 24px",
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

export const heroGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 62% 48% at 50% 50%, ${tint(t.ink.gold, 18)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});

export const heroContent = style({
  position: "relative",
  zIndex: 2,
  flex: 1,
  minHeight: 0,
  width: "100%",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
});

/** Takes the room above the name, so the seal sits at the chamber's centre. */
export const heroPortraitSlot = style({
  flex: "1 1 auto",
  minHeight: 0,
  display: "grid",
  placeItems: "center",
});

export const heroIdentity = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "7px",
  maxWidth: "100%",
  textAlign: "center",
});

export const heroUsername = style({
  margin: 0,
  maxWidth: "100%",
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  overflowWrap: "anywhere",
  textWrap: "balance",
  "@container": { [STACKED]: { fontSize: t.type.xl } },
});

export const heroDetail = style({
  margin: 0,
  color: t.status.warningInk,
  font: `500 ${t.type.sm}/1.35 ${t.font.face}`,
  textWrap: "balance",
});

export const heroLoading = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "20px",
});

/** Holds its height while artwork is being chosen, so the seal never shifts. */
export const heroActionSlot = style({
  width: "100%",
  minHeight: t.size.control,
  marginTop: "22px",
  "@media": { "(max-height: 470px)": { marginTop: "12px" } },
  "@container": {
    [STACKED]: {
      marginTop: "16px",
      selectors: { "&:empty": { display: "none" } },
    },
  },
});

export const heroAction = style({ width: "100%" });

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
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  color: t.ink.primary,
});

/** Back and the pane's own title, held above whatever scrolls. */
export const subViewHeader = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  minHeight: "42px",
  paddingInlineEnd: "44px",
  marginInlineStart: "-8px",
  flexShrink: 0,
});

export const backButton = style({
  appearance: "none",
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  width: t.size.compactAction,
  height: t.size.compactAction,
  padding: 0,
  borderRadius: t.radius.pill,
  border: 0,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      color: t.ink.primary,
      background: t.chrome.hover,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.42, cursor: "default" },
  },
  "@media": {
    [touch]: {
      width: `max(${t.size.compactAction}, ${TOUCH_TARGET})`,
      height: `max(${t.size.compactAction}, ${TOUCH_TARGET})`,
    },
    [standardMotion]: {
      transition: `color ${feedback}, background-color ${feedback}`,
    },
  },
});

export const subViewTitle = style([
  viewTitle,
  {
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
]);

/* Overview: Avatar frame picker ------------------------------------------- */

export const overviewScroll = style({
  ...scroller,
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  // The focus ring and the scrollbar both need room outside the wells.
  margin: "10px -12px -20px",
  padding: "4px 12px 24px",
  "@container": {
    [STACKED]: { overflowY: "visible", marginBottom: 0, paddingBottom: 0 },
  },
});
globalStyle(`${overviewScroll} > *`, { flexShrink: 0 });

export const frameSection = style({
  ...well,
  display: "flex",
  flexDirection: "column",
  gap: "8px",
  minWidth: 0,
  padding: "16px 12px 12px",
});

export const sectionLabel = style({
  margin: 0,
  paddingInline: "8px",
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
});

export const carouselWrap = style({
  display: "flex",
  alignItems: "center",
  gap: "4px",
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
  gap: "8px",
  overflowX: "auto",
  scrollSnapType: "x proximity",
  padding: "3px",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": { display: "none" },
    // Frames dissolve at an edge that has more behind it.
    '&[data-more="start"]': { maskImage: `linear-gradient(90deg, transparent, black 44px)` },
    '&[data-more="end"]': { maskImage: `linear-gradient(270deg, transparent, black 44px)` },
    '&[data-more="both"]': {
      maskImage: `linear-gradient(90deg, transparent, black 44px calc(100% - 44px), transparent)`,
    },
  },
});

export const carouselNav = style({
  appearance: "none",
  flexShrink: 0,
  width: t.size.compactAction,
  height: t.size.compactAction,
  padding: 0,
  borderRadius: t.radius.pill,
  display: "grid",
  placeItems: "center",
  lineHeight: 0,
  border: 0,
  background: "transparent",
  color: t.ink.secondary,
  cursor: "pointer",
  selectors: {
    "&:enabled:hover": { color: t.ink.primary, background: t.chrome.hover },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.24, cursor: "default" },
  },
  "@media": {
    [touch]: {
      width: `max(${t.size.compactAction}, ${TOUCH_TARGET})`,
      height: `max(${t.size.compactAction}, ${TOUCH_TARGET})`,
    },
    [standardMotion]: {
      transition: `background-color ${feedback}, color ${feedback}, opacity ${feedback}`,
    },
  },
  // A finger swipes the rail, and the frames need the width more.
  "@container": { [STACKED]: { display: "none" } },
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
  minWidth: "146px",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  padding: "8px 8px 12px",
  borderRadius: t.radius.md,
  border: "1px solid transparent",
  background: "transparent",
  color: t.ink.primary,
  userSelect: "none",
  WebkitUserSelect: "none",
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": { background: t.chrome.hover },
    "&:focus-visible": { ...focus, outlineOffset: 0 },
    '&[aria-checked="true"]': {
      background: `radial-gradient(ellipse 80% 70% at 50% 42%, ${tint(t.ink.gold, 15)}, ${tint(t.ink.gold, 3)})`,
      borderColor: tint(t.ink.gold, 36),
    },
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      transition: `background-color ${feedback}, border-color ${feedback}, opacity ${feedback}`,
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
  borderRadius: t.radius.pill,
  display: "grid",
  placeItems: "center",
  background: t.ink.goldBright,
  color: t.ink.inverse,
  border: `2px solid ${stage.showcaseBg}`,
});

export const frameLabel = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  color: t.ink.muted,
  textAlign: "center",
  selectors: {
    [`${frameOption}:hover:not(:disabled) &`]: { color: t.ink.primary },
    [`${frameOption}[aria-checked="true"] &`]: { color: t.ink.goldBright },
  },
});

/* Settings rows, grouped in wells ------------------------------------------ */

export const rowList = style({
  ...well,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
});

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
    borderRadius: t.radius.sm,
    background: "transparent",
    color: t.ink.primary,
    textAlign: "start",
    cursor: "pointer",
    selectors: {
      "&:hover:not(:disabled)": { background: t.chrome.hover },
      "&:focus-visible": focus,
      "&:disabled": { opacity: 0.42, cursor: "default" },
    },
    "@media": {
      [standardMotion]: {
        transition: `background-color ${feedback}, color ${feedback}`,
      },
    },
  },
]);
globalStyle(`${rowList} > *`, { padding: "8px 18px", borderRadius: 0 });
globalStyle(`${rowList} > *:focus-visible`, {
  outlineOffset: "-2px",
  // The last row's ring follows the well it closes.
  borderRadius: t.radius.lg,
});
globalStyle(`${rowList} > *:last-child::after`, { display: "none" });

export const dangerRow = style({
  selectors: {
    "&:hover:not(:disabled)": { background: t.status.dangerFill },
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
  color: t.ink.secondary,
});

export const dangerIcon = style({
  color: t.status.dangerInk,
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
  color: t.ink.primary,
});

export const dangerRowTitle = style({
  color: t.status.dangerInk,
});

export const rowStatus = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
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
  border: 0,
  borderRadius: t.radius.pill,
  background: "transparent",
  color: t.ink.primary,
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  cursor: "pointer",
  flexShrink: 0,
  selectors: {
    "&:hover:not(:disabled)": {
      color: t.ink.goldBright,
      background: t.chrome.hover,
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
      transition: `color ${feedback}, background-color ${feedback}`,
    },
  },
});

export const chevronIcon = style({
  color: t.ink.muted,
  flexShrink: 0,
  selectors: {
    [`${interactiveRow}:hover:not(:disabled) &`]: {
      color: t.ink.primary,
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

export const artSearchField = style({ flexShrink: 0 });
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
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
});

export const artScrollViewport = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "hidden",
  margin: "16px -6PX 0",
  padding: "4PX 6PX 8PX",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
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
  color: t.ink.primary,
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
  borderRadius: t.radius.md,
  border: `1px solid ${stage.paneDivider}`,
  outline: "2px solid transparent",
  outlineOffset: "1px",
  background: stage.showcaseBg,
  selectors: {
    [`${artTile}:hover &`]: { outlineColor: tint(t.ink.gold, 62) },
    [`${artTile}:focus-visible &`]: { outlineColor: t.color.focus },
  },
  "@media": {
    [standardMotion]: {
      transition: `outline-color ${feedback}`,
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
  font: `500 max(${t.type.xs}, 12PX)/1.25 ${t.font.face}`,
  color: t.ink.primary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const artArtist = style({
  font: `400 max(${t.type.xs} * 0.9, 11PX)/1.2 ${t.font.face}`,
  color: t.ink.muted,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const artSkeletonFrame = style({
  width: "100%",
  aspectRatio: "626 / 457",
  borderRadius: t.radius.md,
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
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  color: t.ink.primary,
});

export const emptySub = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: t.ink.muted,
});

export const cropContainer = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  "@media": {
    // A phone on its side has room beside the picture, not beneath it.
    "(max-height: 470px)": {
      display: "grid",
      gridTemplateColumns: "auto minmax(0, 1fr)",
      alignContent: "center",
      gap: "12px 24px",
    },
  },
});

export const cropStage = style({
  position: "relative",
  // Always square, or the guide would not be the circle that is saved.
  width: "min(100%, 340px, 42dvh)",
  aspectRatio: "1",
  flexShrink: 0,
  overflow: "hidden",
  borderRadius: t.radius.lg,
  border: `1px solid ${tint(t.ink.gold, 34)}`,
  background: stage.showcaseBg,
  cursor: "grab",
  touchAction: "none",
  boxShadow: t.shadow.card,
  selectors: {
    "&:active": { cursor: "grabbing" },
    "&:focus-visible": focus,
  },
  "@media": {
    "(max-height: 470px)": { width: "42dvh", gridRow: "1 / span 2" },
  },
});

export const cropShade = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  background:
    "radial-gradient(circle closest-side, transparent calc(100% - 1.5px), rgba(5, 8, 12, 0.72) 100%)",
});

export const cropGuide = style({
  position: "absolute",
  inset: 0,
  pointerEvents: "none",
  borderRadius: "50%",
  border: `1.5px solid ${t.ink.ivory}`,
  backgroundImage:
    "linear-gradient(to right, transparent calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% + 0.5px), transparent calc(33.33% + 0.5px), transparent calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% + 0.5px), transparent calc(66.66% + 0.5px)), linear-gradient(to bottom, transparent calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% - 0.5px), rgba(255, 255, 255, 0.14) calc(33.33% + 0.5px), transparent calc(33.33% + 0.5px), transparent calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% - 0.5px), rgba(255, 255, 255, 0.14) calc(66.66% + 0.5px), transparent calc(66.66% + 0.5px))",
});

export const cropCredit = style({
  margin: 0,
  maxWidth: "100%",
  font: `400 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.muted,
  textAlign: "center",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  "@media": {
    "(max-height: 470px)": { gridColumn: 2, alignSelf: "end" },
  },
});

export const cropControls = style({
  width: "min(100%, 380px)",
  "@media": {
    "(max-height: 470px)": { gridColumn: 2, alignSelf: "start" },
  },
});

export const subViewFooter = style([
  dividerTop,
  {
    marginTop: "auto",
    paddingTop: "18px",
    display: "flex",
    alignItems: "center",
    justifyContent: "flex-end",
    gap: "12px",
    flexShrink: 0,
    "@container": {
      [STACKED]: { marginTop: "20px" },
    },
  },
]);
/** The pane's one way forward. */
export const footerAction = style({
  width: "100%",
});

/* Sub-View 2: Purchase History -------------------------------------------- */

export const ledger = style({
  ...well,
  ...scroller,
  position: "relative",
  flex: "1 1 auto",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  selectors: { "&:focus-visible": focus },
});

export const ledgerEmptyBox = style({
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  textAlign: "center",
  padding: "20px",
  selectors: {
    "&::before": { content: '""', flex: "4 1 0" },
    "&::after": { content: '""', flex: "6 1 0" },
  },
});

/** One set of columns for the heading and every row, so they line up. */
export const ledgerTable = style({
  width: "100%",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto auto auto",
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  "@container": {
    [LEDGER_COMPACT]: { gridTemplateColumns: "minmax(0, 1fr)" },
  },
});
const sharedColumns = {
  gridColumn: "1 / -1",
  display: "grid",
  gridTemplateColumns: "subgrid",
} as const;

export const ledgerHeader = style([
  dividerBottom,
  {
    ...sharedColumns,
    position: "sticky",
    top: 0,
    zIndex: 1,
    fontSize: t.type.xs,
    fontWeight: 500,
    color: t.ink.muted,
    background: stage.showcaseBg,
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

export const ledgerBody = style(sharedColumns);

export const ledgerRow = style({
  ...sharedColumns,
  position: "relative",
  alignItems: "center",
  columnGap: "24px",
  padding: "12px 18px",
  minHeight: "50px",
  selectors: {
    [`${ledgerHeader} &`]: { minHeight: "42px", paddingBlock: "8px" },
    [`${ledgerBody} > & + &::before`]: {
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
  "@container": {
    [LEDGER_COMPACT]: {
      gridTemplateColumns: "minmax(0, 1fr) auto",
      gridTemplateAreas: '"item amount" "date status"',
      gap: "6px 12px",
      padding: "13px 16px",
      minHeight: "auto",
    },
  },
});

export const ledgerItem = style({
  minWidth: 0,
  overflowWrap: "anywhere",
  fontWeight: 500,
  color: t.ink.primary,
  "@container": { [LEDGER_COMPACT]: { gridArea: "item" } },
});

export const ledgerDate = style({
  color: t.ink.muted,
  whiteSpace: "nowrap",
  "@container": { [LEDGER_COMPACT]: { gridArea: "date" } },
});

/** Figures share a right edge. */
export const ledgerAmount = style({
  whiteSpace: "nowrap",
  justifySelf: "end",
  selectors: { [`${ledgerBody} &`]: { color: t.ink.primary } },
  "@container": { [LEDGER_COMPACT]: { gridArea: "amount" } },
});

export const ledgerStatusCell = style({
  whiteSpace: "nowrap",
  "@container": { [LEDGER_COMPACT]: { gridArea: "status", justifySelf: "end" } },
});

export const ledgerStatus = style({
  display: "inline-block",
  padding: "4px 10px",
  borderRadius: t.radius.pill,
  fontSize: t.type.xs,
  fontWeight: 500,
  border: `1px solid ${t.glass.border}`,
  background: t.chrome.hover,
  color: t.ink.secondary,
});

export const ledgerStatusPaid = style({
  borderColor: t.status.successBorder,
  background: t.status.successFill,
  color: t.status.successInk,
});

export const ledgerMore = style({ height: "1px" });

export const skeletonRows = style({
  display: "grid",
  gap: "14px",
  padding: "18px",
});

/* Sub-View 3: Danger Zone & Deletion Requested ---------------------------- */

export const dangerCard = style({
  padding: "20px 22px",
  borderRadius: t.radius.lg,
  border: `1px solid ${t.status.dangerBorder}`,
  backgroundColor: t.glass.recessed,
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
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
  color: t.ink.primary,
});

export const bodyText = style({
  margin: 0,
  font: `400 ${t.type.md}/1.5 ${t.font.face}`,
  color: t.ink.primary,
});

export const quietText = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: t.ink.muted,
});

export const dangerAction = style({
  selectors: {
    "&&": {
      borderColor: t.status.dangerBorder,
      color: t.status.dangerInk,
      background: t.status.dangerFill,
    },
    "&&:enabled:hover": {
      borderColor: t.status.dangerInk,
      background: t.status.dangerBorder,
      color: t.ink.primary,
    },
  },
});

export const requestedCard = style({
  ...well,
  marginTop: "18px",
  padding: "20px 22px",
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

export const loadingRows = style({
  ...well,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: "20px 18px",
});

export const audioGroup = style([rowList, { marginTop: "18px", flexShrink: 0 }]);

export const audioControl = style({
  width: "240px",
  maxWidth: "50%",
});

/** The shared controls list, given this dialog's title spacing. */
export const controlsGroup = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  marginTop: "18px",
});
