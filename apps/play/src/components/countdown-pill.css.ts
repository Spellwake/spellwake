import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "8px 16px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: t.ink.secondary,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const label = style({
  color: t.ink.muted,
});

export const numbers = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  color: t.ink.primary,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});
