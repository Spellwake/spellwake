import { style } from "@vanilla-extract/css";
import { controlTokens as t, dividerBottomUnlessLast } from "@spellwake/ui/tokens";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";

export const zoneCluster = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: 8,
  flexShrink: 0,
  width: "100%",
});

export const zonePill = style({
  padding: "5px 12px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  boxShadow: t.shadow.card,
  color: t.ink.ivory,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: t.chrome.selectedBorder,
      backgroundImage: `linear-gradient(${t.chrome.hover}, ${t.chrome.hover})`,
    },
    "&:disabled": {
      opacity: 0.48,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});

export const decisionRow = style({
  display: "flex",
  flexWrap: "wrap",
  gap: 8,
  alignItems: "center",
});

/** What a row of a built answer is about; it takes the room its buttons leave. */
export const decisionLabel = style({
  flex: "1 1 160px",
  minWidth: 0,
  fontSize: t.font.small,
  color: t.color.ink,
});

export const emptyShell = style({
  flex: 1,
  minHeight: "100dvh",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  padding: 24,
  selectors: {
    "&::before": {
      content: '""',
      flex: "1 1 0",
    },
    "&::after": {
      content: '""',
      flex: "1 1 0",
    },
  },
});

/** The stack, an opening choice and a pending decision, under the actions. */
export const sideDecisions = style({
  selectors: { "&:empty": { display: "none" } },
  display: "flex",
  flexDirection: "column",
  gap: 10,
  minWidth: 0,
});

const portraitPhone =
  ':root[data-shell="compact"][data-orientation="portrait"] &';
const landscapePhone =
  ':root[data-shell="compact"][data-orientation="landscape"] &';

/** Table chat (S4-02): non-pausing floating smoked-glass panel directly under top-left icons. */
export const chatPanel = style({
  selectors: {
    "&&": {
      left: "24px",
      right: "auto",
      display: "flex",
      flexDirection: "column",
      width: "min(552px, calc(100vw - 48px))",
      boxSizing: "border-box",
    },
    [portraitPhone]: { left: "16px", width: "calc(100% - 32px)" },
    [landscapePhone]: { left: "16px", width: "370px" },
  },
});
export const chatQuiet = style({
  margin: "auto",
  padding: "16px 0",
  textAlign: "center",
  font: `400 ${t.type.md}/1.4 ${t.font.face}`,
  color: t.ink.secondary,
});

/** Match settings (S4-01). */
export const settingsShell = style({
  selectors: {
    "&&&": {
      width: "600px",
      maxWidth: "calc(100vw - 28px)",
      height: "min(580px, calc(100dvh - 36PX))",
    },
    '&&&[data-presentation="drawer"]': {
      maxWidth: "100%",
      width: "100%",
    },
  },
});
export const settings = style({
  selectors: {
    "&&": {
      boxSizing: "border-box",
      height: "100%",
      gap: "14px",
      paddingInline: "clamp(12px, 5vw, 32px)",
    },
  },
});
export const settingControl = style({ width: "49%", flexShrink: 0, minWidth: 0 });
export const settingGroup = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  paddingInline: "4px",
});
export const controlsSectionHeading = style({
  margin: "14px 6px 4px",
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.08em",
  textTransform: "uppercase",
  color: t.ink.muted,
  selectors: {
    "&:first-child": {
      marginTop: "2px",
    },
  },
});
export const cameraHint = style({
  margin: "4px 6px",
  font: `400 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.muted,
});
export const controlsDeviceBar = style({ margin: "2px 6px 10px" });
export const controllerStatusValue = style({
  font: `500 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  textAlign: "right",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  maxWidth: "56%",
  selectors: {
    '&[data-connected="false"]': {
      color: t.ink.muted,
    },
  },
});
export const keybindRow = style([
  dividerBottomUnlessLast,
  {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: "12px",
    minHeight: "48px",
    padding: "6px 6px",
  },
]);
export const keybindActions = style({
  display: "flex",
  alignItems: "center",
  gap: "6px",
  flexShrink: 0,
});
export const keybindButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "112px",
  height: "34px",
  padding: "0 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.ivory,
  font: `500 ${t.type.xs}/1.15 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  letterSpacing: "0.02em",
  cursor: "pointer",
  whiteSpace: "nowrap",
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.chrome.hover,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivoryHover,
    },
    '&[data-listening="true"]': {
      background: t.chrome.selected,
      borderColor: t.ink.goldBright,
      color: t.ink.goldBright,
    },
    '&[data-unbound="true"]': {
      color: t.ink.muted,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
  "@media": {
    "(pointer: coarse)": {
      minHeight: "40px",
    },
  },
});
export const keybindReset = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "32px",
  height: "32px",
  padding: 0,
  borderRadius: t.radius.sm,
  border: `1px solid transparent`,
  background: "transparent",
  color: t.ink.muted,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.chrome.hover,
      borderColor: t.glass.border,
      color: t.ink.ivory,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
export const controlsFooter = style({
  display: "flex",
  justifyContent: "flex-end",
  padding: "12px 6px 4px",
});
export const controlsResetAll = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "34px",
  padding: "0 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: "transparent",
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.15 ${t.font.face}`,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      background: t.chrome.hover,
      borderColor: t.chrome.selectedBorder,
      color: t.ink.ivory,
    },
    "&:disabled": {
      opacity: 0.4,
      cursor: "default",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
export const devOverlayBar = style({
  position: "absolute",
  left: "16px",
  bottom: "16px",
  zIndex: 12,
  display: "flex",
  alignItems: "center",
  gap: "8px",
  flexWrap: "wrap",
  pointerEvents: "auto",
});
export const devPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${glassEdge}`,
  ...navigationGlass,
  color: t.ink.ivory,
  fontSize: t.type.xs,
  fontVariantNumeric: "tabular-nums",
  lineHeight: 1.2,
});
export const devPillButton = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  padding: "5px 10px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.ink.gold}`,
  ...navigationGlass,
  color: t.ink.goldBright,
  fontSize: t.type.xs,
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:hover": {
      borderColor: t.ink.goldBright,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "2px",
    },
  },
});
