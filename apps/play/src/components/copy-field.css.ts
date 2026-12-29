import { style } from "@vanilla-extract/css";
export const row = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
});
export const fill = style({ minWidth: 0, flex: 1 });
export const copyButton = style({ flexShrink: 0 });
export const copyLabel = style({
  display: "inline-grid",
  placeItems: "center",
});
export const copyText = style({
  gridArea: "1 / 1",
  selectors: {
    '&[data-hidden="true"]': {
      visibility: "hidden",
    },
  },
});
