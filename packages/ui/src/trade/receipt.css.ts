import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';

export const receipt = style({
  display: "flex",
  flexDirection: "column",
  width: "100%",
  boxSizing: "border-box",
  containerType: "inline-size",
});

export const heading = style({
  display: "flex",
  alignItems: "center",
  gap: 12,
  alignSelf: "flex-start",
  margin: "0 0 22px",
  color: t.color.ink,
  font: `500 26px/1.15 ${serif}`,
  "@container": {
    "(max-width: 800px)": { margin: "0 0 16px", fontSize: 22, gap: 10 },
  },
});

export const mark = style({
  display: "grid",
  placeItems: "center",
  color: "#8ce0a0",
  filter: "drop-shadow(0 0 8px rgba(140, 224, 160, 0.45))",
});

export const trays = style({
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: 16,
  gridAutoRows: "minmax(260px, 440px)",
  "@container": {
    "(max-width: 800px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridAutoRows: "clamp(240px, 50vh, 420px)",
    },
  },
});

export const done = style({
  alignSelf: "flex-end",
  width: "min(200px, 100%)",
  margin: "20px 0 0",
});
