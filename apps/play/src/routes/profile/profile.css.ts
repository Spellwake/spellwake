import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const hairline = "rgba(248, 234, 204, 0.14)";
const focus = {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
} as const;

export const shell = style({
  selectors: {
    "&&": {
      width: "min(860px, 92vw)",
    },
  },
});

export const unavailableShell = style({
  selectors: { "&&": { width: "min(460px, 90vw)" } },
});

globalStyle(`${unavailableShell} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
});

export const heroStack = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "16px",
  width: "100%",
  textAlign: "center",
});

export const username = style({
  margin: "-8px 0 0",
  maxWidth: "100%",
  font: `500 28px/1.18 ${shellTokens.serif}`,
  letterSpacing: "-0.01em",
  color: shellTokens.ink,
  textShadow: "0 2px 18px rgba(0, 0, 0, 0.72)",
  overflowWrap: "anywhere",
});

export const rightPane = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  paddingTop: "4px",
});

export const rightHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  paddingRight: "36px",
});

export const sectionTitle = style({
  margin: 0,
  font: `500 24px/1.2 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const ranks = style({
  flex: 1,
  minHeight: 0,
  overflowY: "auto",
  overscrollBehavior: "contain",
  scrollbarWidth: "thin",
  scrollbarColor: "#71674f transparent",
  selectors: { "&:focus-visible": focus },
});

export const rankList = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexDirection: "column",
  borderTop: `1px solid ${hairline}`,
});

export const rankRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "16px",
  padding: "13px 4px",
  borderBottom: `1px solid ${hairline}`,
});

export const rankFormat = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
  minWidth: 0,
});

export const formatName = style({
  font: `500 16px/1.25 ${t.font.face}`,
  color: shellTokens.ink,
});

export const record = style({
  font: `400 13px/1.25 ${t.font.face}`,
  color: t.color.muted,
  fontVariantNumeric: "tabular-nums",
});

export const rankMeta = style({
  display: "flex",
  alignItems: "center",
  gap: "14px",
  flexShrink: 0,
});

export const rating = style({
  minWidth: "48px",
  textAlign: "right",
  font: `600 15px/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: shellTokens.ink,
});

export const note = style({
  margin: "24px 0",
  textAlign: "center",
  font: `400 15px/1.4 ${t.font.face}`,
  color: t.color.muted,
});

export const skeleton = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  marginTop: "12px",
});

export const unavailable = style({
  margin: 0,
  padding: "40px 28px",
  textAlign: "center",
  font: `500 22px/1.3 ${shellTokens.serif}`,
  color: shellTokens.ink,
});
