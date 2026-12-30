import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

export const dialog = style({
  width: "min(520px, calc(100vw - 28px))",
});

export const body = style({
  display: "flex",
  flexDirection: "column",
  gap: "16px",
  paddingTop: "2px",
});

export const subtitle = style({
  margin: "-8px 0 0",
  font: `400 ${t.type.sm}/1.4 ${t.font.face}`,
  color: t.ink.muted,
});

export const summaryCard = style({
  margin: 0,
  display: "flex",
  flexDirection: "column",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
  padding: "2px 14px",
});

export const summaryRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 0",
  font: `500 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  selectors: {
    "& + &::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const summaryVal = style({
  margin: 0,
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  flexWrap: "wrap",
  gap: "6px",
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  textAlign: "right",
});

export const prizeSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const freeLabel = style({
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  color: t.ink.primary,
});

export const dueError = style({
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.status.dangerInk,
});

export const packRowCard = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 12px",
  borderRadius: t.radius.sm,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: stage.shellBg,
});

export const rowLeft = style({
  display: "flex",
  alignItems: "center",
  gap: "12px",
  minWidth: 0,
  flex: 1,
});

export const packStillWrap = style({
  width: "56px",
  height: "70px",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  flexShrink: 0,
  overflow: "hidden",
});

export const packTextGroup = style({
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const rowName = style({
  font: `500 ${t.type.sm}/1.25 ${t.font.face}`,
  color: t.ink.primary,
  overflow: "hidden",
  textOverflow: "ellipsis",
  whiteSpace: "nowrap",
});

export const rowMeta = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "3px",
  font: `400 ${t.type.xs}/1.25 ${t.font.face}`,
  color: t.ink.muted,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
});

export const inlineCoinIcon = style({
  width: "13px",
  height: "13px",
  objectFit: "contain",
  display: "block",
  flexShrink: 0,
});

export const rowRight = style({
  display: "flex",
  alignItems: "center",
  flexShrink: 0,
});

export const remainderRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  paddingTop: "4px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
});

export const remainderCoin = style({
  selectors: {
    "&&": {
      fontSize: t.type.sm,
    },
  },
});

export const footerBar = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  width: "100%",
});

export const dueGroup = style({
  display: "flex",
  flexDirection: "column",
  gap: "3px",
});

export const dueLabel = style({
  font: `500 ${t.type.xs}/1.1 ${t.font.face}`,
  color: t.ink.secondary,
});

export const dueValueRow = style({
  display: "inline-flex",
  alignItems: "baseline",
  gap: "6px",
});

export const footerActions = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});
