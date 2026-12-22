import { keyframes, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { standardMotion } from "@spellwake/ui/motion";

const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const body = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
});

export const section = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const label = style({
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 600,
  letterSpacing: "0.04em",
  color: "rgba(246, 242, 232, 0.72)",
});

export const chips = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "10px",
});

export const chip = style({
  appearance: "none",
  height: "44px",
  padding: "0 18px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "rgba(246, 242, 232, 0.68)",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled):not([aria-pressed='true'])": {
      borderColor: "rgba(255, 255, 255, 0.24)",
      color: "#f6f2e8",
    },
    '&[aria-pressed="true"]': {
      borderColor: "rgba(239, 233, 216, 0.62)",
      backgroundColor: "rgba(239, 233, 216, 0.14)",
      color: "#fbf7ed",
      fontWeight: 600,
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

export const textarea = style({
  width: "100%",
  minHeight: "148px",
  padding: "14px 16px",
  borderRadius: "10px",
  border: "1px solid rgba(255, 255, 255, 0.12)",
  backgroundColor: "rgba(10, 12, 18, 0.72)",
  color: "#f6f2e8",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  lineHeight: 1.45,
  resize: "vertical",
  boxSizing: "border-box",
  selectors: {
    "&::placeholder": {
      color: "rgba(246, 242, 232, 0.38)",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.55 },
  },
});

export const attachDrop = style({
  appearance: "none",
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "13px 16px",
  borderRadius: "10px",
  border: "1px dashed rgba(255, 255, 255, 0.18)",
  backgroundColor: "rgba(255, 255, 255, 0.025)",
  color: "rgba(246, 242, 232, 0.72)",
  fontFamily: t.font.face,
  fontSize: t.type.sm,
  fontWeight: 500,
  cursor: "pointer",
  transition: "border-color 140ms ease, background-color 140ms ease, color 140ms ease",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(239, 233, 216, 0.42)",
      backgroundColor: "rgba(255, 255, 255, 0.05)",
      color: "#f6f2e8",
    },
    '&[data-dragging="true"]': {
      borderColor: "rgba(239, 233, 216, 0.7)",
      backgroundColor: "rgba(239, 233, 216, 0.08)",
      color: "#fbf7ed",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

export const attachLeft = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});

export const attachIcon = style({
  width: "20px",
  height: "20px",
  flexShrink: 0,
  opacity: 0.78,
});

export const attachHint = style({
  fontSize: t.type.xs,
  color: "rgba(246, 242, 232, 0.44)",
});

export const thumbs = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
});

export const thumb = style({
  position: "relative",
  width: "84px",
  height: "56px",
  borderRadius: "8px",
  overflow: "hidden",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  backgroundColor: "#0c0e14",
  flexShrink: 0,
});

export const thumbImg = style({
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
});

export const thumbRemove = style({
  appearance: "none",
  position: "absolute",
  top: "3px",
  right: "3px",
  width: "20px",
  height: "20px",
  padding: 0,
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.22)",
  backgroundColor: "rgba(10, 12, 18, 0.86)",
  color: "#f6f2e8",
  display: "grid",
  placeItems: "center",
  cursor: "pointer",
  selectors: {
    "&:hover": {
      backgroundColor: "rgba(183, 88, 74, 0.9)",
      borderColor: "rgba(233, 138, 122, 0.8)",
    },
    "&:focus-visible": focus,
  },
});

export const thumbRemoveIcon = style({
  width: "11px",
  height: "11px",
});

export const note = style({
  margin: 0,
  flex: "1 1 160px",
  minWidth: 0,
  fontFamily: t.font.face,
  fontSize: t.type.xs,
  lineHeight: 1.35,
  color: "rgba(246, 242, 232, 0.46)",
});

export const footer = style({
  width: "100%",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
});

export const footerActions = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  flexShrink: 0,
});

export const cancelBtn = style({
  appearance: "none",
  height: t.size.control,
  padding: "0 22px",
  borderRadius: "999px",
  border: "1px solid rgba(255, 255, 255, 0.14)",
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "rgba(246, 242, 232, 0.82)",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 500,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      borderColor: "rgba(255, 255, 255, 0.28)",
      color: "#fbf7ed",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

export const submitBtn = style({
  appearance: "none",
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "10px",
  height: t.size.control,
  minWidth: "152px",
  padding: "0 24px",
  borderRadius: "999px",
  border: "1px solid #efe9d8",
  backgroundColor: "#efe9d8",
  color: "#111113",
  fontFamily: t.font.face,
  fontSize: t.type.md,
  fontWeight: 600,
  cursor: "pointer",
  selectors: {
    "&:hover:not(:disabled)": {
      backgroundColor: "#f7f2e6",
      borderColor: "#f7f2e6",
    },
    "&:focus-visible": focus,
    "&:disabled": { opacity: 0.45, cursor: "default" },
  },
});

const spin = keyframes({ to: { transform: "rotate(360deg)" } });

export const spinner = style({
  width: "16px",
  height: "16px",
  "@media": {
    [standardMotion]: { animation: `${spin} 0.9s linear infinite` },
  },
});
