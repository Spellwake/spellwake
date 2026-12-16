import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const steps = style({
  color: t.ink.secondary,
  fontSize: `max(15PX, ${t.type.md})`,
  lineHeight: 1.6,
  textWrap: "pretty",
});
globalStyle(`${steps} ol`, { margin: 0, paddingInlineStart: "1.4em" });
globalStyle(`${steps} li`, { paddingInlineStart: "0.35em" });
globalStyle(`${steps} li + li`, { marginTop: "1em" });
globalStyle(`${steps} li::marker`, { color: t.ink.gold, fontWeight: 600 });
globalStyle(`${steps} strong`, { color: t.ink.primary, fontWeight: 600 });
globalStyle(`${steps} svg`, { verticalAlign: "-0.1em" });
