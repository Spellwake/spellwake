import { style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";

export const activeMatchBody = style({
  margin: 0,
  fontFamily: t.font.face,
  fontSize: t.type.md,
  lineHeight: 1.5,
  color: t.ink.secondary,
});
