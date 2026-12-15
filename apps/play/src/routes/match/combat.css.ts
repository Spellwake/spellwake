import { controlTokens as t } from "@spellwake/ui/tokens";
import { style } from "@vanilla-extract/css";

export const badge = style({
  fill: t.ink.ivory,
  stroke: t.glass.border,
});

export const ordinal = style({
  fill: t.ink.inverse,
  font: `700 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
});

/** Provisional aim stays distinct from the gold links that survive a click. */
export const link = style({
  fill: "none",
  strokeLinecap: "round",
  strokeWidth: "2.4PX",
  stroke: "currentColor",
  color: t.status.warningInk,
  filter: "drop-shadow(0 0 4PX currentColor)",
  selectors: {
    '&[data-tone="preview"]': {
      color: t.status.infoInk,
      strokeWidth: "2PX",
    },
  },
});

export const head = style({
  fill: t.status.warningInk,
  selectors: {
    '&[data-tone="preview"]': { fill: t.status.infoInk },
  },
});
