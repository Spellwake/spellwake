import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import * as stage from "./decision-stage.css";

export const next = stage.next;
export const other = style({
  selectors: {
    "&&": {
      width: "min(42vw, max(144PX,28dvh))",
      borderRadius: t.radius.pill,
      borderColor: t.glass.border,
      color: t.ink.ivory,
      background: t.glass.control,
    },
    "&&:enabled:hover": { background: t.glass.elevated },
  },
});

export const actions = style([
  stage.actions,
  {
    height: "auto",
    maxWidth: "96vw",
    flexWrap: "wrap",
    rowGap: "1.25dvh",
    pointerEvents: "auto",
    "@media": { "(max-width: 660px)": { columnGap: "2vw" } },
  },
]);

globalStyle(`${actions} > button`, {
  height: "max(44PX, 7dvh)",
  paddingInline: t.space.md,
  fontSize: `clamp(${t.type.lg},2.7dvh,${t.type.hero})`,
  "@media": { "(max-width: 660px)": { fontSize: t.type.lg } },
});
