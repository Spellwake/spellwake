import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";
import { HAIRLINE_CUT_X } from "../../components/stage/split-stage.css";

const champagne = "#e2c489";
const edge = "rgba(255, 255, 255, 0.11)";
const rule = "rgba(255, 255, 255, 0.08)";
const phone = ':root[data-device="phone"] &';

export const page = style({
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
  gap: "20px",
  padding: `${shellTokens.stagePadTop} ${shellTokens.stagePadInline} 28px`,
  overflowY: "auto",
  overscrollBehavior: "contain",
  selectors: {
    [phone]: { padding: "18px 18px 130px", gap: "14px" },
  },
});

export const header = style({
  display: "flex",
  alignItems: "flex-end",
  justifyContent: "space-between",
  gap: "16px",
  flexWrap: "wrap",
});

export const title = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "34px",
  fontWeight: 500,
  lineHeight: 1.15,
  color: shellTokens.ink,
  selectors: {
    [phone]: { fontSize: "28px" },
  },
});

export const summary = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "14px",
  padding: "10px 16px",
  borderRadius: "12px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(17, 21, 29, 0.80)",
  backdropFilter: "blur(18px) saturate(135%)",
  WebkitBackdropFilter: "blur(18px) saturate(135%)",
  fontFamily: t.font.face,
  fontSize: "14px",
  color: "#b8b3a6",
});

export const summaryValue = style({
  fontFamily: t.font.mono,
  fontWeight: 600,
  color: shellTokens.ink,
  fontVariantNumeric: "tabular-nums",
});

export const summaryDivider = style({
  width: "1px",
  height: "18px",
  backgroundColor: rule,
});

export const grid = style({
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))",
  gap: "16px",
});

export const card = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  padding: "20px",
  borderRadius: "16px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(17, 21, 29, 0.80)",
  backdropFilter: "blur(18px) saturate(135%)",
  WebkitBackdropFilter: "blur(18px) saturate(135%)",
  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.40)",
  selectors: {
    '&[data-claimed="true"]': {
      borderColor: "rgba(226, 196, 137, 0.36)",
      background:
        "linear-gradient(155deg, rgba(28, 26, 24, 0.86) 0%, rgba(15, 18, 25, 0.86) 100%)",
    },
  },
});

export const cardHead = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
});

export const cardTitle = style({
  margin: 0,
  fontFamily: shellTokens.serif,
  fontSize: "21px",
  fontWeight: 500,
  lineHeight: 1.2,
  color: shellTokens.ink,
});

export const statusPill = style({
  display: "inline-flex",
  alignItems: "center",
  gap: "5px",
  padding: "4px 10px",
  borderRadius: "999px",
  border: `1px solid ${edge}`,
  backgroundColor: "rgba(255, 255, 255, 0.04)",
  color: "#9a958a",
  fontFamily: t.font.face,
  fontSize: "12px",
  fontWeight: 600,
  lineHeight: 1.1,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-claimed="true"]': {
      borderColor: "rgba(226, 196, 137, 0.42)",
      backgroundColor: "rgba(226, 196, 137, 0.14)",
      color: "#ead2a0",
    },
  },
});

export const progressWrap = style({
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const progressMeta = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "13px",
  color: "#9a958a",
  fontFamily: t.font.mono,
  fontVariantNumeric: "tabular-nums",
});

export const progressTrack = style({
  width: "100%",
  height: "6px",
  borderRadius: "999px",
  backgroundColor: "rgba(255, 255, 255, 0.08)",
  overflow: "hidden",
});

export const progressFill = style({
  height: "100%",
  borderRadius: "999px",
  background: `linear-gradient(90deg, #b89558 0%, ${champagne} 100%)`,
  transition: "width 240ms ease",
});

export const cardFoot = style({
  position: "relative",
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  paddingTop: "12px",
  selectors: {
    "&::before": {
      content: '""',
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      height: "1px",
      background: HAIRLINE_CUT_X,
      pointerEvents: "none",
    },
  },
});

export const rewardLabel = style({
  fontSize: "13px",
  fontWeight: 500,
  color: "#9a958a",
});
