import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const root = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minWidth: 0,
  verticalAlign: "middle",
});

export const icon = style({
  width: "16px",
  height: "16px",
  objectFit: "contain",
  flexShrink: 0,
  filter: "brightness(0) invert(0.86) sepia(0.18) saturate(0.75)",
  opacity: 0.88,
  selectors: {
    '&[data-size="sm"]': {
      width: "14px",
      height: "14px",
    },
  },
});

export const label = style({
  minWidth: 0,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const fallbackCode = style({
  font: `600 11.5px/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  color: "#efe9d8",
  opacity: 0.82,
  flexShrink: 0,
});
