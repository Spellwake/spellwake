import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";
import { TOUCH_TARGET, touch } from "../../components/shell/glass.css";
import { shellTokens } from "../../components/shell/shell.css";
import { cssEase, motionLanguage as m } from "../../lib/motion";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;
const fieldError = "#f0c674";

export const shell = style({
  selectors: {
    "&&": {
      backgroundColor: stage.shellBg,
      background: stage.shellBg,
      border: `1px solid ${stage.shellBorder}`,
      borderRadius: stage.shellRadius,
      boxShadow: stage.shellShadow,
    },
    '&&:not([data-presentation="drawer"])': { width: "min(680px, 92vw)" },
  },
});
globalStyle(`${shell} > footer`, {
  justifyContent: "flex-end",
  gap: "10px",
  borderTop: `1px solid ${stage.paneDivider}`,
});

export const body = style({
  position: "relative",
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

/** Sliced bottom-line tabs matching the top-level navigation language. */
export const tabBar = style({
  display: "flex",
  alignItems: "center",
  gap: "30px",
  borderBottom: `1px solid ${stage.paneDivider}`,
});

export const tabButton = style({
  appearance: "none",
  position: "relative",
  padding: "8px 2px 14px",
  marginBottom: "-1px",
  border: 0,
  background: "transparent",
  color: "#b8b2a6",
  font: `500 20px/1.2 ${shellTokens.serif}`,
  cursor: "pointer",
  selectors: {
    "&::after": {
      content: '""',
      position: "absolute",
      left: 0,
      right: 0,
      bottom: 0,
      height: "2px",
      background:
        "linear-gradient(90deg, transparent 0%, rgba(232, 194, 118, 0.95) 20%, rgba(246, 224, 168, 1) 50%, rgba(232, 194, 118, 0.95) 80%, transparent 100%)",
      opacity: 0,
      transform: "scaleX(0.45)",
    },
    "&:hover:not([aria-selected=true]):not(:disabled)": {
      color: "#bae6fd",
    },
    '&[aria-selected="true"]': {
      color: "#fff3d2",
      textShadow: "0 0 14px rgba(232, 192, 114, 0.32)",
    },
    '&[aria-selected="true"]::after': {
      opacity: 1,
      transform: "scaleX(1)",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      transition: "color 220ms cubic-bezier(0.22, 1, 0.36, 1)",
      selectors: {
        "&::after": {
          transition:
            "opacity 240ms cubic-bezier(0.22, 1, 0.36, 1), transform 240ms cubic-bezier(0.22, 1, 0.36, 1)",
        },
      },
    },
  },
});

export const panel = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  height: "300px",
});

export const linkForm = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "flex-start",
  paddingTop: "8px",
  flex: 1,
});

export const list = style({
  display: "block",
  width: "100%",
  boxSizing: "border-box",
  flex: "1 1 0",
  minHeight: "120px",
  resize: "none",
  padding: "16px 18px",
  borderRadius: "10px",
  border: `1px solid ${stage.shellBorder}`,
  background: stage.showcaseBg,
  color: shellTokens.ink,
  font: `400 18px/1.55 "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, monospace`,
  scrollbarWidth: "thin",
  scrollbarColor: "#6f695c transparent",
  selectors: {
    "&::placeholder": { color: "#7f8694" },
    "&:focus-visible": focus,
    '&[aria-invalid="true"]': { borderColor: fieldError },
  },
});

export const message = style({
  margin: 0,
  font: `500 13.5px/1.35 ${t.font.face}`,
  color: fieldError,
});

/** Where a file is dropped or chosen. It lights when a file is held over it. */
export const drop = style({
  display: "grid",
  placeContent: "center",
  justifyItems: "center",
  gap: "8px",
  flex: "1 1 0",
  minHeight: "160px",
  padding: "24px",
  borderRadius: "10px",
  border: `1px dashed rgba(255, 255, 255, 0.16)`,
  background: stage.showcaseBg,
  textAlign: "center",
  selectors: {
    '&[data-over="true"]': {
      borderColor: shellTokens.line,
      background: "rgba(232, 194, 118, 0.08)",
      boxShadow: `inset 0 0 0 1px ${shellTokens.line}55`,
    },
    '&[aria-invalid="true"]': { borderColor: fieldError },
  },
  "@media": {
    [standardMotion]: {
      transition: `border-color ${m.duration.feedback}s ${cssEase(m.ease.arrive)}, background-color ${m.duration.feedback}s ${cssEase(m.ease.arrive)}`,
    },
  },
});

export const dropTitle = style({
  margin: 0,
  font: `500 24px/1.25 ${shellTokens.serif}`,
  color: shellTokens.ink,
  overflowWrap: "anywhere",
});

export const dropTypes = style({
  margin: "0 0 8px",
  font: `400 17px/1.3 ${t.font.face}`,
  color: "#98a0ae",
});

export const chooseAction = style({
  selectors: { "&&": { minHeight: "44px", padding: "0 24px" } },
});

/** The real file input, kept for the system chooser and never drawn. */
export const hiddenInput = style({
  position: "absolute",
  width: "1px",
  height: "1px",
  opacity: 0,
  pointerEvents: "none",
});

export const action = style({
  selectors: { "&&": { minHeight: "46px", padding: "0 28px" } },
  "@media": {
    [touch]: {
      selectors: { "&&": { minHeight: `max(46px, ${TOUCH_TARGET})` } },
    },
  },
});

/** One line of passive feedback, beside the actions. */
export const notice = style({
  position: "absolute",
  right: 0,
  bottom: "-6px",
  width: "min(100%, 420px)",
  pointerEvents: "none",
});
