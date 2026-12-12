import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
export { caseStatus, openCube } from "../collection/deck-case.css";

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
