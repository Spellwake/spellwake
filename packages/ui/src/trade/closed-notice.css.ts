import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "../controls.css";

const serif = '"Lora", Georgia, serif';

export const panel = style({
  boxSizing: "border-box",
  width: "100%",
  maxWidth: 520,
  padding: "24px 26px",
  border: `1px solid ${t.color.edge}`,
  borderRadius: 16,
  background: t.glass.panel,
  backdropFilter: t.glass.blurPanel,
  WebkitBackdropFilter: t.glass.blurPanel,
  boxShadow:
    "inset 0 1px 0 rgba(255, 244, 214, 0.16), 0 18px 46px rgba(0, 0, 0, 0.46)",
  color: t.color.ink,
  fontFamily: t.font.face,
});

export const copy = style({ paddingInline: 0 });

export const title = style({
  display: "block",
  width: "fit-content",
  margin: 0,
  fontFamily: serif,
  fontWeight: 500,
  fontSize: 28,
  lineHeight: 1.2,
  color: t.color.ink,
  overflowWrap: "anywhere",
});

globalStyle(`${panel}[data-reason=unavailable] ${title}`, {
  fontSize: 24,
  color: t.color.muted,
});

export const detail = style({
  margin: "8px 0 0",
  fontSize: 18,
  lineHeight: 1.45,
  color: t.color.muted,
  overflowWrap: "anywhere",
});

export const footer = style({
  marginTop: 20,
  borderTop: "1px solid rgba(255, 244, 214, 0.12)",
  paddingTop: 18,
});

export const back = style({
  selectors: {
    "&&": {
      minWidth: 0,
      width: "auto",
      height: 40,
      borderRadius: 10,
      border: `1px solid ${t.color.goldEdge}`,
      fontFamily: t.font.face,
      fontSize: 14,
      fontWeight: 500,
      background: t.glass.control,
      color: t.color.ink,
      gap: 8,
      paddingInline: "14px 18px",
      boxShadow: "inset 0 1px 0 rgba(255, 244, 214, 0.12)",
    },
    "&&:enabled:hover": {
      borderColor: t.color.gold,
      background: t.glass.elevated,
    },
  },
});

globalStyle(`${back} span svg`, { width: 18, height: 18 });
globalStyle(`${back}${back}`, {
  "@media": { "(pointer: coarse)": { minHeight: "44PX" } },
});
