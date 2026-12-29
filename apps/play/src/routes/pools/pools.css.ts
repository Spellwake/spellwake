import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
export const stack = style({
  display: "grid",
  gap: 16,
  minWidth: 0,
  gridTemplateColumns: "minmax(0,1fr)",
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
  color: t.ink.primary,
});
export const row = style({
  display: "flex",
  alignItems: "center",
  gap: 10,
  flexWrap: "wrap",
  minWidth: 0,
});
export const pair = style({
  display: "grid",
  gap: 14,
  gridTemplateColumns: "repeat(2,minmax(0,1fr))",
  "@media": { "(max-width: 540px)": { gridTemplateColumns: "1fr" } },
});
export const line = style([
  row,
  {
    justifyContent: "space-between",
    borderTop: "1px solid rgba(215,183,124,.18)",
    paddingBlock: 12,
  },
]);
export const title = style({
  fontSize: t.type.md,
  color: t.ink.gold,
  overflowWrap: "anywhere",
});
export const hint = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
  overflowWrap: "anywhere",
});
export const input = style({
  background: "rgba(9,13,20,.68)",
  border: "1px solid rgba(215,183,124,.3)",
  borderRadius: 6,
  colorScheme: "dark",
  color: t.ink.primary,
  padding: "8px 10px",
  font: "inherit",
  minWidth: 0,
  width: "100%",
  boxSizing: "border-box",
  ":focus-visible": { outline: `2px solid ${t.color.focus}` },
});
export const field = style({
  display: "grid",
  gap: 6,
  minWidth: 0,
  color: t.ink.secondary,
});
export const summary = style({
  padding: 16,
  background: "linear-gradient(105deg,rgba(92,66,31,.32),rgba(25,26,29,.3))",
  border: "1px solid rgba(215,183,124,.26)",
  borderRadius: 8,
  overflowWrap: "anywhere",
});
export const inline = style({
  maxWidth: 176,
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
});
export const error = style({ color: "#ffb5aa", overflowWrap: "anywhere" });

export const results = style({ maxHeight: "45vh", overflowY: "auto" });
