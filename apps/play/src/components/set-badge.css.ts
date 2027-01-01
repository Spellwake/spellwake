import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const root = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "6px",
  minWidth: 0,
  lineHeight: 1.25,
  verticalAlign: "middle",
});

export const icon = style({
  display: "block",
  width: "20px",
  height: "20px",
  objectFit: "contain",
  objectPosition: "center",
  flexShrink: 0,
  filter: "brightness(0) invert(0.86) sepia(0.18) saturate(0.75)",
  opacity: 0.88,
  selectors: {
    '&[data-size="sm"]': {
      width: "17px",
      height: "17px",
    },
  },
});

export const label = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  lineHeight: 1.25,
});

export const fallbackCode = style({
  font: `600 ${t.type.xs}/1.2 ${t.font.face}`,
  letterSpacing: "0.06em",
  color: t.ink.ivory,
  opacity: 0.82,
  flexShrink: 0,
});
