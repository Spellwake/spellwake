import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const body = style({
  display: "flex",
  flexDirection: "column",
  gap: "22px",
});
export const label = style({
  display: "block",
  margin: "0 0 10px",
  fontSize: t.type.md,
  fontWeight: 500,
  color: t.ink.primary,
});
export const row = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});
export const fill = style({ minWidth: 0, flex: 1 });
export const friends = style({
  borderTop: "1px solid " + t.glass.divider,
  paddingTop: "18px",
});
export const list = style({
  overflowY: "auto",
  maxHeight: "min(40dvh, 340px)",
  marginTop: "6px",
});
export const friend = style([
  row,
  {
    minHeight: "52px",
    justifyContent: "space-between",
    paddingBlock: "5px",
    selectors: { "& + &": { borderTop: "1px solid " + t.glass.divider } },
  },
]);
export const name = style({
  overflow: "hidden",
  whiteSpace: "nowrap",
  textOverflow: "ellipsis",
  fontSize: t.type.md,
});
export const muted = style({
  fontSize: t.type.sm,
  color: t.ink.muted,
  flexShrink: 0,
});
