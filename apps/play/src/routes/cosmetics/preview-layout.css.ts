import { globalStyle, style } from "@vanilla-extract/css";
import { splitPreviewFrame, sleeve3dStage } from "./cosmetics.css";

// A WebGL canvas retains its previous drawing-buffer size during a resize.
// Keep it out of grid minimum sizing and reserve the caption on narrow screens.
export const previewFrame = style([
  splitPreviewFrame,
  {
    "@media": {
      "(max-width: 820px)": { height: "calc(100% - 5rem)" },
    },
  },
]);

globalStyle(`${previewFrame}[data-confirming]`, {
  "@media": {
    "(max-width: 820px)": {
      height: "100%",
      transform: "scale(0.42)",
      transformOrigin: "center top",
    },
  },
});

globalStyle(`${previewFrame} ${sleeve3dStage} > div`, {
  contain: "size",
});
