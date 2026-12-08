import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const touch = "(pointer: coarse)";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const listStretch = style({
  position: "relative",
  display: "grid",
  gridAutoFlow: "column",
  gridAutoColumns: "minmax(0, 1fr)",
  gap: "4px",
  width: "100%",
});

export const listInline = style({
  position: "relative",
  display: "inline-flex",
  alignItems: "stretch",
  gap: "12px",
  minWidth: 0,
  maxWidth: "100%",
  overflowX: "auto",
  overflowY: "visible",
  scrollbarWidth: "none",
  selectors: {
    "&::-webkit-scrollbar": { display: "none" },
  },
});

export const listBordered = style({
  borderBottom: `1px solid ${t.glass.divider}`,
});

export const tab = style({
  position: "relative",
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "9px",
  minHeight: "46px",
  padding: "8px 12px 12px",
  border: 0,
  borderRadius: `${t.radius.sm} ${t.radius.sm} 0 0`,
  backgroundColor: "transparent",
  color: t.ink.muted,
  fontFamily: t.font.display,
  fontSize: t.type.xl,
  fontWeight: 500,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
  cursor: "pointer",
  transition: "color 180ms ease, background-color 180ms ease",
  "@media": {
    [touch]: { minHeight: "44PX" },
  },
  selectors: {
    "&:hover:not([aria-selected=true]):not(:disabled)": {
      color: t.ink.goldBright,
      backgroundColor: t.chrome.hover,
    },
    '&[aria-selected="true"]': {
      color: t.ink.ivory,
    },
    "&:focus-visible": focus,
    "&:disabled": {
      opacity: 0.45,
      cursor: "default",
    },
  },
});

export const count = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "24px",
  height: "22px",
  padding: "0 7px",
  borderRadius: t.radius.pill,
  backgroundColor: t.chrome.hover,
  color: t.ink.secondary,
  fontFamily: t.font.display,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
  transition: "background-color 180ms ease, color 180ms ease",
  selectors: {
    [`${tab}:hover:not([aria-selected=true]):not(:disabled) &`]: {
      backgroundColor: t.chrome.selected,
      color: t.ink.goldBright,
    },
    [`${tab}[aria-selected="true"] &`]: {
      backgroundColor: t.chrome.selected,
      color: t.ink.ivory,
    },
  },
});

export const indicator = style({
  position: "absolute",
  left: 0,
  bottom: "-1px",
  height: "2px",
  borderRadius: t.radius.pill,
  /* token-allow: canonical Spellwake champagne-gold tab underline gradient + ambient glow */
  background:
    "linear-gradient(90deg, rgba(242, 200, 117, 0.35), #f2deb0 50%, rgba(242, 200, 117, 0.35))",
  boxShadow: "0 0 12px rgba(242, 200, 117, 0.55)",
  pointerEvents: "none",
});

export const dotGold = style({
  width: "6px",
  height: "6px",
  borderRadius: t.radius.pill,
  backgroundColor: t.ink.goldBright,
  flexShrink: 0,
});

export const dotDanger = style({
  width: "6px",
  height: "6px",
  borderRadius: t.radius.pill,
  backgroundColor: t.status.dangerInk,
  flexShrink: 0,
});
