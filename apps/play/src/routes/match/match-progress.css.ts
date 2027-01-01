import { globalStyle, style } from "@vanilla-extract/css";

const narrow = "(max-width: 600px)";
const short = "(min-width: 601px) and (max-height: 470px)";

/** One row of equal actions, the way forward last. */
export const actions = style({
  display: "flex",
  flexWrap: "wrap",
  gap: "10px",
  pointerEvents: "auto",
  "@media": { [short]: { flexDirection: "column", flexWrap: "nowrap" } },
});
globalStyle(`${actions} > button`, {
  flex: "1 1 0",
  minWidth: "max-content",
  "@media": { [short]: { flex: "none", width: "100%" } },
});
// Three actions don't fit across a phone, so the last takes a row of its own.
globalStyle(`${actions} > button:nth-child(3)`, {
  "@media": { [narrow]: { flexBasis: "100%" } },
});
