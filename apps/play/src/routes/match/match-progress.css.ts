import { globalStyle, style } from "@vanilla-extract/css";
import { controlTokens as t } from "@spellwake/ui/tokens";
import { glassEdge, navigationGlass } from "../../components/shell/glass.css";
import * as stage from "./decision-stage.css";

export const next = stage.next;
export const other = style({
  selectors: {
    "&&": {
      minWidth: "148px",
      borderRadius: t.radius.pill,
      ...navigationGlass,
      borderColor: glassEdge,
      boxShadow: t.shadow.card,
      color: t.ink.ivory,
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
    gap: "12px",
    pointerEvents: "auto",
  },
]);

globalStyle(`${actions} > button`, {
  height: t.size.control,
  paddingInline: "22px",
  fontSize: t.type.md,
});
