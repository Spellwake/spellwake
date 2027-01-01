import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

export const description = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  lineHeight: 1.5,
  color: t.color.muted,
  overflowWrap: "anywhere",
});

export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: "10px",
  marginTop: "20px",
});

globalStyle(`${actions}[data-tone="gold"] button:not([data-cancel])`, {
  background: t.ink.ivory,
  borderColor: t.ink.ivory,
  color: t.ink.inverse,
  fontWeight: 600,
  boxShadow: t.shadow.card,
});

globalStyle(`${actions}[data-tone="danger"] button:not([data-cancel])`, {
  background: t.status.dangerFill,
  borderColor: t.status.dangerBorder,
  color: t.status.dangerInk,
});
