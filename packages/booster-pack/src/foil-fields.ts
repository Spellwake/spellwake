import * as THREE from "three";
import type { FoilFinishId } from "./foil-card-stage";

type Field = Exclude<FoilFinishId, "nonfoil"> | "spectrum" | "mana";

export async function loadFoilField(key: Field, url?: string): Promise<THREE.DataTexture> {
  const base = (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";
  const response = await fetch(url ?? `${base}cosmetics/foils/${key}.bin`, {
    signal: AbortSignal.timeout(15000),
  });
  if (!response.ok || !response.body) throw new Error("Foil map unavailable");
  const stream = response.body.pipeThrough(new DecompressionStream("gzip"));
  const raw = new Uint8Array(await new Response(stream).arrayBuffer());
  // The field and spectrum are packed RGB8, the repeating stamp is RGBA8.
  // All three are bottom-up linear data, with no sRGB decoding or Y flip.
  const [width, height] =
    key === "mana"
      ? [1024, 1024]
      : key === "spectrum"
        ? [512, 96]
        : [768, 1072];
  const count = width * height;
  if (raw.length !== count * (key === "mana" ? 4 : 3)) {
    throw new Error("Invalid foil map dimensions");
  }
  let pixels = raw;
  if (key !== "mana") {
    pixels = new Uint8Array(count * 4);
    for (let i = 0; i < count; i++) {
      pixels[i * 4] = raw[i * 3]!;
      pixels[i * 4 + 1] = raw[i * 3 + 1]!;
      pixels[i * 4 + 2] = raw[i * 3 + 2]!;
      pixels[i * 4 + 3] = 255;
    }
  }
  const texture = new THREE.DataTexture(
    pixels,
    width,
    height,
    THREE.RGBAFormat,
  );
  if (key === "mana") texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

type Entry = { users: number; pending: Promise<THREE.Texture> };

// Stills and interactive cards share one renderer. Keep a few warm textures,
// but never evict a field while another card is waiting for it or drawing it.
export function createFoilCache(
  load: (key: Field) => Promise<THREE.Texture> = loadFoilField,
) {
  const cache = new Map<Field, Entry>();

  function retain(key: Field) {
    let entry = cache.get(key);
    if (!entry) {
      const pending = load(key).catch((error) => {
        if (cache.get(key)?.pending === pending) cache.delete(key);
        throw error;
      });
      entry = { users: 0, pending };
    }
    entry.users++;
    cache.delete(key);
    cache.set(key, entry);
    return entry;
  }

  return async (finish: Exclude<FoilFinishId, "nonfoil">, mana: boolean) => {
    const field = retain(finish);
    const spectrum = retain("spectrum");
    const stamp = mana ? retain("mana") : null;
    const release = () => {
      field.users--;
      spectrum.users--;
      if (stamp) stamp.users--;
      for (const [key, entry] of cache) {
        if (cache.size <= 5) break;
        if (entry.users > 0) continue;
        cache.delete(key);
        void entry.pending.then(
          (texture) => texture.dispose(),
          () => {},
        );
      }
    };
    try {
      const [plate, lut, tile] = await Promise.all([
        field.pending,
        spectrum.pending,
        stamp?.pending,
      ]);
      return { plate, lut, tile, release };
    } catch (error) {
      release();
      throw error;
    }
  };
}

export const acquireFoil = createFoilCache();
