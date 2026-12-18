import { Data3DTexture, LinearFilter, RGFormat } from "three";

declare const __SPELLWAKE_PLANAR_LIGHT__: string | null;
const size = 128;

// Share the decoded radiance between the HUD and inspector. Each subject
// owns a texture so closing either view never invalidates the other.
let pending: Promise<Uint8Array | null> | undefined;

async function decode(url: string) {
  const response = await fetch(url);
  if (!response.ok || !response.body) throw new Error("Missing planar radiance");
  const stream = response.body.pipeThrough(new DecompressionStream("gzip"));
  const bytes = new Uint8Array(await new Response(stream).arrayBuffer());
  if (bytes.length !== size ** 3 * 2) throw new Error("Invalid planar radiance dimensions");
  return bytes;
}

export async function planarLight() {
  if (typeof __SPELLWAKE_PLANAR_LIGHT__ === "undefined" || !__SPELLWAKE_PLANAR_LIGHT__) return null;
  pending ??= decode(__SPELLWAKE_PLANAR_LIGHT__).catch((error: unknown) => {
    console.warn("Using procedural planar light", error);
    pending = undefined;
    return null;
  });
  const data = await pending;
  if (!data) return null;
  const texture = new Data3DTexture(data, size, size, size);
  texture.name = "Planar radiance";
  texture.format = RGFormat;
  texture.magFilter = texture.minFilter = LinearFilter;
  texture.needsUpdate = true;
  return texture;
}
