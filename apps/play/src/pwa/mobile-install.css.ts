import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t, dividerTokens } from "@spellwake/ui/tokens";

/** Numbered steps, separated by hairlines rather than boxed. */
export const steps = style({
  color: t.ink.secondary,
  fontFamily: t.font.face,
  fontSize: `max(15PX, ${t.type.md})`,
  lineHeight: 1.6,
  textWrap: "pretty",
});
globalStyle(`${steps} ol`, {
  margin: 0,
  padding: 0,
  listStyle: "none",
  counterReset: "install-step",
});
globalStyle(`${steps} li`, {
  position: "relative",
  counterIncrement: "install-step",
  paddingInlineStart: "2.6em",
});
globalStyle(`${steps} li + li`, {
  marginTop: "1em",
  paddingTop: "1em",
  background: `${dividerTokens.cutX} top / 100% 1px no-repeat`,
});
globalStyle(`${steps} li::before`, {
  content: "counter(install-step)",
  position: "absolute",
  insetInlineStart: "0.2em",
  color: t.ink.gold,
  fontFamily: t.font.display,
  fontSize: "1.5em",
  fontWeight: 500,
  // Keeps the larger numeral on the first line of its step.
  lineHeight: `calc(1.6 / 1.5)`,
});
globalStyle(`${steps} strong`, { color: t.ink.primary, fontWeight: 600 });
globalStyle(`${steps} svg`, { verticalAlign: "-0.1em", color: t.ink.gold });
