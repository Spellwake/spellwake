import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const copyButton = style({
  display: "grid",
  placeItems: "center",
  flexShrink: 0,
  width: 40,
  height: 40,
  padding: 0,
  marginInlineEnd: -12,
  border: 0,
  borderRadius: 6,
  background: "transparent",
  color: t.ink.secondary,
  cursor: "pointer",
  ":hover": { color: t.ink.primary, background: "rgba(255, 248, 232, 0.09)" },
  ":focus-visible": { outline: "2px solid " + t.color.focus },
  ":disabled": { opacity: 0.5, cursor: "default" },
});
