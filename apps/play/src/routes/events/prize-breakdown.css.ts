import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const prizeHeader = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "10px",
});

export const prizeTitle = style({
  font: `600 ${t.type.xs}/1 ${t.font.face}`,
  letterSpacing: "0.06em",
  textTransform: "uppercase",
  color: t.ink.muted,
});

export const prizeMeta = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  gap: "4px",
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  textAlign: "right",
});

export const prizeMetaCoinIcon = style({
  width: "13px",
  height: "13px",
  display: "block",
  flexShrink: 0,
});

export const prizeList = style({
  display: "flex",
  flexDirection: "column",
  gap: "6px",
});

export const prizeRow = style({
  display: "flex",
  alignItems: "center",
  gap: "10px",
  padding: "8px 10px",
  borderRadius: t.radius.md,
  border: `1px solid ${t.glass.border}`,
  backgroundColor: t.glass.recessed,
});

/**
 * Medal rank badges matching Host Table (`table-lobby.css.ts` prizeRankGold/Silver/Bronze/Neutral).
 */
export const prizeBadge = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  minWidth: "40px",
  padding: "3px 8px",
  borderRadius: t.radius.sm,
  border: `1px solid ${t.glass.divider}`,
  backgroundColor: t.glass.recessed,
  font: `600 ${t.type.xs}/1.1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  textAlign: "center",
  whiteSpace: "nowrap",
  flexShrink: 0,
  userSelect: "none",
  WebkitUserSelect: "none",
  selectors: {
    '&[data-medal="gold"]': {
      backgroundColor: "rgba(232, 189, 98, 0.20)" /* token-allow: rank-tier gold medal fill */,
      borderColor: "rgba(238, 198, 112, 0.52)" /* token-allow: rank-tier gold medal border */,
      color: "#f6dc96" /* token-allow: rank-tier gold medal ink */,
    },
    '&[data-medal="silver"]': {
      backgroundColor: "rgba(194, 206, 224, 0.16)" /* token-allow: rank-tier silver medal fill */,
      borderColor: "rgba(206, 218, 236, 0.44)" /* token-allow: rank-tier silver medal border */,
      color: "#e2eaf5" /* token-allow: rank-tier silver medal ink */,
    },
    '&[data-medal="bronze"]': {
      backgroundColor: "rgba(196, 122, 74, 0.18)" /* token-allow: rank-tier bronze medal fill */,
      borderColor: "rgba(208, 136, 88, 0.44)" /* token-allow: rank-tier bronze medal border */,
      color: "#e4a67a" /* token-allow: rank-tier bronze medal ink */,
    },
  },
});

export const prizeShare = style({
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.muted,
  whiteSpace: "nowrap",
});

export const prizeValueGroup = style({
  marginLeft: "auto",
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  lineHeight: 1,
  flexShrink: 0,
});

export const prizeCoinIcon = style({
  width: "14px",
  height: "14px",
  display: "block",
  flexShrink: 0,
});

export const prizeCoinValue = style({
  selectors: {
    "&&": {
      display: "inline-flex",
      alignItems: "center",
      fontSize: t.type.sm,
      lineHeight: 1,
      fontWeight: 600,
    },
  },
});

export const prizePercentValue = style({
  font: `600 ${t.type.sm}/1 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.primary,
  whiteSpace: "nowrap",
});

export const prizeUnitSuffix = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
});

export const prizeFootnote = style({
  margin: 0,
  font: `500 ${t.type.xs}/1.35 ${t.font.face}`,
  fontVariantNumeric: "tabular-nums",
  color: t.ink.quiet,
});

export const prizeSummaryInline = style({
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "flex-end",
  flexWrap: "wrap",
  gap: "5px",
  lineHeight: 1,
  fontVariantNumeric: "tabular-nums",
});

export const prizeSummaryCoin = style({
  selectors: {
    "&&": {
      display: "inline-flex",
      alignItems: "center",
      fontSize: t.type.sm,
      lineHeight: 1,
      fontWeight: 600,
    },
  },
});

export const prizeSummaryTag = style({
  font: `500 ${t.type.xs}/1 ${t.font.face}`,
  color: t.ink.muted,
  whiteSpace: "nowrap",
});
