import { style, globalStyle } from "@vanilla-extract/css";
const text = {
  color: "#f5efe4",
  fontFamily: '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif',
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
  color: "#b8b1a4",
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
export const progress = style({ display: "grid", gap: 6, width: "100%" });
export const track = style({
  position: "relative",
  display: "block",
  height: 18,
  boxSizing: "border-box",
  borderRadius: 12,
  border: "1px solid #b5a085",
  background: "linear-gradient(#070f15,#17242a)",
  boxShadow: "inset 0 1px 3px #03070b",
});
export const glow = style({
  position: "absolute",
  inset: 0,
  filter: "drop-shadow(0 0 5px #ffbd4c99)",
});
export const mask = style({
  position: "absolute",
  inset: 0,
  overflow: "hidden",
  borderRadius: 9,
});
export const fill = style({
  position: "absolute",
  inset: 0,

  borderRadius: "inherit",
  background: "linear-gradient(#ffe4a0,#f4be56 43%,#f8c75d 76%,#ffdc85)",
  boxShadow: "inset 0 0 0 1px #ffdf9988",
});
export const progressLabel = style({ ...text, fontSize: 24, lineHeight: 1.1 });
