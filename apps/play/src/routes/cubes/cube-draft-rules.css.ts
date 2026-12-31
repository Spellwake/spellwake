import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

/**
 * Matches CosmeticsDialog (`cosmetics.css.ts`) and AccountSettingsDialog
 * (`account-modal.css.ts`): stately two-tone split stage (`1060px × 700px`,
 * `41% / 59%`), 34px serif title, spring pill tabs, and `#10131a` showcase.
 */
const compact = ':root[data-shell="compact"] &';

export const modalShell = style({
  background: "#191d27",
  borderColor: "rgba(255, 255, 255, 0.11)",
  selectors: {
    "&&": {
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&:not([data-presentation="drawer"])': {
      width: "min(1060px, 92vw)",
      minWidth: "min(760px, 92vw)",
      height: "min(700px, calc(100dvh - 36PX))",
    },
    [compact]: {
      width: "min(460px, calc(100% - 24px))",
      minWidth: 0,
      height: "min(90dvh, 760PX)",
    },
    '&&[data-presentation="drawer"]': {
      width: "100%",
      maxHeight: "min(92dvh, 760PX)",
    },
  },
});

globalStyle(`${modalShell} > [data-dialog-body]`, {
  padding: 0,
  display: "flex",
  flexDirection: "column",
  overflow: "hidden",
  "@media": {
    "(max-width: 899px)": {
      overflowY: "auto",
    },
  },
});

globalStyle(`${modalShell}[data-chrome="bare"] > header`, {
  insetBlockStart: "22px",
  insetInlineEnd: "24px",
  zIndex: 4,
});

globalStyle(
  `${modalShell}[data-presentation="drawer"][data-chrome="bare"] > header`,
  {
    insetBlockStart: "14px",
    insetInlineEnd: "16px",
  },
);

export const modalBody = style({
  position: "relative",
  flex: 1,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(0, 41%) minmax(0, 59%)",
  "@media": {
    "(max-width: 899px)": {
      flex: "none",
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateRows: "auto auto",
      height: "auto",
      minHeight: 0,
    },
  },
});

export const showcaseChamber = style({
  position: "relative",
  isolation: "isolate",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "12px",
  padding: "28px 28px 32px",
  backgroundColor: "#10131a",
  background:
    "radial-gradient(120% 85% at 50% 34%, rgba(28, 35, 50, 0.72) 0%, rgba(16, 19, 26, 0.96) 68%, rgba(11, 13, 19, 0.99) 100%)",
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
    "(max-width: 899px)": {
      paddingBlock: "20px",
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

globalStyle(`${modalShell}[data-presentation="drawer"] ${showcaseChamber}`, {
  flexDirection: "row",
  padding: "12px 46px",
});

export const showcaseGlow = style({
  position: "absolute",
  zIndex: 0,
  width: "240px",
  height: "240px",
  borderRadius: "50%",
  background:
    "radial-gradient(circle, rgba(215, 183, 124, 0.16) 0%, rgba(168, 86, 62, 0.06) 48%, transparent 74%)",
  filter: "blur(28px)",
  pointerEvents: "none",
});

export const cubeStage = style({
  position: "relative",
  zIndex: 1,
  width: "100%",
  maxWidth: "320px",
  height: "280px",
  display: "grid",
  placeItems: "center",
  "@media": {
    "(max-width: 899px)": {
      height: "200px",
    },
  },
});

globalStyle(`${modalShell}[data-presentation="drawer"] ${cubeStage}`, {
  width: "96px",
  height: "96px",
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
  zIndex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "6px",
  textAlign: "center",
  maxWidth: "300px",
});

export const showcaseTitle = style({
  margin: 0,
  font: `500 ${t.type.xl}/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "-0.005em",
});

export const showcaseSubtitle = style({
  margin: 0,
  font: `400 ${t.type.sm}/1.4 ${shellTokens.sans}`,
  color: "rgba(226, 224, 214, 0.64)",
  fontVariantNumeric: "tabular-nums",
});

globalStyle(`${modalShell}[data-presentation="drawer"] ${showcaseSubtitle}`, {
  display: "none",
});

export const showcasePill = style({
  marginTop: "6px",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minHeight: "38px",
  padding: "0 16px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "rgba(255, 255, 255, 0.03)",
  color: "rgba(242, 236, 220, 0.84)",
  font: `500 ${t.type.sm}/1 ${shellTokens.sans}`,
  fontVariantNumeric: "tabular-nums",
});

export const controlsPane = style({
  position: "relative",
  height: "100%",
  minHeight: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "22px 28px 20px",
  boxSizing: "border-box",
  backgroundColor: "#191d27",
  "@media": {
    "(max-width: 899px)": {
      height: "auto",
      padding: "18px 18px 22px",
    },
  },
});

export const headerRow = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minHeight: "38px",
  paddingInlineEnd: "44px",
  flexShrink: 0,
});

export const title = style({
  margin: 0,
  font: `500 32px/1.12 ${shellTokens.serif}`,
  letterSpacing: "-0.015em",
  color: shellTokens.ink,
  "@media": {
    "(max-width: 899px)": {
      fontSize: "26px",
    },
  },
});

export const tabStrip = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  gap: "28px",
  flexShrink: 0,
  paddingBottom: "2px",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockEnd: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const scrollBody = style({
  flex: "1 1 auto",
  minHeight: 0,
  overflowY: "auto",
  scrollbarWidth: "thin",
  paddingRight: "6px",
});

export const settingRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  minHeight: "54px",
  padding: "10px 0",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockEnd: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&:last-child::after": {
      display: "none",
    },
  },
});

export const rowMeta = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  minWidth: 0,
});

export const rowLabel = style({
  font: `500 ${t.type.md}/1.25 ${shellTokens.sans}`,
  color: "rgba(244, 238, 226, 0.92)",
});

export const rowHint = style({
  font: `400 ${t.type.sm}/1.35 ${shellTokens.sans}`,
  color: "rgba(226, 224, 214, 0.56)",
});

export const slotsSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "0",
  paddingTop: "10px",
});

export const slotsStatusBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 14px",
  marginBottom: "8px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.08)",
  background: "rgba(255, 255, 255, 0.025)",
  font: `500 ${t.type.sm}/1.3 ${shellTokens.sans}`,
  color: "rgba(242, 236, 220, 0.84)",
  fontVariantNumeric: "tabular-nums",
  selectors: {
    '&[data-mismatch="true"]': {
      borderColor: "rgba(217, 108, 108, 0.4)",
      background: "rgba(217, 108, 108, 0.08)",
      color: "#f5b8b8",
    },
  },
});

export const slotList = style({
  display: "flex",
  flexDirection: "column",
});

export const slotRow = style({
  position: "relative",
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: "12px",
  padding: "10px 0",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      insetInline: 0,
      insetBlockEnd: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&:last-child::after": {
      display: "none",
    },
  },
});

export const slotActions = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  paddingTop: "10px",
});
