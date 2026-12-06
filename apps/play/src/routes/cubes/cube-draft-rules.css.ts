import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

/**
 * Matches CosmeticsDialog (`cosmetics.css.ts`) and AccountSettingsDialog
 * (`account-modal.css.ts`): stately two-tone split stage (`1060px × 700px`,
 * `41% / 59%`), 34px serif title, spring pill tabs, and `#10131a` showcase.
 */
export const modalShell = style({
  background: "#191d27",
  borderColor: "rgba(255, 255, 255, 0.11)",
  selectors: {
    '&&:not([data-presentation="drawer"])': {
      width: "min(1060px, 92vw)",
      minWidth: "min(760px, 92vw)",
      height: "min(700px, calc(100dvh - 36PX))",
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
  "@media": {
    "(max-width: 820px)": {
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
    "(max-width: 820px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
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
  borderRight: "1px solid rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
  userSelect: "none",
  WebkitUserSelect: "none",
  "@media": {
    "(max-width: 820px)": {
      borderRight: 0,
      borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
      paddingBlock: "20px",
    },
  },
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
    "(max-width: 820px)": {
      height: "200px",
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
  font: `500 22px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
  letterSpacing: "-0.005em",
});

export const showcaseSubtitle = style({
  margin: 0,
  font: `400 14px/1.4 ${shellTokens.sans}`,
  color: "rgba(226, 224, 214, 0.64)",
  fontVariantNumeric: "tabular-nums",
});

export const showcasePill = style({
  marginTop: "6px",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  minHeight: "34px",
  padding: "0 16px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background: "rgba(255, 255, 255, 0.03)",
  color: "rgba(242, 236, 220, 0.84)",
  font: `500 13.5px/1 ${shellTokens.sans}`,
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
    "(max-width: 820px)": {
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
    "(max-width: 820px)": {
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

export const sectionTab = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
  padding: "8px 4px 12px",
  border: 0,
  background: "transparent",
  color: "rgba(226, 224, 214, 0.6)",
  font: `500 18px/1.15 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 150ms ease",
  selectors: {
    "&:hover:not([aria-selected='true'])": {
      color: "rgba(244, 238, 226, 0.88)",
    },
    '&[aria-selected="true"]': {
      color: "#fff3d2",
    },
    "&:focus-visible": focus,
  },
});

export const sectionIndicator = style({
  position: "absolute",
  insetInline: 0,
  insetBlockEnd: 0,
  height: "2px",
  borderRadius: "2px",
  background:
    "linear-gradient(90deg, rgba(242, 200, 117, 0.65), #f5d896 50%, rgba(242, 200, 117, 0.65))",
  pointerEvents: "none",
});

export const tabIssueDot = style({
  width: "6px",
  height: "6px",
  borderRadius: "50%",
  background: "#e57373",
  boxShadow: "0 0 8px rgba(229, 115, 115, 0.65)",
});

export const pillGroup = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  padding: "2px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.1)",
  background: "rgba(255, 255, 255, 0.025)",
  flexShrink: 0,
});

export const inlinePillTab = style({
  position: "relative",
  appearance: "none",
  minHeight: "34px",
  padding: "0 16px",
  border: "1px solid transparent",
  borderRadius: "999px",
  background: "transparent",
  color: "rgba(226, 224, 214, 0.72)",
  font: `500 14px/1 ${shellTokens.sans}`,
  cursor: "pointer",
  transition: "color 150ms ease",
  selectors: {
    "&:hover:not([aria-pressed='true'])": {
      color: "#f2deb0",
    },
    '&[aria-pressed="true"]': {
      color: "#fff3d2",
    },
    "&:focus-visible": focus,
  },
});

export const pillPlate = style({
  position: "absolute",
  inset: -1,
  zIndex: 0,
  borderRadius: "999px",
  background:
    "linear-gradient(180deg, rgba(246, 233, 211, 0.18), rgba(214, 184, 124, 0.1))",
  boxShadow: "inset 0 0 0 1px rgba(242, 222, 176, 0.56)",
  pointerEvents: "none",
});

export const pillLabel = style({
  position: "relative",
  zIndex: 1,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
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
  minHeight: "46px",
  padding: "7px 0",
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
  font: `500 15.5px/1.25 ${shellTokens.sans}`,
  color: "rgba(244, 238, 226, 0.92)",
});

export const rowHint = style({
  font: `400 13px/1.35 ${shellTokens.sans}`,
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
  font: `500 13.5px/1.3 ${shellTokens.sans}`,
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
