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
  gap: t.space.lg,
  padding: "4dvh 3vw",
  background: t.glass.panel,
  border: `1PX solid ${t.glass.border}`,
  borderRadius: t.radius.xl,
});
export const entries = style({
  display: "grid",
  alignContent: "safe center",
  gap: t.space.md,
  maxWidth: "50%",
  minWidth: 0,
  overflow: "auto",
  "@media": {
    "(max-width:660px) and (orientation:portrait)": {
      maxWidth: "100%",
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
