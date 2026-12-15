import { style, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

export const assignment = style({
  minHeight: "100svh",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  padding: "9svh 16px 5svh",
  margin: "0",
  boxSizing: "border-box",
  color: t.color.ink,
  fontFamily: '"Lora", Georgia, serif',
  textShadow: "0 2px 8px rgba(0, 0, 0, 0.75)",
});

globalStyle(`${assignment} header`, { textAlign: "center" });

globalStyle(`${assignment} .combat-progress`, {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "1rem",
  font: `600 13px/1.3 ${t.font.face}`,
  letterSpacing: "0.1em",
  textTransform: "uppercase",
  color: t.color.gold,
  margin: "0 0 1.2svh",
});

globalStyle(`${assignment} .combat-progress::before, ${assignment} .combat-progress::after`, {
  content: '""',
  width: "min(10vw, 120px)",
  height: "1px",
  background: "linear-gradient(90deg, transparent, rgba(215, 183, 124, 0.55))",
});

globalStyle(`${assignment} .combat-progress::after`, {
  transform: "rotate(180deg)",
});

globalStyle(`${assignment} h1`, {
  margin: "0",
  fontWeight: "500",
  fontSize: "clamp(24px, min(3.6vw, 4.4svh), 42px)",
  lineHeight: "1.15",
  letterSpacing: "-0.015em",
  outline: "none",
});

globalStyle(`${assignment} .combat-blockers`, {
  display: "flex",
  gap: "min(3vw, 4svh)",
  marginTop: "4svh",
  maxWidth: "100%",
  overflowX: "auto",
  padding: "3px",
});

globalStyle(`${assignment} .combat-card`, {
  width: "min(40vw, 34svh, 360px)",
  position: "relative",
  containerType: "inline-size",
  flexShrink: 0,
});

globalStyle(`${assignment} .combat-counter`, {
  position: "absolute",
  top: "38.4%",
  left: "50%",
  transform: "translate(-50%, -50%)",
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "4px",
  fontVariantNumeric: "tabular-nums",
});

globalStyle(`${assignment} .combat-counter button, ${assignment} .combat-counter output`, {
  display: "grid",
  placeItems: "center",
  padding: "0",
  color: t.color.ink,
  background: "rgba(12, 16, 24, 0.68)",
  backdropFilter: "blur(16px) saturate(165%)",
  WebkitBackdropFilter: "blur(16px) saturate(165%)",
  border: `1px solid ${t.color.goldEdge}`,
  boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 6px 18px rgba(0, 0, 0, 0.5)",
});

globalStyle(`${assignment} .combat-counter button`, {
  width: "max(34px, 16cqw)",
  height: "max(26px, 10.5cqw)",
  borderRadius: "8px",
  cursor: "pointer",
});

globalStyle(`${assignment} .combat-counter button svg`, {
  width: "52%",
  height: "80%",
  strokeWidth: "2.4",
});

globalStyle(`${assignment} .combat-counter output`, {
  width: "max(46px, 21cqw)",
  height: "max(40px, 18cqw)",
  borderRadius: "10px",
  borderColor: t.color.gold,
  color: t.color.gold,
  font: `700 max(24px, 12cqw)/1 ${t.font.face}`,
});

globalStyle(`${assignment} .combat-counter button:disabled`, {
  opacity: 0.42,
  cursor: "default",
});

globalStyle(`${assignment} footer`, {
  position: "relative",
  marginTop: "5svh",
});

globalStyle(`${assignment} .combat-remaining`, {
  position: "absolute",
  bottom: "calc(100% + 8px)",
  textAlign: "center",
  width: "100%",
  whiteSpace: "nowrap",
  fontFamily: t.font.face,
  fontSize: "14px",
  color: t.color.muted,
});

globalStyle(`${assignment} .combat-buttons`, {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
});

globalStyle(`${assignment} .combat-primary`, {
  cursor: "pointer",
  fontFamily: t.font.face,
  fontWeight: "600",
  minWidth: "min(42vw, 240px)",
  padding: "12px 26px",
  fontSize: "16px",
  lineHeight: "1.2",
  color: "#15120c",
  background:
    "linear-gradient(180deg, rgba(246, 224, 170, 0.96), rgba(203, 169, 102, 0.96))",
  border: `1px solid ${t.color.gold}`,
  borderRadius: "999px",
  boxShadow:
    "inset 0 1px 0 rgba(255, 250, 232, 0.55), 0 10px 26px rgba(0, 0, 0, 0.42)",
  textShadow: "none",
});

globalStyle(`${assignment} .combat-primary:disabled`, {
  opacity: "0.48",
  cursor: "default",
});

globalStyle(`${assignment} .combat-back`, {
  cursor: "pointer",
  fontFamily: t.font.face,
  fontWeight: "500",
  color: t.color.ink,
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  minHeight: "40px",
  padding: "6px 14px",
  fontSize: "14px",
  background: "rgba(12, 16, 24, 0.56)",
  backdropFilter: "blur(16px) saturate(160%)",
  WebkitBackdropFilter: "blur(16px) saturate(160%)",
  border: `1px solid ${t.color.edge}`,
  borderRadius: "999px",
});

globalStyle(`${assignment} .combat-buttons .combat-back`, {
  position: "absolute",
  right: "calc(100% + 16px)",
});

globalStyle(`${assignment} button:focus-visible`, {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "3px",
});

globalStyle(`${assignment} button:enabled:hover`, {
  filter: "brightness(1.08)",
});

globalStyle(`${assignment} button:enabled:active`, {
  transform: "translateY(1px)",
});

globalStyle(assignment, {
  "@media": { "(max-aspect-ratio: 1/1)": { justifyContent: "center" } },
});

globalStyle(`${assignment} .combat-buttons .combat-back`, {
  "@media": {
    "(max-aspect-ratio: 1/1)": { position: "static", marginRight: 10 },
  },
});
