import {
  createGlobalTheme,
  createThemeContract,
  globalStyle,
  style,
} from "@vanilla-extract/css";

/**
 * Semantic design token contract for Spellwake's Obsidian Glass & Sculpted Gold
 * component system.
 *
 * Typography is consolidated to exactly 3 families:
 * - display: Lora (titles, navigation, deck & card headings)
 * - ui: Plus Jakarta Sans (controls, labels, body copy)
 * - mono: IBM Plex Mono (tabular numbers, mana counts, ratings, keycaps)
 *
 * Surfaces use saturated, luminous smoked-obsidian frosted glass over artwork
 * and the 3D tabletop, stepping cleanly to opaque high-contrast surfaces when
 * reduced transparency or high contrast is requested.
 */
export const obsidianVars = createThemeContract({
  surface: {
    backdrop: null,
    glass: null,
    glassRaised: null,
    glassHover: null,
    glassRecessed: null,
    popover: null,
    overlayScrim: null,
    dangerTint: null,
    dangerTintHover: null,
  },
  effect: {
    frost: null,
    frostStrong: null,
  },
  edge: {
    hairline: null,
    topBevel: null,
    bottomShade: null,
    hover: null,
    brass: null,
    brassSubtle: null,
    teal: null,
    danger: null,
  },
  ink: {
    primary: null,
    secondary: null,
    muted: null,
    onBrass: null,
    danger: null,
    teal: null,
  },
  accent: {
    brassTop: null,
    brassBottom: null,
    brassHoverTop: null,
    brassHoverBottom: null,
    brassDot: null,
    brassGlow: null,
    teal: null,
    tealGlow: null,
    unread: null,
  },
  shadow: {
    control: null,
    raised: null,
    popover: null,
    brassButton: null,
    tealFocus: null,
  },
  font: {
    ui: null,
    display: null,
    mono: null,
  },
  radius: {
    sm: null,
    md: null,
    lg: null,
    pill: null,
  },
  space: {
    xs: null,
    sm: null,
    md: null,
    lg: null,
    xl: null,
  },
  motion: {
    fast: null,
    base: null,
    ease: null,
  },
});

createGlobalTheme(":root", obsidianVars, {
  surface: {
    backdrop: "#080b12",
    // Luminous smoked-obsidian glass: rich depth with clear saturated bleed-through
    glass:
      "linear-gradient(180deg, rgba(16, 22, 34, 0.56) 0%, rgba(9, 13, 21, 0.48) 100%)",
    glassRaised:
      "linear-gradient(180deg, rgba(24, 31, 46, 0.68) 0%, rgba(13, 18, 28, 0.60) 100%)",
    glassHover:
      "linear-gradient(180deg, rgba(32, 41, 58, 0.74) 0%, rgba(18, 24, 36, 0.66) 100%)",
    glassRecessed: "rgba(7, 10, 17, 0.54)",
    // Overlays and floating menus stay denser for effortless legibility
    popover:
      "linear-gradient(180deg, rgba(18, 24, 36, 0.84) 0%, rgba(10, 14, 22, 0.88) 100%)",
    overlayScrim: "rgba(5, 8, 14, 0.66)",
    dangerTint: "rgba(128, 34, 44, 0.54)",
    dangerTintHover: "rgba(158, 42, 54, 0.72)",
  },
  effect: {
    frost: "blur(14px) saturate(160%)",
    frostStrong: "blur(20px) saturate(170%)",
  },
  edge: {
    hairline: "rgba(248, 234, 204, 0.18)",
    topBevel: "rgba(255, 248, 228, 0.24)",
    bottomShade: "rgba(0, 0, 0, 0.48)",
    hover: "rgba(234, 200, 132, 0.52)",
    brass: "rgba(232, 196, 122, 0.88)",
    brassSubtle: "rgba(226, 188, 114, 0.38)",
    teal: "#5ec7c4",
    danger: "rgba(238, 126, 126, 0.48)",
  },
  ink: {
    primary: "#f7f1e6",
    secondary: "#d9d0c0",
    muted: "#a69f92",
    onBrass: "#151008",
    danger: "#f8c2bc",
    teal: "#9fe9e6",
  },
  accent: {
    brassTop: "#fae5b2",
    brassBottom: "#c49648",
    brassHoverTop: "#fff0c9",
    brassHoverBottom: "#d5a756",
    brassDot: "#f4da98",
    brassGlow: "rgba(232, 192, 114, 0.42)",
    teal: "#5ec7c4",
    tealGlow: "rgba(94, 199, 196, 0.48)",
    unread: "#f4da98",
  },
  shadow: {
    control: "0 10px 28px rgba(0, 0, 0, 0.42)",
    raised: "0 16px 42px rgba(0, 0, 0, 0.54)",
    popover: "0 26px 68px rgba(0, 0, 0, 0.68)",
    brassButton:
      "0 10px 28px rgba(0, 0, 0, 0.46), 0 0 24px rgba(232, 192, 114, 0.28)",
    tealFocus: "0 0 0 2px #5ec7c4, 0 0 24px rgba(94, 199, 196, 0.52)",
  },
  font: {
    ui: '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif',
    display: '"Lora", Georgia, serif',
    mono: '"IBM Plex Mono", ui-monospace, monospace',
  },
  radius: {
    sm: "10px",
    md: "13px",
    lg: "18px",
    pill: "999px",
  },
  space: {
    xs: "6px",
    sm: "10px",
    md: "16px",
    lg: "24px",
    xl: "36px",
  },
  motion: {
    fast: "130ms",
    base: "210ms",
    ease: "cubic-bezier(0.22, 1, 0.36, 1)",
  },
});

/**
 * Retained for backwards compatibility with routes that still attach the class
 * name explicitly; `obsidianVars` are now bound globally on `:root` so every
 * Spellwake route shares the unified Obsidian Glass & Sculpted Gold tokens.
 */
export const obsidianBrassTheme = style({});

globalStyle(":root", {
  "@media": {
    "(prefers-reduced-transparency: reduce)": {
      vars: {
        [obsidianVars.surface.glass]: "rgba(15, 19, 28, 0.96)",
        [obsidianVars.surface.glassRaised]: "rgba(21, 26, 38, 0.98)",
        [obsidianVars.surface.glassHover]: "rgba(28, 35, 50, 0.98)",
        [obsidianVars.surface.glassRecessed]: "rgba(10, 13, 20, 0.98)",
        [obsidianVars.surface.popover]: "rgba(15, 19, 28, 0.99)",
        [obsidianVars.effect.frost]: "none",
        [obsidianVars.effect.frostStrong]: "none",
      },
    },
    "(prefers-contrast: more)": {
      vars: {
        [obsidianVars.surface.glass]: "rgba(12, 16, 24, 0.98)",
        [obsidianVars.surface.glassRaised]: "rgba(18, 24, 36, 0.99)",
        [obsidianVars.surface.glassHover]: "rgba(26, 34, 50, 1)",
        [obsidianVars.surface.glassRecessed]: "rgba(8, 11, 18, 1)",
        [obsidianVars.surface.popover]: "rgba(12, 16, 24, 1)",
        [obsidianVars.edge.hairline]: "rgba(248, 234, 204, 0.44)",
        [obsidianVars.effect.frost]: "none",
        [obsidianVars.effect.frostStrong]: "none",
      },
    },
  },
});
