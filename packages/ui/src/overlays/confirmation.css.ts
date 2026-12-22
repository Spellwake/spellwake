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
  background: t.color.primaryFill,
  borderColor: t.color.goldEdge,
  color: "#17130c",
  fontWeight: 600,
  boxShadow:
    "inset 0 1px 0 rgba(255, 252, 236, 0.68), 0 8px 22px rgba(0, 0, 0, 0.42)",
});

globalStyle(`${actions}[data-tone="danger"] button:not([data-cancel])`, {
  background: "rgba(116, 36, 44, 0.56)",
  borderColor: "rgba(232, 122, 122, 0.44)",
  color: "#f5bdb7",
});
