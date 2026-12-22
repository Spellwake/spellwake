import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "./shell/shell.css";

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "7px",
  padding: "8px 16px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.10)",
  backgroundColor: "rgba(22, 26, 36, 0.72)",
  backdropFilter: "blur(12px)",
  WebkitBackdropFilter: "blur(12px)",
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  fontWeight: 500,
  color: "#d4cfc4",
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const label = style({
  color: "#9a958a",
});

export const numbers = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "2px",
  color: shellTokens.ink,
  fontWeight: 600,
  fontVariantNumeric: "tabular-nums",
});
