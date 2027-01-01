import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

export const subjectStill = style({
  display: "block",
  pointerEvents: "none",
  userSelect: "none",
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
  padding: "12px 16px 12px 12px",
  borderRadius: t.radius.lg,
  border: `1px solid ${stage.paneDivider}`,
  backgroundColor: t.glass.recessed,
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
  paddingInline: "16px",
  font: `500 ${t.type.sm}/1.3 ${t.font.face}`,
  color: t.ink.secondary,
});

export const remainderCoin = style({
  selectors: {
    "&&": {
      fontSize: t.type.sm,
    },
  },
});

export const due = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const dueRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const dueLabel = style({
  font: `500 ${t.type.sm}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
});

export const dueCoin = style({
  selectors: { "&&": { fontSize: t.type.lg } },
});
