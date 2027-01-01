import { globalStyle } from "@vanilla-extract/css";
import { splitPreviewFrame, sleeve3dStage } from "./cosmetics.css";

export const previewFrame = splitPreviewFrame;

// A WebGL canvas retains its previous drawing-buffer size during a resize.
// Keep it out of grid minimum sizing.
globalStyle(`${previewFrame} ${sleeve3dStage} > div`, {
  contain: "size",
});
