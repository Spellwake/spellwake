import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
export const empty = style({
  display: "grid",
  textAlign: "center",
  gap: t.space.lg,
  padding: "4dvh 3vw",
  background: t.glass.panel,
  border: `1PX solid ${t.glass.border}`,
  borderRadius: t.radius.xl,
});
export const slot = style({
  display: "grid",
  gap: t.space.sm,
  justifyItems: "center",
});
export const moves = style({
  display: "flex",
  alignItems: "center",
  gap: t.space.xs,
});
globalStyle(`${slot}[data-dense=true] > button[data-print=true]`, {
  width: "min(20dvh,11.6vw)",
  "@media": {
    "(max-width:660px) and (orientation:portrait)": {
      width: "min(12dvh,22vw)",
    },
  },
});
globalStyle(`${moves} > button`, { minWidth: "36PX", minHeight: "36PX" });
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
