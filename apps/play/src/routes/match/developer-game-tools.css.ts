import { style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTop } from "@spellwake/ui/tokens";

export const tools = style([
  dividerTop,
  {
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr)",
    gap: "10px",
    marginTop: "8px",
    paddingBlock: "14px",
    fontVariantNumeric: "tabular-nums",
  },
]);
export const heading = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});
export const row = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) 64px 86px",
  gap: "8px",
  alignItems: "center",
  "@media": {
    "(max-width: 410px)": {
      gridTemplateColumns: "minmax(0, 1fr) 52px 72px",
      gap: "5px",
    },
  },
});
export const results = style({
  display: "grid",
  maxHeight: "160px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  color: t.ink.muted,
  fontSize: t.type.sm,
});
export const result = style({
  display: "flex",
  textAlign: "left",
  justifyContent: "space-between",
  alignItems: "center",
  padding: "9px 10px",
  gap: "10px",
  borderRadius: t.radius.md,
  background: "transparent",
  border: 0,
  color: t.ink.primary,
  font: "inherit",
  cursor: "pointer",
  selectors: {
    "&:hover:enabled": { background: t.chrome.hover },
    "&:disabled": { opacity: 0.55, cursor: "default" },
  },
});
export const pool = style({
  display: "grid",
  gridTemplateColumns: "repeat(6, minmax(0, 1fr))",
  gap: "5px",
  marginBottom: "6px",
});
export const mana = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  justifyItems: "center",
  gap: "6px",
});
export const number = style({
  boxSizing: "border-box",
  width: "100%",
  minWidth: 0,
  height: "36px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.primary,
  font: "inherit",
  fontSize: t.type.sm,
  paddingInline: "2px",
  textAlign: "center",
  colorScheme: "dark",
  selectors: {
    "&::-webkit-inner-spin-button": { appearance: "none" },
  },
  ":focus-visible": {
    outline: `2px solid ${t.ink.ivory}`,
    outlineOffset: "1px",
  },
});
export const count = style({ color: t.ink.muted });
export const note = style({ color: t.ink.secondary, fontSize: t.type.sm });
