import { globalStyle, style } from "@vanilla-extract/css";
import { touch } from "../../components/shell/glass.css";
import * as entry from "./entry.css";

export const entryLinks = style({
  display: "grid",
  justifyItems: "center",
});

// Leave the fixed artwork credit its own strip, even as the legal copy scrolls.
globalStyle(entry.scene, {
  "@media": {
    [touch]: {
      marginBottom: "calc(26PX + env(safe-area-inset-bottom, 0px))",
      paddingBottom: "12PX",
      overscrollBehavior: "contain",
      // Content fades into that strip instead of ending on a hard edge.
      maskImage: "linear-gradient(#000 calc(100% - 14PX), transparent)",
      WebkitMaskImage: "linear-gradient(#000 calc(100% - 14PX), transparent)",
    },
  },
});
