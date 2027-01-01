import { style, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
const text = {
  color: t.ink.primary,
  fontFamily: t.font.face,
  WebkitFontSmoothing: "antialiased",
} as const;
export const identity = style({
  ...text,
  display: "inline-flex",
  alignItems: "center",
  gap: 12,
  minWidth: 0,
  lineHeight: 1.15,
});
export const emblem = style({
  display: "inline-grid",
  gridTemplate: "minmax(0, 1fr) / minmax(0, 1fr)",
  placeItems: "center",
  flex: "none",
  width: 56,
  height: 52,
});
globalStyle(`${emblem} > *`, {
  width: "100%",
  height: "100%",
  objectFit: "contain",
});
export const copy = style({ display: "grid", gap: 3 });
export const tier = style({
  fontFamily: '"Lora", Georgia, serif',
  fontSize: 20,
  fontWeight: 500,
});
export const rating = style({
  fontSize: 13.5,
  color: t.ink.secondary,
  fontVariantNumeric: "tabular-nums",
});
globalStyle(`${identity}[data-presentation="standings"] ${emblem}`, {
  width: 88,
  height: 83,
});
globalStyle(`${identity}[data-presentation="profile"] ${emblem}`, {
  width: 78,
  height: 70,
});
globalStyle(`${identity}:not([data-presentation="season"]) ${tier}`, {
  transform: "translate(2px,-2px)",
  fontSize: 32,
  fontWeight: 400,
});
globalStyle(`${identity}[data-presentation="profile"] ${tier}`, {
  transform: "translate(3px,-4px)",
  fontSize: 29,
});
