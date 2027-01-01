import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { chamberShell, footerAction } from "../stage-dialog.css";

export const shell = style([
  chamberShell,
  {
    selectors: {
      '&&[data-presentation="dialog"]': { width: "min(600px, 92vw)" },
    },
  },
]);
// The deck or cube being exported, in the same gold that names its format elsewhere.
globalStyle(`${shell} > header p`, {
  color: t.ink.gold,
  fontSize: t.type.sm,
  fontWeight: 500,
  overflowWrap: "anywhere",
});

/** Wide enough that "Copied" never moves the button beside it. */
export const copy = style([footerAction, {}]);
globalStyle(`${copy}[data-copied="true"]`, {
  color: t.ink.goldBright,
  borderColor: t.color.goldEdge,
});
