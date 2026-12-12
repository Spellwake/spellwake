import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as shelf from "./deck-shelf.css";

/** Keep keyboard focus clear of the shelf caption for each case silhouette. */
const shelfButton = (inset: string) =>
  style([
    shelf.open,
    {
      selectors: {
        "&:focus-visible": { outline: "none" },
        "&:focus-visible::after": {
          content: '""',
          position: "absolute",
          inset,
          outline: `2px solid ${t.color.focus}`,
          borderRadius: t.radius.md,
          pointerEvents: "none",
        },
      },
    },
  ]);

export const openDeck = shelfButton("2% 1% 5%");
export const openCube = shelfButton("8% -3%");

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
