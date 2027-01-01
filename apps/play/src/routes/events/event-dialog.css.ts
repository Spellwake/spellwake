import { createVar, globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  dividerTop,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

/** Shared shell for the table, event and match dialogs. */

const narrow = "(max-width: 640px)";
const short = "(min-width: 641px) and (max-height: 470px)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

const eyebrowText = {
  color: t.ink.gold,
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
} as const;

export const shell = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      backgroundColor: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
  },
});

// A titled dialog's subtitle reads as the gold eyebrow above its title.
globalStyle(
  `${shell}[data-chrome="titled"] > header > div:first-child:has(> p)`,
  { display: "flex", flexDirection: "column-reverse", gap: "7px" },
);
globalStyle(`${shell}[data-chrome="titled"] > header p`, {
  ...eyebrowText,
  margin: 0,
});

/* ── Split stage ── */

const splitWidth = createVar();
/** The height a split dialog opens at. It shrinks to fit a shorter window. */
const splitHeight = createVar();

export const splitShell = style([
  shell,
  {
    vars: { [splitWidth]: "880px", [splitHeight]: "520px" },
    selectors: {
      '&&[data-presentation="dialog"]': {
        width: `min(${splitWidth}, 94vw)`,
      },
    },
  },
]);
/** Prizes and packs beside the entry terms. */
export const tallShell = style([
  splitShell,
  { selectors: { "&&": { vars: { [splitHeight]: "680px" } } } },
]);
/** A long form needs more room on both axes. */
export const formShell = style([
  splitShell,
  {
    selectors: {
      "&&": { vars: { [splitWidth]: "1040px", [splitHeight]: "780px" } },
    },
  },
]);
globalStyle(`${splitShell} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
  overflow: "hidden",
  "@media": { [narrow]: { display: "block", overflowY: "auto" } },
});

export const split = style({
  // Its sticky bars stay beneath the floating close button.
  isolation: "isolate",
  flex: `1 1 ${splitHeight}`,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 0.84fr) minmax(0, 1.16fr)",
  gridTemplateRows: "minmax(0, 1fr)",
  selectors: {
    [`${formShell} &`]: {
      gridTemplateColumns: "minmax(0, 0.66fr) minmax(0, 1.34fr)",
    },
  },
  "@media": { [narrow]: { display: "block" } },
});

/** The table's own chamber: its seats over its artwork, named at the foot. */
export const showcase = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  minWidth: 0,
  minHeight: 0,
  padding: "26px 24px 32px",
  backgroundColor: stage.showcaseBg,
  background: stage.showcaseFallbackBg,
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      top: "4px",
      bottom: "4px",
      right: 0,
      width: "1px",
      zIndex: 4,
      background: dividerTokens.cutY,
      pointerEvents: "none",
    },
  },
  "@media": {
    [short]: { padding: "12px 16px 16px" },
    [narrow]: {
      padding: "20px 20px 22px",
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
      },
    },
  },
});
export const showcaseGlow = style({
  position: "absolute",
  zIndex: 1,
  inset: "0 0 18%",
  background: `radial-gradient(ellipse 58% 52% at 50% 48%, ${tint(t.ink.gold, 17)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});

const ringSize = createVar();
const seatSize = createVar();
export const ringStage = style({
  vars: { [ringSize]: "292px", [seatSize]: "56px" },
  position: "relative",
  zIndex: 2,
  flex: "1 1 auto",
  minHeight: 0,
  width: "100%",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  placeItems: "center",
  selectors: {
    [`${formShell} &`]: { vars: { [ringSize]: "272px", [seatSize]: "52px" } },
  },
  "@media": {
    [narrow]: {
      vars: { [ringSize]: "208px", [seatSize]: "44px" },
      marginBottom: "14px",
      selectors: {
        // The form below a phone's showcase needs the room more.
        [`${formShell} &`]: { display: "none" },
      },
    },
    [short]: {
      vars: { [ringSize]: "172px", [seatSize]: "36px" },
      selectors: {
        [`${formShell} &`]: { vars: { [ringSize]: "172px", [seatSize]: "36px" } },
      },
    },
  },
});
export const ring = style({
  position: "relative",
  width: ringSize,
  maxWidth: "100%",
  aspectRatio: "1",
});
/** The table top that the seats face. */
export const ringTable = style({
  position: "absolute",
  inset: "15%",
  display: "grid",
  placeItems: "center",
  borderRadius: t.radius.pill,
  border: `1px solid ${tint(t.ink.gold, 26)}`,
  background: `radial-gradient(circle at 50% 36%, ${tint(t.ink.gold, 10)}, ${tint(stage.showcaseBg, 82)} 72%)`,
  boxShadow: `inset 0 0 0 7px ${tint(stage.showcaseBg, 55)}, inset 0 0 0 8px ${tint(t.ink.gold, 12)}, ${t.shadow.card}`,
});
/** Where a table has a pack or cube of its own, it stands at the centre. */
export const ringSubject = style({
  position: "absolute",
  inset: "15% 20%",
  display: "grid",
  gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
  placeItems: "center",
});
globalStyle(`${ringSubject} > *`, {
  width: "100%",
  height: "100%",
  minWidth: 0,
  minHeight: 0,
  objectFit: "contain",
});
export const ringCount = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "3px",
});
export const ringCountValue = style({
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.1 ${t.font.display}`,
  fontVariantNumeric: "lining-nums tabular-nums",
  letterSpacing: "-0.01em",
  "@media": { [short]: { fontSize: t.type.xl } },
});
export const ringCountUnit = style({
  color: t.ink.muted,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
});
/** Placed by percentage around the ring. */
export const ringSeat = style({
  position: "absolute",
  width: seatSize,
  height: seatSize,
  transform: "translate(-50%, -50%)",
  display: "grid",
  placeItems: "center",
  borderRadius: t.radius.pill,
  selectors: {
    '&[data-open="true"]': {
      width: `calc(${seatSize} * .72)`,
      height: `calc(${seatSize} * .72)`,
      border: `1px dashed ${tint(t.ink.ivory, 34)}`,
      backgroundColor: tint(stage.showcaseBg, 78),
    },
  },
});
globalStyle(`${ringSeat} [data-seal]`, { width: seatSize, height: seatSize });

export const identity = style({
  position: "relative",
  zIndex: 3,
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "8px",
  maxWidth: "100%",
  textAlign: "center",
  "@media": { [short]: { gap: "4px" } },
});
export const eyebrow = style({
  ...eyebrowText,
  maxWidth: "100%",
  overflowWrap: "anywhere",
});
export const title = style({
  color: t.ink.primary,
  font: `500 ${t.type.display}/1.18 ${t.font.display}`,
  letterSpacing: "-0.01em",
  textShadow: `0 2px 18px ${stage.showcaseBg}`,
  textWrap: "balance",
  overflowWrap: "anywhere",
  display: "-webkit-box",
  WebkitLineClamp: 2,
  WebkitBoxOrient: "vertical",
  overflow: "hidden",
  selectors: { [`${formShell} &`]: { fontSize: t.type.xl } },
  "@media": {
    [narrow]: { fontSize: t.type.xl },
    [short]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
  },
});
export const detail = style({
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textWrap: "balance",
});

/* ── Controls pane ── */

export const controls = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
  backgroundColor: stage.controlsBg,
  fontSize: t.type.md,
});
/** Stays put above the scrolling pane, clear of the close button. */
export const paneTitle = style({
  flexShrink: 0,
  padding: "24px 64px 16px 30px",
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  "@media": {
    // The whole drawer scrolls here, so the title holds a bar for the button.
    [narrow]: {
      position: "sticky",
      top: 0,
      zIndex: 5,
      minHeight: "58PX",
      display: "flex",
      alignItems: "center",
      padding: "10px 72PX 10px 22px",
      backgroundColor: stage.controlsBg,
    },
    [short]: { padding: "16px 60px 10px 24px" },
  },
});
export const scroll = style({
  flex: "1 1 auto",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "22px",
  padding: "4px 30px 24px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  "@media": {
    [narrow]: { padding: "2px 22px 22px", overflowY: "visible" },
    [short]: { padding: "2px 24px 16px", gap: "16px" },
  },
});
globalStyle(`${scroll} > *`, { flexShrink: 0 });

export const foot = style([
  dividerTop,
  {
    flexShrink: 0,
    display: "flex",
    flexDirection: "column",
    gap: "14px",
    padding: "18px 30px 26px",
    "@media": {
      [narrow]: {
        position: "sticky",
        bottom: 0,
        zIndex: 5,
        padding: "16px 22px 20px",
        backgroundColor: stage.controlsBg,
      },
      [short]: { padding: "12px 24px 14px", gap: "10px" },
    },
  },
]);
export const actions = style({
  display: "flex",
  alignItems: "stretch",
  gap: "10px",
});
/** The way forward takes whatever room the way back leaves. */
export const primaryAction = style({
  selectors: { "&&": { flex: "1 1 0", minWidth: 0 } },
});

export const section = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  minWidth: 0,
});
export const sectionHead = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "12px",
});
export const sectionTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});

/** A recessed glass card of labelled facts. */
export const ledger = style({
  margin: 0,
  padding: "2px 16px",
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});
export const ledgerRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "46px",
  padding: "9px 0",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  selectors: {
    "& + &::before": {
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
globalStyle(`${ledgerRow} > dt`, { flexShrink: 0 });
globalStyle(`${ledgerRow} > dd`, {
  margin: 0,
  minWidth: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  flexWrap: "wrap",
  gap: "6px",
  color: t.ink.primary,
  fontVariantNumeric: "tabular-nums",
  textAlign: "right",
  overflowWrap: "anywhere",
});

/** Lend decks: how many are chosen, opposite the actions. */
export const footNote = style({
  marginInlineEnd: "auto",
  alignSelf: "center",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});
