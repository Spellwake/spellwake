import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as s from "./cosmetics.css";

// Five tabletop choices and the Effects menu share a single row. The labels
// draw closer together before the Effects label gives way to an ellipsis.
export const categoryRow = style([
  s.categoryRow,
  { containerType: "inline-size" },
]);
globalStyle(`${categoryRow} ${s.categoryPill}, ${categoryRow} ${s.effectsTrigger}`, {
  "@container": {
    "(inline-size < 33rem)": { paddingInline: "9px" },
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
  inset: 0,
  display: "grid",
  placeItems: "center",
  overflow: "hidden",
  background: "transparent",
  border: 0,
  padding: 0,
  cursor: "grab",
  selectors: {
    "&:active": { cursor: "grabbing" },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-4px",
      borderRadius: t.radius.lg,
    },
  },
});
