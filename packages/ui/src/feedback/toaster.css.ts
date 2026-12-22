import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

/**
 * Frosted smoked-obsidian styling for Sonner toasts, matching Spellwake's
 * Market & obsidian glass aesthetic.
 */
export const topLayerHost = style({
  color: "#f6f2e8",
  colorScheme: "dark",
  position: "fixed",
  inset: 0,
  width: "100%",
  height: "100%",
  margin: 0,
  padding: 0,
  border: 0,
  background: "transparent",
  overflow: "visible",
  pointerEvents: "none",
  zIndex: 2147483647,
  selectors: {
    "&::backdrop": {
      display: "none",
    },
  },
});

export const toaster = style({
  fontFamily: t.font.face,
  pointerEvents: "auto",
});

globalStyle(`${topLayerHost} [data-sonner-toaster]`, {
  zIndex: 2147483647,
  pointerEvents: "auto",
});

globalStyle(`${topLayerHost} [data-sonner-toast]`, {
  pointerEvents: "auto",
});

export const toast = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  padding: "16px 20px",
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  background: "rgba(22, 26, 36, 0.9)",
  backdropFilter: "blur(20px) saturate(145%)",
  WebkitBackdropFilter: "blur(20px) saturate(145%)",
  boxShadow:
    "inset 0 1px 0 rgba(250, 238, 214, 0.12), 0 18px 46px rgba(0, 0, 0, 0.56)",
  color: "#f4efe4",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  lineHeight: 1.38,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const title = style({
  color: "#f6f2e8",
  fontWeight: 500,
});

export const description = style({
  color: "#b8b2a5",
  fontSize: t.type.sm,
});

export const success = style({
  borderColor: "rgba(130, 206, 152, 0.34)",
});

export const warning = style({
  borderColor: "rgba(228, 184, 108, 0.38)",
});

export const error = style({
  borderColor: "rgba(233, 138, 122, 0.42)",
});

export const closeButton = style({
  order: 3,
  marginLeft: "auto",
  display: "grid",
  placeItems: "center",
  width: "28px",
  height: "28px",
  padding: 0,
  borderRadius: "6px",
  border: 0,
  background: "transparent",
  color: "#cfc9bc",
  cursor: "pointer",
  flexShrink: 0,
  selectors: {
    "&:hover": {
      background: "rgba(255, 255, 255, 0.1)",
      color: "#f6f2e8",
    },
  },
});

globalStyle(
  `${topLayerHost} [data-sonner-toaster] [data-sonner-toast] [data-close-button], ${topLayerHost} [data-sonner-toaster][data-sonner-theme="dark"] [data-sonner-toast] [data-close-button]`,
  {
    appearance: "none",
    position: "static",
    transform: "none",
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    width: "28px",
    height: "28px",
    padding: 0,
    borderRadius: "7px",
    border: "none",
    borderColor: "transparent",
    background: "transparent",
    backgroundColor: "transparent",
    color: "#cfc9bc",
    cursor: "pointer",
    flexShrink: 0,
    transition: "background-color 140ms ease, color 140ms ease",
  },
);
globalStyle(
  `${topLayerHost} [data-sonner-toaster] [data-sonner-toast] [data-close-button]:hover, ${topLayerHost} [data-sonner-toaster][data-sonner-theme="dark"] [data-sonner-toast] [data-close-button]:hover`,
  {
    border: "none",
    borderColor: "transparent",
    background: "rgba(255, 255, 255, 0.1)",
    backgroundColor: "rgba(255, 255, 255, 0.1)",
    color: "#f6f2e8",
  },
);
globalStyle(`${topLayerHost} [data-sonner-toast] [data-close-button] svg`, {
  display: "block",
  color: "currentColor",
  stroke: "currentColor",
  width: "16px",
  height: "16px",
});

globalStyle(`${topLayerHost} [data-sonner-toast] [data-content]`, {
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "3px",
  flex: 1,
  minWidth: 0,
});

globalStyle(`${topLayerHost} [data-sonner-toast] [data-icon]`, {
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: "22px",
  height: "22px",
  flexShrink: 0,
  lineHeight: 0,
});
globalStyle(`${topLayerHost} [data-sonner-toast] [data-icon] svg`, {
  display: "block",
  width: "22px",
  height: "22px",
});
globalStyle(`${topLayerHost} [data-sonner-toast][data-type="success"] [data-icon]`, {
  color: "#8cd4a0",
});
globalStyle(`${topLayerHost} [data-sonner-toast][data-type="warning"] [data-icon]`, {
  color: "#e6c37a",
});
globalStyle(`${topLayerHost} [data-sonner-toast][data-type="error"] [data-icon]`, {
  color: "#e98a7a",
});
