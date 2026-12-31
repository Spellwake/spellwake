import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as s from "./cosmetics.css";

// Keep the five tabletop choices and the Effects menu on a single row; let the
// Effects trigger truncate with an ellipsis before wrapping.
export const categoryRow = style([
  s.categoryRow,
  { containerType: "inline-size", gap: "6px" },
]);
globalStyle(`${categoryRow} ${s.categoryPills}`, {
  gap: "6px",
});
globalStyle(`${categoryRow} ${s.categoryPill}, ${categoryRow} ${s.effectsTrigger}`, {
  paddingInline: "10px",
  "@container": {
    "(inline-size < 33rem)": { paddingInline: "8px" },
  },
});
globalStyle(`${categoryRow} ${s.categoryDivider}`, {
  "@container": { "(inline-size < 33rem)": { display: "none" } },
});

export const insetPaw = style({
  width: "48%",
  height: "auto",
  color: `color-mix(in srgb, ${t.ink.quiet} 28%, ${t.ink.inverse})`,
  filter: `drop-shadow(0 -2px 1px ${t.ink.inverse}) drop-shadow(0 1px 0 ${t.glass.border})`,
});

export const preview = style({
  position: "absolute",
  inset: "0 0 136px",
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
  background: "transparent",
  border: 0,
  padding: 0,
  cursor: "grab",
  selectors: { "&:active": { cursor: "grabbing" } },
  "@media": {
    "(max-width: 820px)": { insetBlockEnd: "96px" },
  },
});
