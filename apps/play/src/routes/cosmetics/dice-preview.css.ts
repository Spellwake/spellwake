import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const preview = style({
  width: "100%",
  height: "100%",
  display: "grid",
  gridTemplateRows: "auto minmax(0,1fr)",
  padding: "clamp(10px,3vh,28px) 8px 120px",
  boxSizing: "border-box",
  "@media": { "(max-width: 820px)": { padding: "6px 6px 0" } },
});
export const tools = style({
  display: "flex",
  gap: t.space.xs,
  alignItems: "center",
  justifySelf: "center",
  padding: "4px",
  background: t.color.field,
  border: "1px solid " + t.color.edge,
  borderRadius: t.size.radius,
});
const control = style({
  cursor: "pointer",
  border: "none",
  font: `600 ${t.type.sm} ${t.font.face}`,
  color: t.color.ink,
  background: "transparent",
  borderRadius: "6px",
  height: t.size.compactAction,
  ":hover": { background: t.color.hover },
  ":focus-visible": {
    outline: "2px solid " + t.color.focus,
    outlineOffset: "2px",
  },
});
export const choice = style([
  control,
  { colorScheme: "dark", paddingInline: "10px" },
]);
export const roll = style([
  control,
  {
    background: t.color.emphasis,
    paddingInline: t.space.md,
    color: t.color.gold,
    ":hover": { background: t.color.goldEdge },
  },
]);
export const result = style({
  minWidth: "68px",
  textAlign: "center",
  font: `600 ${t.type.md} ${t.font.display}`,
  color: t.color.ink,
  fontVariantNumeric: "tabular-nums",
});
export const stage = style([
  control,
  {
    height: "100%",
    width: "100%",
    position: "relative",
    cursor: "grab",
    touchAction: "none",
    overflow: "hidden",
    ":hover": { background: "transparent" },
    ":active": { cursor: "grabbing" },
    ":focus-visible": { outlineOffset: "-4px" },
  },
]);
