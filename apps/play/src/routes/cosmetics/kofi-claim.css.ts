import { globalStyle, style } from "@vanilla-extract/css";
import {
  controlTokens as t,
  dividerBottomUnlessLast,
} from "@spellwake/ui/tokens";
import { well } from "../../components/utility-dialog.css";

/** Keeps the dialog from jumping as the order is checked, shown and claimed. */
export const order = style({
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: "18px",
  minHeight: "132px",
});
export const items = style([
  well,
  { margin: 0, paddingBlock: "4px", listStyle: "none" },
]);
globalStyle(`${items} > li`, {
  padding: "13px 0",
  color: t.ink.primary,
  font: `500 ${t.type.lg}/1.3 ${t.font.display}`,
  overflowWrap: "anywhere",
});
export const item = dividerBottomUnlessLast;
