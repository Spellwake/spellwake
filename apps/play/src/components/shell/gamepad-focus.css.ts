import { globalStyle } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

/**
 * Visible focus ring for elements navigated via controller (D-pad / Left Stick).
 * Automatically cleared on mouse/touch pointer activity so desktop hover stays quiet.
 */
globalStyle('[data-gamepad-focus="true"]:focus', {
  outline: `2px solid ${t.color.focus}`,
  outlineOffset: "2px",
});

globalStyle('button[data-zone][data-gamepad-focus="true"]:focus', {
  outline: `3px solid ${t.color.focus}`,
  outlineOffset: "3px",
});
