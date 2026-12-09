import { style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerTokens,
  splitStageTokens as stage,
} from "@spellwake/ui/tokens";

export const dialog = style({
  width: "min(500px, calc(100vw - 28px))",
});

export const body = style({
  display: "flex",
  flexDirection: "column",
  gap: "12px",
  paddingTop: "2px",
});

export const subtitle = style({
  margin: "-6px 0 0",
  font: `400 ${t.type.xs}/1.4 ${t.font.face}`,
  color: t.ink.muted,
});

export const entrySummaryRow = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  paddingBlock: "10px",
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.secondary,
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
    "&::after": {
      content: '""',
      position: "absolute",
      bottom: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: dividerTokens.cutX,
      pointerEvents: "none",
    },
  },
});

export const freeLabel = style({
  font: `600 ${t.type.md}/1 ${t.font.face}`,
  color: t.ink.primary,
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
  display: "inline-block",
  flexShrink: 0,
  verticalAlign: "middle",
});

export const rowRight = style({
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "6px",
  flexShrink: 0,
});

export const creditPositive = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  color: t.status.liveInk,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  textAlign: "right",
});

export const creditZero = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "4px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.quiet,
  fontVariantNumeric: "tabular-nums",
  whiteSpace: "nowrap",
  textAlign: "right",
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

export const deckSection = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const deckHeaderRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px",
});

export const deckFormatTag = style({
  font: `400 ${t.type.xs}/1.2 ${t.font.face}`,
  color: t.ink.muted,
});

export const deckError = style({
  display: "flex",
  alignItems: "flex-start",
  gap: "10px",
  padding: "11px 12px",
  borderRadius: t.radius.md,
  backgroundColor: t.status.dangerFill,
  border: `1px solid ${t.status.dangerBorder}`,
  color: t.status.dangerInk,
});

export const deckErrorIcon = style({
  flexShrink: 0,
  marginTop: "2px",
});

export const deckErrorTitle = style({
  margin: "0 0 2px",
  font: `600 ${t.type.xs}/1.3 ${t.font.face}`,
  color: t.status.dangerInk,
});

export const deckErrorBody = style({
  margin: 0,
  font: `400 ${t.type.xs}/1.4 ${t.font.face}`,
  color: t.status.dangerInk,
  opacity: 0.88,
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

export const dueStrike = style({
  font: `400 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.quiet,
  textDecoration: "line-through",
  fontVariantNumeric: "tabular-nums",
});

export const dueCoinInsufficient = style({
  selectors: {
    "&&": {
      color: t.status.dangerInk,
    },
  },
});

export const footerActions = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "8px",
});
