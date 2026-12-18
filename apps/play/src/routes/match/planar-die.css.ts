import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const die = style({
  display: "block",
  width: 60,
  height: 60,
  gridRow: "1 / 3",
  alignSelf: "center",
});

export const inspect = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  gridTemplateRows: "min(142px, 19dvh) auto",
  justifyItems: "center",
  textAlign: "center",
  color: t.ink.secondary,
  font: `500 ${t.type.sm}/1.4 ${t.font.face}`,
});
