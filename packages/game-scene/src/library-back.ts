import * as THREE from "three";
import {
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "spellwake-renderer-benchmark/card-geometry";

/**
 * Render only the visible reverse of a deck, once per opened library. The fan
 * shares this still across concealed slots. It never receives a card face,
 * card identifier, or a copy of the table framebuffer.
 */
export function renderLibraryBack(
  renderer: THREE.WebGLRenderer,
  table: THREE.Scene,
  back: THREE.Group,
): string | undefined {
  const width = 384;
  const height = Math.round((width * SLEEVE_HEIGHT) / SLEEVE_WIDTH);
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx || renderer.getContext().isContextLost()) return;
  const stage = new THREE.Scene();
  stage.environment = table.environment;
  stage.environmentIntensity = table.environmentIntensity;
  stage.environmentRotation.copy(table.environmentRotation);
  for (const light of table.children) {
    if (!(
      light instanceof THREE.HemisphereLight ||
      light instanceof THREE.DirectionalLight
    ))
      continue;
    const copy = light.clone();
    copy.castShadow = false;
    stage.add(copy);
  }
  stage.add(back);
  const camera = new THREE.OrthographicCamera(
    -SLEEVE_WIDTH / 2,
    SLEEVE_WIDTH / 2,
    SLEEVE_HEIGHT / 2,
    -SLEEVE_HEIGHT / 2,
    0.1,
    8,
  );
  camera.up.set(0, 0, -1);
  camera.position.set(0, 4, 0);
  camera.lookAt(0, 0, 0);

  const target = new THREE.WebGLRenderTarget(width, height, {
    colorSpace: THREE.SRGBColorSpace,
  });
  const previous = renderer.getRenderTarget();
  const clipping = renderer.localClippingEnabled;
  const clearColor = renderer.getClearColor(new THREE.Color());
  const clearAlpha = renderer.getClearAlpha();
  try {
    renderer.localClippingEnabled = false;
    renderer.setClearColor(0, 0);
    renderer.setRenderTarget(target);
    renderer.render(stage, camera);
    const pixels = new Uint8Array(width * height * 4);
    renderer.readRenderTargetPixels(target, 0, 0, width, height, pixels);
    const image = ctx.createImageData(width, height);
    const stride = width * 4;
    for (let y = 0; y < height; y++) {
      const row = (height - 1 - y) * stride;
      image.data.set(pixels.subarray(row, row + stride), y * stride);
    }
    ctx.putImageData(image, 0, 0);
    return canvas.toDataURL();
  } finally {
    renderer.setRenderTarget(previous);
    renderer.setClearColor(clearColor, clearAlpha);
    renderer.localClippingEnabled = clipping;
    target.dispose();
  }
}
