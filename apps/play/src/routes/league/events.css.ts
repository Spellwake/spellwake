import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { shellTokens } from "../../components/shell/shell.css";

const champagne = "#e7cf9f";
const muted = "#b9ae99";
const rule = "#a698774c";

export const tabsWrap = style({
  marginTop: "22px",
  flex: 1,
  minHeight: 0,
  display: "flex",
  flexDirection: "column",
});

export const grid = style({
  display: "grid",
  gridTemplateColumns: "repeat(auto-fill, minmax(300px, 1fr))",
  gap: "14px",
  marginTop: "14px",
  overflowY: "auto",
  paddingBottom: "24px",
});

export const card = style({
  display: "flex",
  flexDirection: "column",
  gap: "10px",
  padding: "16px 18px",
  borderRadius: "14px",
  border: "1px solid rgba(255, 255, 255, 0.11)",
  background:
    "linear-gradient(180deg, rgba(25, 29, 39, 0.82), rgba(15, 19, 28, 0.90))",
  backdropFilter: "blur(22px) saturate(1.14)",
  WebkitBackdropFilter: "blur(22px) saturate(1.14)",
  boxShadow:
    "inset 0 1px 0 rgba(255, 248, 228, 0.08), 0 14px 32px rgba(0, 0, 0, 0.30)",
});

export const cardHead = style({
  display: "flex",
  justifyContent: "space-between",
  alignItems: "flex-start",
  gap: "10px",
});

export const cardTitle = style({
  margin: 0,
  font: `500 20px/1.25 ${shellTokens.serif}`,
  color: shellTokens.ink,
});

export const metaLine = style({
  margin: 0,
  fontSize: "13px",
  color: muted,
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
  alignItems: "center",
});

export const metaAccent = style({
  color: champagne,
});

export const actions = style({
  marginTop: "auto",
  paddingTop: "8px",
  borderTop: `1px solid ${rule}`,
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
  alignItems: "center",
  justifyContent: "space-between",
});

export const actionGroup = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "8px",
  alignItems: "center",
  marginLeft: "auto",
  flexShrink: 0,
});

export const rosterList = style({
  listStyle: "none",
  margin: "12px 0 0",
  padding: 0,
  display: "flex",
  flexDirection: "column",
  gap: "8px",
});

export const rosterRow = style({
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "12px",
  padding: "10px 12px",
  borderRadius: "8px",
  border: `1px solid ${rule}`,
  background: "rgba(14, 17, 26, 0.7)",
  fontSize: "14px",
  color: shellTokens.ink,
});

export const dialogStack = style({
  display: "flex",
  flexDirection: "column",
  gap: "14px",
  marginTop: "8px",
});

export const trophyRecord = style({
  font: `600 13px/1 ${t.font.face}`,
  color: champagne,
});

export const statusPill = style({
  display: "inline-flex",
  alignItems: "center",
  padding: "4px 9px",
  borderRadius: "999px",
  border: `1px solid ${rule}`,
  background: "rgba(231, 207, 159, 0.08)",
  color: champagne,
  fontSize: "12px",
  fontWeight: 500,
  whiteSpace: "nowrap",
});

export const dialogLead = style({
  margin: 0,
  fontSize: "14px",
  color: muted,
});

export const entrySummary = style({
  display: "flex",
  flexDirection: "column",
  gap: "2px",
  flex: "1 1 130px",
  minWidth: 0,
  fontSize: "13px",
  color: shellTokens.ink,
});

export const entrySub = style({
  fontSize: "12px",
  color: muted,
});

export const queueBanner = style({
  marginTop: "14px",
  padding: "12px 16px",
  borderRadius: "10px",
  border: `1px solid ${rule}`,
  background: "rgba(26, 22, 16, 0.72)",
  fontSize: "13px",
  lineHeight: 1.5,
  color: muted,
});

export const queueBadgeRow = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "6px",
});
