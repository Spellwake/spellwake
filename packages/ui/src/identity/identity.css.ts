// TODO(legacy-ui): Legacy UI styles — replace hard-coded hex colors with shared obsidian-glass tokens.
import { globalStyle, style } from "@vanilla-extract/css";
import { feedbackTransition, standardMotion } from "../control-motion";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';
const sans = t.font.face;

export const avatar = style({
  position: "relative",
  display: "inline-flex",
  width: "var(--sw-avatar-size)",
  height: "var(--sw-avatar-size)",
  flex: "none",
  borderRadius: "50%",
  boxSizing: "border-box",
  padding: "max(1.5px, calc(var(--sw-avatar-size) * .025))",
  background:
    "linear-gradient(145deg, rgba(255, 244, 214, 0.34), rgba(215, 183, 124, 0.16) 50%, rgba(255, 244, 214, 0.24))",
  verticalAlign: "middle",
  selectors: {
    '&[data-ring="gold"]': {
      background:
        "linear-gradient(135deg, #fff1c7, #e4c580 38%, #a68443 68%, #f8e2ab)",
      boxShadow:
        "0 0 0 1px rgba(10, 14, 20, 0.8), 0 0 10px rgba(215, 183, 124, 0.3)",
    },
    '&[data-ring="selected"]': {
      background:
        "linear-gradient(138deg, #fff6d4, #f4d282 52%, #b48845 84%, #fff2cf)",
    },
  },
});

export const halo = style({
  position: "absolute",
  inset: -1,
  borderRadius: "inherit",
  pointerEvents: "none",
  boxShadow: "0 0 3px 1px #f4dfa6, 0 0 12px rgba(215, 183, 124, 0.52)",
});

export const art = style({
  display: "block",
  width: "100%",
  height: "100%",
  borderRadius: "inherit",
  overflow: "hidden",
  background: "rgba(13, 17, 25, 0.85)",
});

globalStyle(`${art} > img, ${art} > svg`, {
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});

export const identity = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  boxSizing: "border-box",
  minWidth: 0,
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  color: t.color.ink,
  font: `500 15px/1.2 ${sans}`,
  WebkitFontSmoothing: "antialiased",
  textAlign: "start",
  textShadow: "0 1px 2px rgba(0, 0, 0, 0.55)",
  selectors: {
    "button&": { cursor: "pointer" },
    "&:focus-visible": { outline: `2px solid ${t.color.focus}`, outlineOffset: 2 },
  },
  "@media": {
    [standardMotion]: {
      transition: `box-shadow ${feedbackTransition}, border-color ${feedbackTransition}, background-color ${feedbackTransition}`,
    },
  },
});

export const copy = style({ minWidth: 0, display: "grid", gap: 2 });

export const name = style({
  display: "block",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const detail = style({
  display: "block",
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
  fontSize: "0.84em",
  color: t.color.muted,
});

export const layouts = {
  standings: style({
    font: `500 16px/1.2 ${sans}`,
    gap: 12,
    padding: "6px 10px",
    borderRadius: 10,
    selectors: { "&:hover": { backgroundColor: "rgba(255, 244, 214, 0.06)" } },
  }),
  profile: style({
    font: `500 28px/1.15 ${serif}`,
    gap: 18,
    letterSpacing: "0.01em",
  }),
  heading: style({
    font: `500 18px/1.2 ${serif}`,
    gap: 12,
  }),
  tray: style({
    font: `500 17px/1.2 ${serif}`,
    gap: 12,
    color: t.color.ink,
  }),
  request: style({
    width: "100%",
    minHeight: 70,
    gap: 16,
    padding: "12px 18px",
    font: `500 19px/1.2 ${sans}`,
    border: `1px solid ${t.color.edge}`,
    borderRadius: 14,
    background: t.color.surface,
    backdropFilter: t.effect.backdrop,
    WebkitBackdropFilter: t.effect.backdrop,
    boxShadow: "inset 0 1px 0 rgba(255, 248, 228, 0.18), 0 10px 26px rgba(0, 0, 0, 0.34)",
    selectors: {
      "&:hover": {
        borderColor: t.color.goldEdge,
        backgroundColor: "rgba(22, 29, 42, 0.68)",
      },
    },
  }),
  seat: style({
    height: 42,
    minWidth: 118,
    justifyContent: "flex-start",
    gap: 9,
    padding: "3px 12px 3px 6px",
    borderRadius: 999,
    border: "1px solid rgba(255, 244, 214, 0.16)",
    font: `500 14px/1.15 ${sans}`,
    color: t.color.ink,
    background: "rgba(12, 16, 24, 0.54)",
    backdropFilter: "blur(18px) saturate(165%)",
    WebkitBackdropFilter: "blur(18px) saturate(165%)",
    boxShadow:
      "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 8px 22px rgba(0, 0, 0, 0.34)",
    selectors: {
      "&[data-turn]": {
        minWidth: 122,
        borderColor: t.color.gold,
        boxShadow:
          "inset 0 1px 0 rgba(255, 248, 224, 0.26), 0 0 14px rgba(215, 183, 124, 0.28), 0 8px 22px rgba(0, 0, 0, 0.38)",
        background:
          "linear-gradient(180deg, rgba(64, 52, 34, 0.68), rgba(14, 18, 26, 0.64))",
      },
      "&[data-turn]::after": {
        content: '""',
        position: "absolute",
        left: "50%",
        bottom: -4,
        width: 7,
        height: 7,
        background: "#f4dfad",
        boxShadow: "0 0 8px rgba(215, 183, 124, 0.85)",
        transform: "translateX(-50%) rotate(45deg)",
        pointerEvents: "none",
      },
      "&[data-viewed]": {
        borderColor: "#f4ead2",
        boxShadow: "inset 0 0 0 1px rgba(244, 234, 210, 0.65)",
      },
      "&:hover": {
        backgroundColor: "rgba(24, 31, 44, 0.72)",
        borderColor: t.color.goldEdge,
      },
    },
  }),
};

globalStyle(`${layouts.request} ${copy}`, { flex: 1 });
globalStyle(`${layouts.request} ${detail}`, {
  fontSize: 16.5,
  color: t.color.muted,
});
globalStyle(`${layouts.heading} ${detail}`, { fontSize: 17 });

export const seatArt = style({
  display: "inline-flex",
  position: "relative",
  alignItems: "center",
  justifyContent: "center",
  width: 28,
  height: 28,
  flexShrink: 0,
  borderRadius: "50%",
});

export const eye = style({
  position: "absolute",
  right: -4,
  bottom: -4,
  width: 17,
  height: 17,
  display: "grid",
  placeItems: "center",
  borderRadius: "50%",
  background: "rgba(12, 16, 24, 0.92)",
  border: `1px solid ${t.color.gold}`,
  color: t.color.ink,
  boxShadow: "0 2px 6px rgba(0, 0, 0, 0.7)",
});

export const caption = style({
  position: "absolute",
  top: "100%",
  left: 0,
  right: 0,
  marginTop: 5,
  textAlign: "center",
  font: `600 12px/1.3 ${sans}`,
  color: t.color.gold,
  textShadow: "0 1px 4px rgba(0, 0, 0, 0.9)",
});

globalStyle(`${avatar}[data-ring="gold"] ${art}`, {
  outline: "1px solid rgba(10, 14, 20, 0.65)",
  outlineOffset: -1,
});
