import * as THREE from "three";

type SharedMap = {
  texture: THREE.Texture;
  controller: AbortController;
  ready: Promise<void>;
  users: number;
};

async function decodeMap(url: string, signal: AbortSignal) {
  const response = await fetch(url, { signal });
  if (!response.ok) throw new Error(`Unable to load ${url} (${response.status})`);
  // Decoding an HTMLImageElement can still block inside texSubImage2D.
  // Give the decoder compressed bytes and perform Three's usual Y flip
  // here, since WebGL ignores pixel-store conversions on ImageBitmap.
  return createImageBitmap(await response.blob(), {
    imageOrientation: "flipY",
    premultiplyAlpha: "none",
    colorSpaceConversion: "none",
  });
}

/** All fine-art prints share a registered fabric normal and ORM map.
 * Decode and upload each once per table while the results are still shown. */
export function playmatDataMaps(
  renderer: Pick<THREE.WebGLRenderer, "initTexture">,
  anisotropy: number,
  decode = decodeMap,
) {
  const shared = new Map<string, SharedMap>();
  return (url: string) => {
    let entry = shared.get(url);
    if (!entry) {
      const texture = new THREE.Texture();
      texture.flipY = false;
      texture.anisotropy = Math.min(8, anisotropy);
      const controller = new AbortController();
      const ready = decode(url, controller.signal).then((bitmap) => {
        if (controller.signal.aborted) {
          bitmap.close();
          return;
        }
        texture.image = bitmap;
        texture.addEventListener("dispose", () => bitmap.close());
        texture.needsUpdate = true;
        renderer.initTexture(texture);
      });
      entry = { texture, ready, controller, users: 0 };
      shared.set(url, entry);
    }
    entry.users++;
    let released = false;
    return {
      texture: entry.texture,
      ready: entry.ready,
      release() {
        if (released) return;
        released = true;
        if (--entry.users) return;
        shared.delete(url);
        entry.controller.abort();
        entry.texture.dispose();
      },
    };
  };
}
