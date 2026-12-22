import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";
import { feedbackTransition, standardMotion } from "../control-motion";

export const root = style({
  position: "relative",
  width: "100%",
  fontFamily: t.font.face,
});

export const control = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "8px",
  minHeight: t.size.control,
  padding: "8px 14px",
  borderRadius: t.size.radius,
  border: `1px solid ${t.color.fieldEdge}`,
  backgroundColor: t.color.field,
  color: t.color.ink,
  cursor: "text",
  transition: `border-color ${feedbackTransition}, box-shadow ${feedbackTransition}`,
  selectors: {
    "&:focus-within": {
      borderColor: t.color.goldEdge,
      boxShadow: t.ring.glow,
    },
    '&[data-open="true"]': {
      borderColor: t.color.goldEdge,
    },
  },
});

export const pill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "6px",
  height: "32px",
  padding: "0 9px 0 12px",
  borderRadius: "999px",
  border: "1px solid rgba(239, 233, 216, 0.24)",
  backgroundColor: "rgba(239, 233, 216, 0.12)",
  color: "#f6f2e8",
  fontSize: t.type.sm,
  fontWeight: 500,
  lineHeight: 1,
  userSelect: "none",
  WebkitUserSelect: "none",
});

export const pillRemove = style({
  appearance: "none",
  display: "grid",
  placeItems: "center",
  width: "20px",
  height: "20px",
  padding: 0,
  border: 0,
  borderRadius: "999px",
  background: "transparent",
  color: "#bfb7a9",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      backgroundColor: "rgba(255, 255, 255, 0.14)",
      color: "#f6f2e8",
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "1px",
    },
  },
});

export const input = style({
  flex: "1 1 80px",
  minWidth: "60px",
  height: "32px",
  padding: 0,
  border: 0,
  background: "transparent",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  outline: "none",
  selectors: {
    "&::placeholder": {
      color: t.color.hint,
      opacity: 1,
    },
  },
});

export const chevron = style({
  marginLeft: "auto",
  display: "inline-flex",
  color: t.color.muted,
  pointerEvents: "none",
  flexShrink: 0,
  transition: `transform ${feedbackTransition}`,
  selectors: {
    '[data-open="true"] &': {
      transform: "rotate(180deg)",
    },
  },
});

export const dropdown = style({
  position: "absolute",
  zIndex: 1150,
  left: 0,
  right: 0,
  top: "calc(100% + 6px)",
  maxHeight: "220px",
  overflowY: "auto",
  overscrollBehavior: "contain",
  padding: "6px",
  borderRadius: "12px",
  border: `1px solid ${t.color.headerEdge}`,
  background: t.color.menu,
  backdropFilter: "blur(24px) saturate(160%)",
  WebkitBackdropFilter: "blur(24px) saturate(160%)",
  boxShadow: "0 20px 52px rgba(0, 0, 0, 0.66)",
  scrollbarWidth: "thin",
  scrollbarColor: "rgba(255, 255, 255, 0.22) transparent",
  "@media": {
    [standardMotion]: {
      transition: `opacity ${feedbackTransition}`,
    },
  },
});

export const option = style({
  appearance: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
  width: "100%",
  minHeight: t.size.row,
  padding: "8px 14px",
  border: 0,
  borderRadius: "8px",
  background: "transparent",
  color: t.color.ink,
  fontFamily: t.font.face,
  fontSize: t.font.size,
  fontWeight: 500,
  textAlign: "left",
  cursor: "pointer",
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    "&:hover": {
      background: t.color.highlight,
    },
    '&[aria-selected="true"]': {
      background: t.color.emphasis,
      color: "#f6f2e8",
      fontWeight: 600,
    },
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      outlineOffset: "-2px",
    },
  },
});

export const optionLabel = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "0.5em",
});

export const checkIcon = style({
  width: "18px",
  height: "18px",
  color: "#efe9d8",
  flexShrink: 0,
});

export const empty = style({
  margin: 0,
  padding: "14px",
  fontSize: t.type.sm,
  color: t.color.muted,
  textAlign: "center",
});
