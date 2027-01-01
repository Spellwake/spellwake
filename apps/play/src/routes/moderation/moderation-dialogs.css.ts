import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTop } from "@spellwake/ui/tokens";
import { well } from "../../components/utility-dialog.css";

/** What the report carries, and who can see it. */
export const privacy = style({
  display: "flex",
  alignItems: "flex-start",
  gap: "12px",
  color: t.ink.muted,
  font: `400 ${t.type.sm}/1.45 ${t.font.face}`,
});
globalStyle(`${privacy} > svg`, {
  flexShrink: 0,
  width: "18px",
  height: "18px",
  marginTop: "3px",
  color: t.ink.gold,
});
export const privacyText = style({ display: "grid", gap: "4px", minWidth: 0 });

/** The one thing to keep from a sent report. */
export const receipt = style([
  well,
  {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: "10px",
    paddingBlock: "28px",
    textAlign: "center",
  },
]);
export const receiptCode = style({
  color: t.ink.primary,
  font: `500 ${t.type.xl}/1.2 ${t.font.mono}`,
  letterSpacing: "0.04em",
  overflowWrap: "anywhere",
  userSelect: "all",
  WebkitUserSelect: "all",
});

export const restriction = style([
  well,
  { display: "flex", flexDirection: "column", gap: "12px" },
]);
export const row = style({
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "8px 12px",
});
export const scope = style({
  margin: 0,
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.25 ${t.font.display}`,
  letterSpacing: "-0.01em",
});
export const reason = style({
  margin: 0,
  color: t.ink.secondary,
  font: `400 ${t.type.sm}/1.5 ${t.font.face}`,
  overflowWrap: "anywhere",
});
export const expiry = style({
  color: t.ink.muted,
  font: `400 ${t.type.xs}/1.4 ${t.font.face}`,
});
export const pill = style({
  padding: "4px 11px",
  borderRadius: t.radius.pill,
  border: `1px solid ${t.glass.border}`,
  color: t.ink.secondary,
  font: `500 ${t.type.xs}/1.2 ${t.font.face}`,
  whiteSpace: "nowrap",
  selectors: {
    '&[data-tone="danger"]': {
      color: t.status.dangerInk,
      backgroundColor: t.status.dangerFill,
      borderColor: t.status.dangerBorder,
    },
    '&[data-tone="warning"]': {
      color: t.status.warningInk,
      backgroundColor: t.status.warningFill,
      borderColor: t.status.warningBorder,
    },
  },
});
export const appeal = style([
  dividerTop,
  {
    display: "flex",
    flexDirection: "column",
    gap: "14px",
    marginTop: "4px",
    paddingTop: "18px",
  },
]);
export const appealActions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: "10px",
});
