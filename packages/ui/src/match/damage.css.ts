import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

export const prompt = style({
  color: t.color.ink,
  WebkitFontSmoothing: "antialiased",
  font: '500 22px/1.25 "Lora", Georgia, serif',
  letterSpacing: ".02em",
  textShadow: "0 2px 8px rgba(0, 0, 0, 0.72)",
  display: "flex",
  alignItems: "baseline",
  justifyContent: "center",
  gap: 10,
  flexWrap: "wrap",
  fontVariantNumeric: "tabular-nums",
});
