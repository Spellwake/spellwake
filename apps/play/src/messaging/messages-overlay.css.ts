import { globalStyle, style } from "@vanilla-extract/css";
import { splitStageTokens as stage } from "@spellwake/ui/tokens";

/** The rail's width wherever it stands beside the thread. */
export const RAIL_WIDTH = "284px";

/**
 * Messages as a phone drawer. The drawer owns the height, so the keyboard can
 * shorten it and the composer stays in reach. The handle and the safe area take
 * the tone of whichever pane they touch.
 */
export const drawer = style({
  selectors: {
    "&&": {
      borderColor: stage.shellBorder,
      backdropFilter: "none",
      WebkitBackdropFilter: "none",
    },
    '&&[data-presentation="drawer"]': {
      height: "min(86dvh, 800PX)",
      background: `linear-gradient(${stage.showcaseBg} 50%, ${stage.controlsBg} 50%)`,
    },
    '&&[data-presentation="drawer"]:has([data-messages-pane="list"])': {
      background: stage.showcaseBg,
    },
    '&&[data-presentation="drawer"]:has([data-messages-pane="both"])': {
      height: "calc(100dvh - 20PX)",
      maxHeight: "calc(100dvh - 20PX)",
      background: `linear-gradient(90deg, ${stage.showcaseBg} ${RAIL_WIDTH}, ${stage.controlsBg} ${RAIL_WIDTH})`,
    },
  },
});
globalStyle(`${drawer} > [data-dialog-body]`, {
  display: "flex",
  flexDirection: "column",
  padding: 0,
  overflow: "hidden",
});
// Half the 64px pane header below the 15PX handle, less half the 44PX button, so
// the floating close button shares that header's centre line at any density.
globalStyle(`${drawer}[data-chrome="bare"] > header`, {
  insetBlockStart: "calc(32px - 7PX)",
  insetInlineEnd: "8PX",
});
globalStyle(`${drawer}[data-chrome="bare"] > header button:not(:hover)`, {
  background: "transparent",
});
