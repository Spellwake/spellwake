import { createVar, globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

/**
 * 0 when surfaces are see-through, 1 when they must be solid. Everything
 * translucent in the application derives from this one switch, so a reader's
 * transparency or contrast preference changes the frame and the controls together.
 */
export const solid = createVar();
/** The shared backdrop filter, disabled for solid surfaces. */
export const frost = createVar();

/** A surface colour that is `share` percent opaque over artwork and fully opaque when solid. */
const through = (colour: string, share: number): string =>
  `color-mix(in srgb, ${colour} calc(${share}% + ${100 - share}% * ${solid}), transparent)`;

/** The same tint and adaptive frost under the navigation and floating table controls. */
export const navigationGlass = {
  background: through("#0c0d12", 52),
  backdropFilter: frost,
  WebkitBackdropFilter: frost,
} as const;

export const glassSurface = {
  ...navigationGlass,
  boxShadow: "inset 0 1px 0 #f6e9d314, inset 0 -1px 0 #00000059",
  "@media": {
    "(forced-colors: active)": { border: "1px solid CanvasText" },
  },
} as const;
export const glassEdge = "#f6e9d329";

const FROST = "blur(14px)";
globalStyle("html:root", {
  vars: {
    [solid]: "0",
    [frost]: FROST,
    // Canonical smoked-obsidian glass surfaces, wired through `solid` so
    // reduced-transparency and high-contrast preferences apply uniformly.
    [t.glass.panel]: through("#0c0d12", 78),
    [t.glass.control]: through("#0e0f14", 74),
    [t.glass.elevated]: through("#101117", 92),
    [t.glass.recessed]: through("#08090d", 42),
    [t.glass.blurPanel]: "blur(20px)",
    [t.glass.blurControl]: frost,
    // Library control surfaces become smoked obsidian glass through the same switch.
    [t.color.surface]:
      `linear-gradient(180deg, ${through("#14151c", 56)} 0%, ${through("#0c0d12", 48)} 100%)`,
    [t.color.field]: through("#0c0d12", 72),
    [t.color.emphasis]: through("#3c301c", 54),
    [t.color.hover]:
      `linear-gradient(180deg, ${through("#22232c", 72)} 0%, ${through("#14151c", 64)} 100%)`,
    [t.color.headerFill]:
      `linear-gradient(180deg, ${through("#16171f", 72)} 0%, ${through("#0e0f14", 66)} 100%)`,
    [t.color.headerField]: through("#0e0f14", 74),
    [t.effect.backdrop]: frost,
  },
  "@supports": {
    // Without a blur, busy artwork would show through sharply behind text.
    "not ((backdrop-filter: blur(1px)) or (-webkit-backdrop-filter: blur(1px)))":
      {
        vars: {
          [solid]: "0.8",
          [frost]: "none",
          [t.glass.blurPanel]: "none",
        },
      },
  },
  "@media": {
    "(prefers-reduced-transparency: reduce)": {
      vars: { [solid]: "1", [frost]: "none", [t.glass.blurPanel]: "none" },
    },
    "(prefers-contrast: more)": {
      vars: { [solid]: "1", [frost]: "none", [t.glass.blurPanel]: "none" },
    },
    "(forced-colors: active)": {
      vars: { [solid]: "1", [frost]: "none", [t.glass.blurPanel]: "none" },
    },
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
