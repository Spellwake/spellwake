import { globalStyle, keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

const glistenH = keyframes({
  "0%": { opacity: 0, transform: "translate(-50%, -50%) scaleX(0.25)" },
  "40%": { opacity: 0.55, transform: "translate(-50%, -50%) scaleX(1.05)" },
  "100%": { opacity: 0.34, transform: "translate(-50%, -50%) scaleX(0.78)" },
});

const glistenV = keyframes({
  "0%": { opacity: 0, transform: "translate(-50%, -50%) scaleY(0.25)" },
  "40%": { opacity: 0.55, transform: "translate(-50%, -50%) scaleY(1.05)" },
  "100%": { opacity: 0.34, transform: "translate(-50%, -50%) scaleY(0.78)" },
});

const coreFlare = keyframes({
  "0%": { transform: "scale(1)" },
  "38%": { transform: "scale(1.12)" },
  "100%": { transform: "scale(1.06)" },
});

/**
 * Luminous gold notification dot matching Spellwake's active destination diamond light.
 * Brightens gently with a subtle four-point glint when its parent interactive control
 * is hovered, focused, or highlighted.
 */
export const dot = style({
  position: "relative",
  display: "inline-block",
  flexShrink: 0,
  borderRadius: "50%",
  pointerEvents: "none",
  background:
    "radial-gradient(circle at 38% 36%, #fffef7 0%, #fff0c9 44%, #f0c873 84%, #d7a64d 100%)",
  boxShadow:
    "0 0 3px rgba(255, 246, 218, 0.7), 0 0 7px 1px rgba(232, 192, 114, 0.42)",
  selectors: {
    "&::before, &::after": {
      content: '""',
      position: "absolute",
      left: "50%",
      top: "50%",
      pointerEvents: "none",
      opacity: 0,
      borderRadius: t.radius.pill,
    },
    "&::before": {
      width: "165%",
      height: "1px",
      background:
        "linear-gradient(90deg, transparent 0%, rgba(255, 248, 224, 0.85) 50%, transparent 100%)",
      transform: "translate(-50%, -50%) scaleX(0.25)",
    },
    "&::after": {
      width: "1px",
      height: "165%",
      background:
        "linear-gradient(180deg, transparent 0%, rgba(255, 248, 224, 0.85) 50%, transparent 100%)",
      transform: "translate(-50%, -50%) scaleY(0.25)",
    },
  },
  "@media": {
    [standardMotion]: {
      transition: `transform ${feedbackTransition}, box-shadow ${feedbackTransition}, filter ${feedbackTransition}`,
    },
    "(forced-colors: active)": {
      background: "Highlight",
      boxShadow: "none",
    },
  },
});

export const sm = style({
  width: "6.5px",
  height: "6.5px",
});

export const md = style({
  width: "8px",
  height: "8px",
});

/** Larger luminous sparkle dot for card/pack grid tiles where the four-point glint stays visible at rest. */
export const lg = style({
  width: "11px",
  height: "11px",
  boxShadow:
    "0 0 4px 1px rgba(255, 250, 228, 0.9), 0 0 11px 2px rgba(240, 200, 118, 0.65)",
  selectors: {
    "&::before": {
      width: "210%",
      height: "1.5px",
      opacity: 0.72,
      transform: "translate(-50%, -50%) scaleX(1)",
    },
    "&::after": {
      width: "1.5px",
      height: "210%",
      opacity: 0.72,
      transform: "translate(-50%, -50%) scaleY(1)",
    },
  },
});

/** Anchors the dot in the top-right corner of a relative container. */
export const corner = style({
  position: "absolute",
  top: "-2px",
  right: "-3px",
  zIndex: 2,
});

const hostActive = (suffix = ""): string =>
  [
    `a:hover ${dot}${suffix}`,
    `a:focus-visible ${dot}${suffix}`,
    `button:hover ${dot}${suffix}`,
    `button:focus-visible ${dot}${suffix}`,
    `[role="tab"]:hover ${dot}${suffix}`,
    `[role="tab"]:focus-visible ${dot}${suffix}`,
    `[role="menuitem"]:hover ${dot}${suffix}`,
    `[role="menuitem"][data-highlighted] ${dot}${suffix}`,
    `[data-notification-host="true"]:hover ${dot}${suffix}`,
    `[data-notification-host="true"]:focus-visible ${dot}${suffix}`,
    `[data-notification-host="true"][data-highlighted] ${dot}${suffix}`,
  ].join(", ");

globalStyle(hostActive(), {
  transform: "scale(1.06)",
  boxShadow:
    "0 0 4px 0.5px rgba(255, 252, 236, 0.85), 0 0 10px 2px rgba(244, 218, 152, 0.55)",
  filter: "brightness(1.05)",
  "@media": {
    [standardMotion]: {
      animation: `${coreFlare} 420ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
    },
  },
});

globalStyle(hostActive("::before"), {
  opacity: 0.34,
  transform: "translate(-50%, -50%) scaleX(0.78)",
  "@media": {
    [standardMotion]: {
      animation: `${glistenH} 460ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
    },
  },
});

globalStyle(hostActive("::after"), {
  opacity: 0.34,
  transform: "translate(-50%, -50%) scaleY(0.78)",
  "@media": {
    [standardMotion]: {
      animation: `${glistenV} 460ms cubic-bezier(0.22, 1, 0.36, 1) forwards`,
    },
  },
});
