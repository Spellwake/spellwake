import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
export const direction = style({
  color: t.ink.secondary,
  font: `500 ${t.type.lg}/1.3 ${t.font.face}`,
  textAlign: "center",
});
export const empty = style({
  display: "grid",
  textAlign: "center",
  gap: t.space.md,
  padding: `${t.space.lg} ${t.space.md}`,
});
export const entries = style({
  display: "grid",
  alignContent: "safe center",
  gap: t.space.md,
  minWidth: 0,
  overflow: "auto",
  "@media": {
    "(max-width:660px) and (orientation:portrait)": {
      flexShrink: 0,
    },
  },
});
export const entry = style({
  display: "flex",
  flexDirection: "column",
  gap: t.space.md,
  textAlign: "center",
  alignItems: "center",
});
