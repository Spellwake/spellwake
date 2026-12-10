import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const tagList = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "4px",
  minWidth: 0,
  whiteSpace: "normal",
});

export const tag = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "4px 7px 3px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.border}`,
  background: t.glass.recessed,
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  lineHeight: 1,
  letterSpacing: "0.01em",
  whiteSpace: "nowrap",
});
