import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as shelf from "../collection/deck-shelf.css";

/** Keep keyboard focus clear of the shelf caption. */
export const openCube = style([
  shelf.open,
  {
    selectors: {
      "&:focus-visible": { outline: "none" },
      "&:focus-visible::after": {
        content: '""',
        position: "absolute",
        inset: "8% -3%",
        outline: `2px solid ${t.color.focus}`,
        borderRadius: t.radius.md,
        pointerEvents: "none",
      },
    },
  },
]);

export const caseStatus = style([
  shelf.boxStatus,
  {
    selectors: {
      "&&": {
        top: "50%",
        transform: "translate(-50%, -50%)",
        maxWidth: "90%",
        maxHeight: "90%",
      },
      '&[data-state="error"]': { animation: "none" },
    },
  },
]);

/** The preview remains within its grid cell while the dialog scales in. */
export const draftCase = style({
  position: "absolute",
  inset: 0,
  minWidth: 0,
  minHeight: 0,
  selectors: {
    "&:focus-visible": {
      outline: `2px solid ${t.color.focus}`,
      borderRadius: t.radius.md,
    },
  },
});

/** When the preview stacks above the rules, only the settings list should shrink. */
export const draftTabs = style({ flexShrink: 0 });
