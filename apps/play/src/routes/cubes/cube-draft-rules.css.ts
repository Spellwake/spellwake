import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

/** The cube in its own chamber, beside the rules it is drafted by. */

const narrow = "(max-width: 640px)";
const short = "(min-width: 641px) and (max-height: 470px)";
const tint = (color: string, amount: number) =>
  `color-mix(in srgb, ${color} ${amount}%, transparent)`;

export const modalShell = style({
  selectors: {
    "&&": {
      background: stage.shellBg,
      backgroundColor: stage.shellBg,
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="dialog"]': {
      width: "min(1040px, 94vw)",
      minWidth: 0,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    // One height for both tabs, so a phone's drawer doesn't jump between them.
    '&&[data-presentation="drawer"]': {
      height: "min(92dvh, 820PX)",
      maxHeight: "none",
    },
  },
});
globalStyle(`${modalShell} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
  overflow: "hidden",
  "@media": { [narrow]: { display: "block", overflowY: "auto" } },
});

export const modalBody = style({
  // Its sticky bars stay beneath the floating close button.
  isolation: "isolate",
  flex: "1 1 812px",
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 0.78fr) minmax(0, 1.22fr)",
  gridTemplateRows: "minmax(0, 1fr)",
  "@media": {
    [narrow]: { display: "block" },
    [short]: {
      gridTemplateColumns: "minmax(0, 0.62fr) minmax(0, 1.38fr)",
    },
  },
});

/* ── Showcase ── */

export const showcaseChamber = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  minWidth: 0,
  minHeight: 0,
  padding: "28px 26px 34px",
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
    [short]: { padding: "14px 16px 18px" },
    [narrow]: {
      // The form below needs the height, so the cube sits beside its name.
      flexDirection: "row",
      gap: "16px",
      padding: "14px 76px 16px 22px",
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
  background: `radial-gradient(ellipse 58% 52% at 50% 50%, ${tint(t.ink.gold, 17)}, ${tint(t.ink.gold, 5)} 52%, transparent)`,
  pointerEvents: "none",
});

export const cubeStage = style({
  position: "relative",
  zIndex: 2,
  flex: "1 1 auto",
  minHeight: 0,
  width: "100%",
  maxHeight: "420px",
  marginBlock: "auto",
  "@media": {
    [narrow]: {
      flex: "0 0 112px",
      width: "112px",
      height: "96px",
      marginBlock: 0,
    },
  },
});

export const cubeBoxCanvas = style({
  appearance: "none",
  border: 0,
  padding: 0,
  background: "transparent",
  width: "100%",
  height: "100%",
  display: "block",
  cursor: "default",
});

export const showcaseCaption = style({
  position: "relative",
  zIndex: 3,
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "7px",
  maxWidth: "100%",
  textAlign: "center",
  "@media": {
    [narrow]: {
      flex: "1 1 0",
      flexShrink: 1,
      minWidth: 0,
      alignItems: "flex-start",
      gap: "3px",
      textAlign: "start",
    },
    [short]: { gap: "3px" },
  },
});

export const showcaseTitle = style({
  margin: 0,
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
  "@media": {
    [narrow]: { fontSize: t.type.xl, WebkitLineClamp: 1 },
    [short]: { fontSize: t.type.lg },
  },
});

export const showcaseSubtitle = style({
  margin: 0,
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  textWrap: "balance",
  selectors: { '&[data-short="true"]': { color: t.status.warningInk } },
});

/* ── Rules ── */

export const controlsPane = style({
  display: "flex",
  flexDirection: "column",
  minWidth: 0,
  minHeight: 0,
  backgroundColor: stage.controlsBg,
});

/** Holds the title and tabs above the scrolling rules. */
export const headerRow = style({
  flexShrink: 0,
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  padding: "24px 30px 0",
  "@media": {
    [narrow]: {
      position: "sticky",
      top: 0,
      zIndex: 3,
      gap: "8px",
      padding: "18px 22px 0",
      backgroundColor: stage.controlsBg,
    },
    [short]: { gap: "4px", padding: "14px 24px 0" },
  },
});

export const title = style({
  margin: 0,
  // Clear of the close button that floats in this corner.
  paddingInlineEnd: "40px",
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.display}`,
  letterSpacing: "-0.01em",
  "@media": { [narrow]: { paddingInlineEnd: 0 } },
});

export const scrollBody = style({
  flex: "1 1 auto",
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: "18px 30px 28px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: `${t.chrome.scrollbar} transparent`,
  "@media": {
    [narrow]: { padding: "16px 22px 26px", overflowY: "visible" },
    [short]: { padding: "14px 24px 20px", gap: "16px" },
  },
});
globalStyle(`${scrollBody} > *`, { flexShrink: 0 });

export const section = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  minWidth: 0,
});
export const sectionTitle = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.005em",
});

/** A recessed card of rules, cut by tapered hairlines. */
export const ledger = style({
  padding: "1px 16px",
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
});

const ruledRow = {
  position: "relative",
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
} as const;

export const settingRow = style({
  ...ruledRow,
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px 16px",
  minHeight: "50px",
  padding: "6px 0",
  "@media": { [narrow]: { minHeight: "58px" } },
});
/** Its wide control drops beneath the label where the two don't fit across. */
export const choiceRow = style([
  settingRow,
  {
    flexWrap: "wrap",
    minHeight: "60px",
    paddingBlock: "8px",
    "@media": { [narrow]: { paddingBlock: "12px 14px" } },
  },
]);

export const rowMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
  selectors: {
    [`${choiceRow} > &`]: { flex: "1 1 200px" },
  },
  "@media": {
    [narrow]: {
      selectors: { [`${choiceRow} > &`]: { flexBasis: "100%" } },
    },
  },
});

export const rowLabel = style({
  color: t.ink.primary,
  font: `500 ${t.type.md}/1.25 ${t.font.face}`,
});

export const rowHint = style({
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.35 ${t.font.face}`,
});

/* ── Pack slots ── */

/** How much of a pack the slots fill, above the slots themselves. */
export const slotsStatusBar = style({
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  flexWrap: "wrap",
  gap: "4px 12px",
  color: t.ink.muted,
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  selectors: { '&[data-mismatch="true"]': { color: t.status.dangerInk } },
});

export const slotRow = style({
  ...ruledRow,
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "12px",
  padding: "10px 0",
});

export const slotActions = style({ display: "flex", paddingTop: "4px" });
