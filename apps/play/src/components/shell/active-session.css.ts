import { style } from "@vanilla-extract/css";

const short = "(min-width: 601px) and (max-height: 470px)";

/** Returning to the match leads. The ways out share the row beneath it. */
export const rejoinAction = style({
  flex: "1 1 100%",
  "@media": { [short]: { flex: "2 1 0", order: 1 } },
});
export const leaveAction = style({ flex: "1 1 0" });
