import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const surface = style({
  isolation: "isolate",
  boxSizing: "border-box",
  position: "relative",
  fontFamily: t.font.face,
  fontSize: t.font.size,
  lineHeight: "26px",
  color: t.color.ink,
  WebkitFontSmoothing: "antialiased",
});

export const frame = style({
  position: "absolute",
  inset: 0,
  width: "100%",
  height: "100%",
  overflow: "visible",
  zIndex: -1,
  pointerEvents: "none",
  display: "none",
});

export const menu = style([
  surface,
  {
    zIndex: 1100,
    padding: "10px",
    width: "max-content",
    minWidth: "min(220px, calc(100vw - 16px))",
    maxWidth: "calc(100vw - 16px)",
    outline: "none",
    borderRadius: t.radius.lg,
    background: t.glass.elevated,
    backdropFilter: t.glass.blurPanel,
    WebkitBackdropFilter: t.glass.blurPanel,
    border: `1px solid ${t.glass.border}`,
    boxShadow:
      "0 28px 72px rgba(0, 0, 0, 0.72), inset 0 1px 0 rgba(255, 255, 255, 0.06)",
    selectors: {
      "&[data-side=top]": { vars: { "--sw-menu-entry": "3px" } },
      "&[data-state=closed]": { pointerEvents: "none" },
    },
  },
]);

export const scrollArea = style({
  maxHeight: "calc(var(--radix-dropdown-menu-content-available-height) - 16px)",
  overflowY: "auto",
});

export const menuHeading = style({
  padding: "8px 14px",
  color: t.ink.secondary,
  font: `600 ${t.type.md}/1.3 ${t.font.face}`,
  overflowWrap: "anywhere",
});

export const label = style({ fontWeight: 500 });

export const item = style({
  display: "flex",
  alignItems: "center",
  gap: 14,
  boxSizing: "border-box",
  width: "100%",
  minHeight: 48,
  padding: "10px 16px",
  margin: 0,
  border: 0,
  borderRadius: 9,
  backgroundColor: "transparent",
  color: "inherit",
  font: "inherit",
  textAlign: "start",
  textDecoration: "none",
  outline: "none",
  cursor: "pointer",
  selectors: {
    "&[aria-current=page]": {
      backgroundColor: t.color.emphasis,
      color: t.color.gold,
    },
    "&[data-highlighted]": { backgroundColor: t.color.highlight },
    "&[data-disabled]": { opacity: 0.46, cursor: "default" },
  },
  "@media": {
    "(pointer: coarse)": { minHeight: "max(44PX, 48px)", fontSize: "max(14PX, 1em)" },
    [standardMotion]: { transition: `background-color ${feedbackTransition}` },
    "(forced-colors: active)": {
      selectors: {
        "&[data-highlighted]": {
          backgroundColor: "Highlight",
          color: "HighlightText",
          forcedColorAdjust: "none",
        },
      },
    },
  },
});

globalStyle(
  `${menu}:not([data-input="pointer"]) ${item}:focus-visible ${label}`,
  {
    textDecoration: "underline",
    textUnderlineOffset: 3,
  },
);

export const danger = style({ color: t.status.dangerInk });

export const leading = style({
  width: 22,
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  color: t.color.muted,
});

globalStyle(`${leading} > svg`, { width: 20, height: 20, strokeWidth: 1.75 });

export const trailing = style({
  marginLeft: "auto",
  paddingLeft: 8,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  color: t.color.muted,
  opacity: 0.72,
});

globalStyle(`${trailing} > svg`, { width: 15, height: 15 });

export const detail = style({
  display: "block",
  fontSize: 15,
  lineHeight: "20px",
  color: t.color.muted,
});

export const menuDot = style({
  marginLeft: "8px",
  alignSelf: "center",
});

export const menuBadge = style({
  marginLeft: "auto",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "24px",
  padding: "0 7px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.chrome.selectedBorder}`,
  backgroundColor: t.chrome.selected,
  font: `600 ${t.type.sm}/1 ${t.font.mono}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.gold,
  flexShrink: 0,
});

export const divider = style({
  height: 1,
  border: 0,
  background: dividerTokens.cutX,
  margin: "7px 10px",
});

export const tipTrigger = style({
  vars: { "--interest-delay-start": ".25s", "--interest-delay-end": ".12s" },
  selectors: {
    "&:focus-visible": { outline: `2px solid ${t.color.focus}`, outlineOffset: 2 },
  },
});

globalStyle(`${tipTrigger}[interestfor]`, {
  interestDelayStart: "var(--interest-delay-start)",
  interestDelayEnd: "var(--interest-delay-end)",
} as Record<string, string>);

export const tip = style({
  WebkitFontSmoothing: "antialiased",
  "@media": {
    [standardMotion]: {
      transition: `display ${feedbackTransition} allow-discrete, overlay ${feedbackTransition} allow-discrete`,
    },
  },
  position: "fixed",
  inset: "auto",
  margin: 0,
  padding: 0,
  border: 0,
  overflow: "visible",
  background: "transparent",
  color: t.color.ink,
  maxWidth: "min(28rem, calc(100vw - 16px))",
  width: "max-content",
});

export const tipBody = style([
  surface,
  {
    padding: "8px 13px",
    fontSize: t.type.sm,
    lineHeight: "20px",
    borderRadius: t.radius.md,
    background: t.glass.elevated,
    backdropFilter: t.glass.blurPanel,
    WebkitBackdropFilter: t.glass.blurPanel,
    border: `1px solid ${t.color.headerEdge}`,
    boxShadow:
      "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 12px 30px rgba(0, 0, 0, 0.54)",
    overflowWrap: "anywhere",
    whiteSpace: "pre-line",
    textAlign: "left",
  },
]);
