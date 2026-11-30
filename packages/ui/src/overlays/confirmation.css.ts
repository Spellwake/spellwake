import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

/**
 * Unified Obsidian Glass confirmation dialog across all app appearances
 * (replacing the 5 mismatched legacy brown/olive/grey dialog palettes).
 */
export const dialog = style({
  vars: {
    "--confirm-width": "410px",
    "--confirm-pad": "24px",
    "--confirm-top": "24px",
    "--confirm-bottom": "22px",
    "--confirm-gap": "20px",
    "--confirm-title": "20px",
    "--confirm-copy": "14px",
    "--confirm-label": "14px",
    "--confirm-btn-height": "38px",
    "--confirm-radius": "15px",
    "--confirm-edge": "rgba(246, 233, 211, 0.22)",
    "--confirm-fill": "rgba(13, 17, 25, 0.80)",
  },
  boxSizing: "border-box",
  width: "var(--confirm-width)",
  maxWidth: "calc(100% - 20px)",
  maxHeight: "calc(100% - 20px)",
  overflow: "auto",
  overscrollBehavior: "contain",
  border: "1px solid var(--confirm-edge)",
  borderRadius: "var(--confirm-radius)",
  padding: 0,
  margin: "auto",
  color: t.color.ink,
  background: "var(--confirm-fill)",
  backdropFilter: "blur(24px) saturate(175%)",
  WebkitBackdropFilter: "blur(24px) saturate(175%)",
  boxShadow:
    "inset 0 1px 0 rgba(250, 238, 214, 0.18), 0 26px 64px rgba(0, 0, 0, 0.66)",
  fontFamily: t.font.face,
  textAlign: "start",
  WebkitFontSmoothing: "antialiased",
  selectors: {
    "&::backdrop": {
      background: "rgba(6, 9, 14, 0.62)",
      backdropFilter: "blur(6px)",
      overflow: "hidden",
      overscrollBehavior: "contain",
    },
    "&[data-appearance=social][data-compact=true]": {
      vars: { "--confirm-width": "380px" },
    },
    "&[data-appearance=market]": {
      vars: { "--confirm-width": "440px" },
    },
    "&[data-appearance=lobby]": {
      vars: { "--confirm-width": "410px" },
    },
    "&[data-appearance=trade]": {
      vars: { "--confirm-width": "430px" },
    },
    "&[data-appearance=match]": {
      vars: { "--confirm-width": "400px" },
    },
  },
});

export const body = style({
  position: "relative",
  padding:
    "var(--confirm-top) min(var(--confirm-pad), 8vw) var(--confirm-bottom)",
});

export const title = style({
  display: "block",
  textAlign: "inherit",
  margin: 0,
  color: t.color.ink,
  fontFamily: '"Lora", Georgia, serif',
  fontSize: "var(--confirm-title)",
  fontWeight: 500,
  lineHeight: 1.25,
  overflowWrap: "anywhere",
});

export const description = style({
  margin: "10px 0 0",
  fontSize: "var(--confirm-copy)",
  lineHeight: 1.5,
  color: t.color.muted,
  overflowWrap: "anywhere",
});

globalStyle(`${dialog}[data-divider=true] ${title}::after`, {
  content: '""',
  display: "block",
  height: 1,
  marginTop: 12,
  background: "rgba(246, 233, 211, 0.12)",
});

export const close = style({
  appearance: "none",
  position: "absolute",
  top: 14,
  right: 14,
  display: "grid",
  placeItems: "center",
  width: 32,
  height: 32,
  padding: 0,
  border: 0,
  borderRadius: 8,
  background: "transparent",
  color: t.color.muted,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      color: t.color.ink,
      background: "rgba(255, 248, 232, 0.08)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 2,
    },
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

globalStyle(`${close} svg`, { width: 17, height: 17 });
export const dismiss = close;

export const error = style({
  margin: "12px 0 0",
  fontSize: "13px",
  color: "#f5bdb7",
});

export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: "10px",
  marginTop: "var(--confirm-gap)",
});

globalStyle(`${actions}[data-tone="gold"] button:not([data-cancel])`, {
  background: t.color.primaryFill,
  borderColor: t.color.goldEdge,
  color: "#17130c",
  fontWeight: 600,
  boxShadow:
    "inset 0 1px 0 rgba(255, 252, 236, 0.68), 0 8px 22px rgba(0, 0, 0, 0.42)",
});

globalStyle(`${actions}[data-tone="danger"] button:not([data-cancel])`, {
  background: "rgba(116, 36, 44, 0.56)",
  borderColor: "rgba(232, 122, 122, 0.44)",
  color: "#f5bdb7",
});

const btnBase = {
  appearance: "none" as const,
  minHeight: "var(--confirm-btn-height)",
  padding: "0 18px",
  borderRadius: "8px",
  fontFamily: t.font.face,
  fontSize: "var(--confirm-label)",
  fontWeight: 600,
  cursor: "pointer",
  transition: `transform ${feedbackTransition}, background ${feedbackTransition}, border-color ${feedbackTransition}`,
};

export const secondary = style({
  ...btnBase,
  background: "rgba(18, 22, 31, 0.56)",
  border: "1px solid rgba(246, 233, 211, 0.18)",
  color: t.color.ink,
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(30, 36, 48, 0.72)",
      borderColor: "rgba(232, 208, 160, 0.42)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 2,
    },
    "&:disabled": { opacity: 0.46, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      selectors: { "&:active:not(:disabled)": { transform: "scale(.97)" } },
    },
  },
});

export const primary = style({
  ...btnBase,
  background: t.color.primaryFill,
  border: `1px solid ${t.color.goldEdge}`,
  color: "#17130c",
  boxShadow:
    "inset 0 1px 0 rgba(255, 252, 236, 0.68), 0 8px 22px rgba(0, 0, 0, 0.42)",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "linear-gradient(180deg, #f8e6bd 0%, #d3aa64 100%)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 2,
    },
    "&:disabled": { opacity: 0.46, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      selectors: { "&:active:not(:disabled)": { transform: "scale(.97)" } },
    },
  },
});

export const destructive = style({
  ...btnBase,
  background: "rgba(116, 36, 44, 0.56)",
  border: "1px solid rgba(232, 122, 122, 0.44)",
  color: "#f5bdb7",
  selectors: {
    "&:hover:not(:disabled)": {
      background: "rgba(144, 44, 54, 0.74)",
      borderColor: "rgba(242, 148, 148, 0.65)",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: 2,
    },
    "&:disabled": { opacity: 0.46, cursor: "default" },
  },
  "@media": {
    [standardMotion]: {
      selectors: { "&:active:not(:disabled)": { transform: "scale(.97)" } },
    },
  },
});

export const note = style({
  margin: "12px 0 0",
  fontSize: "13px",
  color: t.color.hint,
});
