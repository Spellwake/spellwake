import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

/** Keep the arrows on the same line as their card in the narrow HUD. */
export const orderedRow = style({
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr) auto",
  alignItems: "center",
  gap: t.space.xs,
  overflowWrap: "anywhere",
});

export const arrow = style({
  selectors: {
    "&&": {
      width: t.size.compactAction,
      paddingInline: 0,
    },
  },
});

export const option = style({
  selectors: {
    "&&": {
      maxWidth: "100%",
      minWidth: 0,
      height: "auto",
      minHeight: t.size.compactAction,
      paddingInline: t.space.sm,
      whiteSpace: "normal",
      overflowWrap: "anywhere",
      justifySelf: "start",
    },
  },
});
