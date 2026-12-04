import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const enter = keyframes({
  from: { opacity: 0, transform: "translateY(var(--sw-menu-entry,-3px))" },
  to: { opacity: 1, transform: "translateY(0)" },
});
const exit = keyframes({ from: { opacity: 1 }, to: { opacity: 0 } });

const surface = style({
  isolation: "isolate",
  boxSizing: "border-box",
  position: "relative",
  fontFamily: t.font.face,
  fontSize: "19px",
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
    minWidth: "min(276px, calc(100vw - 16px))",
    maxWidth: "calc(100vw - 16px)",
    outline: "none",
    borderRadius: "14px",
    background: t.color.menu,
    backdropFilter: "blur(24px) saturate(175%)",
    WebkitBackdropFilter: "blur(24px) saturate(175%)",
    border: `1px solid ${t.color.headerEdge}`,
    boxShadow:
      "inset 0 1px 0 rgba(250, 238, 214, 0.18), 0 22px 54px rgba(0, 0, 0, 0.62)",
    selectors: { "&[data-side=top]": { vars: { "--sw-menu-entry": "3px" } } },
    "@media": {
      [standardMotion]: {
        selectors: {
          "&[data-state=open]": { animation: `${enter} ${feedbackTransition}` },
          "&[data-state=closed]": {
            animation: `${exit} ${feedbackTransition}`,
            pointerEvents: "none",
          },
        },
      },
    },
  },
]);

export const scrollArea = style({
  maxHeight: "calc(var(--radix-dropdown-menu-content-available-height) - 16px)",
  overflowY: "auto",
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

export const danger = style({ color: "#f5bdb7" });

export const leading = style({
  width: 22,
  flexShrink: 0,
  display: "grid",
  placeItems: "center",
  color: t.color.muted,
});

globalStyle(`${leading} > svg`, { width: 20, height: 20, strokeWidth: 1.75 });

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

export const divider = style({
  height: 1,
  border: 0,
  backgroundColor: "rgba(246, 233, 211, 0.14)",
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
    fontSize: "14.5px",
    lineHeight: "20px",
    borderRadius: "8px",
    background: t.color.menu,
    backdropFilter: "blur(20px) saturate(165%)",
    WebkitBackdropFilter: "blur(20px) saturate(165%)",
    border: `1px solid ${t.color.headerEdge}`,
    boxShadow:
      "inset 0 1px 0 rgba(250, 238, 214, 0.16), 0 12px 30px rgba(0, 0, 0, 0.54)",
    overflowWrap: "anywhere",
  },
]);
