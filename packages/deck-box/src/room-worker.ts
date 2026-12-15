import * as THREE from "three";
import { bakeRoom, type RoomLight } from "./room-lighting";

// Three's environment filter links synchronously. Run it once, at full precision,
// and close the baking context before the shared studio displays any boxes.
const renderer = new THREE.WebGLRenderer({ canvas: new OffscreenCanvas(1, 1) });
try {
  const target = bakeRoom(renderer);
  const { width, height } = target;
  const { mapping } = target.texture;
  const pixels = new Uint16Array(width * height * 4);
  renderer.readRenderTargetPixels(target, 0, 0, width, height, pixels);
  target.dispose();
  if (renderer.getContext().getError() !== renderer.getContext().NO_ERROR) {
    throw new Error("Cannot read the deck lighting map.");
  }
  self.postMessage({ width, height, mapping, pixels } satisfies RoomLight, { transfer: [pixels.buffer] });
} finally {
  renderer.dispose();
  renderer.forceContextLoss();
}
