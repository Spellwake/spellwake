import { createVar, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

/**
 * 0 when surfaces are see-through, 1 when they must be solid. Everything
 * translucent in the application derives from this one switch, so a reader's
 * transparency or contrast preference changes the frame and the controls together.
 */
export const solid = createVar();
/** The blur and saturation behind a see-through surface, or none when solid. */
export const frost = createVar();

/** A surface colour that is `share` percent opaque over artwork and fully opaque when solid. */
const through = (colour: string, share: number): string =>
  `color-mix(in srgb, ${colour} calc(${share}% + ${100 - share}% * ${solid}), transparent)`;

/** Shared frame glass: the header, section rail, section strip and dock. */
export const glassSurface = {
  background: through("#0a1018", 46),
  backdropFilter: frost,
  WebkitBackdropFilter: frost,
  boxShadow: "inset 0 1px 0 #f6e9d314, inset 0 -1px 0 #00000059",
  "@media": {
    "(forced-colors: active)": { border: "1px solid CanvasText" },
  },
} as const;
export const glassEdge = "#f6e9d329";

const FROST = "blur(14px) saturate(160%)";
globalStyle("html:root", {
  vars: {
    [solid]: "0",
    [frost]: FROST,
    // Library control surfaces become luminous obsidian glass through the same switch.
    [t.color.surface]:
      `linear-gradient(180deg, ${through("#101622", 56)} 0%, ${through("#090d15", 48)} 100%)`,
    [t.color.field]: through("#070a11", 54),
    [t.color.emphasis]: through("#3c301c", 54),
    [t.color.hover]:
      `linear-gradient(180deg, ${through("#20293a", 72)} 0%, ${through("#121824", 64)} 100%)`,
    [t.color.headerFill]:
      `linear-gradient(180deg, ${through("#141a26", 58)} 0%, ${through("#0b0f18", 52)} 100%)`,
    [t.color.headerField]: through("#080c14", 56),
    [t.effect.backdrop]: frost,
  },
  "@supports": {
    // Without a blur, busy artwork would show through sharply behind text.
    "not ((backdrop-filter: blur(1px)) or (-webkit-backdrop-filter: blur(1px)))":
      { vars: { [solid]: "0.8", [frost]: "none" } },
  },
  "@media": {
    "(prefers-reduced-transparency: reduce)": {
      vars: { [solid]: "1", [frost]: "none" },
    },
    "(prefers-contrast: more)": { vars: { [solid]: "1", [frost]: "none" } },
    "(forced-colors: active)": { vars: { [solid]: "1", [frost]: "none" } },
  },
});

/** Smallest touch target, in real pixels, whatever the display density. */
export const TOUCH_TARGET = "44PX";
export const touch = "(pointer: coarse)";
// Controls keep their designed size and never drop below a fingertip on touch screens.
globalStyle("html:root", {
  "@media": {
    [touch]: {
      vars: {
        [t.size.control]: `max(52px, ${TOUCH_TARGET})`,
        [t.size.compact]: `max(50px, ${TOUCH_TARGET})`,
        [t.size.compactAction]: `max(44px, ${TOUCH_TARGET})`,
      },
    },
  },
});
