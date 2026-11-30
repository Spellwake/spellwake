import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

export const prompt = style({
  display: "flex",
  justifyContent: "center",
  alignItems: "baseline",
  gap: 10,
  whiteSpace: "nowrap",
  color: t.color.ink,
  font: '500 19px/1.25 "Lora", Georgia, serif',
  letterSpacing: ".02em",
  textShadow: "0 2px 8px rgba(0, 0, 0, 0.85)",
  fontVariantNumeric: "tabular-nums",
  pointerEvents: "none",
});

export const option = style({
  appearance: "none",
  position: "relative",
  display: "block",
  width: "100%",
  height: "100%",
  padding: 0,
  margin: 0,
  border: 0,
  borderRadius: 8,
  background: "transparent",
  cursor: "pointer",
  color: "inherit",
  selectors: {
    '&[data-shape="portrait"]': { borderRadius: "50%" },
    "&:disabled": { cursor: "default" },
    "&:focus-visible": { outline: `2px solid ${t.color.focus}`, outlineOffset: 3 },
  },
});
