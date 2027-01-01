import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as shelf from "../collection/deck-shelf.css";
export { caseStatus, openCube } from "../collection/deck-case.css";

/** A cube box is wider than a deck box, so its caption runs out to the box's own edges. */
export const cubeTile = style({ minWidth: 0 });
globalStyle(`${cubeTile} ${shelf.caption}`, { paddingInline: t.space.md });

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
