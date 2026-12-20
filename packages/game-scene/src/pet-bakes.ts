import * as T from "three";
const pending = new Map<string, Promise<ArrayBuffer>>();

// The approved runtime files are gzip streams inside binary assets, independent
// of HTTP content encoding. Coalesce concurrent tile, preview and seat requests.
export function readPetPart(
  base: string,
  pet:
    | "cinder"
    | "rattle"
    | "gilt"
    | "thistle"
    | "hollow"
    | "bracken"
    | "opal"
    | "vesper",
  part: "model" | "shadow" | "tail" | "breath" | "flow",
  bytes: number,
) {
  const revision =
    pet === "bracken"
      ? "?v=d378b5abb9ef"
      : pet === "rattle"
        ? ""
        : "?v=20261214";
  const url =
    base.replace(/\/$/, "") + `/cosmetics/pets/${pet}/${part}.bin${revision}`;
  const existing = pending.get(url);
  if (existing) return existing;
  const loadAttempt = async (triesLeft: number): Promise<ArrayBuffer> => {
    try {
      const response = await fetch(url);
      if (!response.ok || !response.body)
        throw new Error(`Missing ${pet} ${part}`);
      const data = await new Response(
        response.body.pipeThrough(new DecompressionStream("gzip")),
      ).arrayBuffer();
      if (data.byteLength !== bytes) throw new Error(`Invalid ${pet} ${part}`);
      return data;
    } catch (error) {
      if (triesLeft > 0) {
        const delayMs = triesLeft === 3 ? 500 : triesLeft === 2 ? 1200 : 2500;
        await new Promise((resolve) => setTimeout(resolve, delayMs));
        return loadAttempt(triesLeft - 1);
      }
      throw error;
    }
  };
  const request = loadAttempt(3).finally(() => pending.delete(url));
  pending.set(url, request);
  return request;
}

/** Interleaved Blackwell bake with position, normal, color, material/rig and visibility triples. */
export function petGeometry(
  data: ArrayBuffer,
  vertices: number,
  triangles: number,
) {
  const [n, f] = new Uint32Array(data, 0, 2);
  if (
    n !== vertices ||
    f !== triangles * 3 ||
    data.byteLength !== 8 + vertices * 60 + triangles * 12
  )
    throw new Error("Invalid pet geometry");
  const geo = new T.BufferGeometry(),
    buffer = new T.InterleavedBuffer(new Float32Array(data, 8, n * 15), 15);
  for (const [key, offset] of [
    ["position", 0],
    ["normal", 3],
    ["color", 6],
    ["props", 9],
    ["baked", 12],
  ] as const) {
    geo.setAttribute(key, new T.InterleavedBufferAttribute(buffer, 3, offset));
  }
  geo.setIndex(new T.BufferAttribute(new Uint32Array(data, 8 + n * 60, f), 1));
  return geo;
}

export function contactTexture(data: ArrayBuffer, size: number) {
  const contact = new T.DataTexture(
    new Uint8Array(data),
    size,
    size,
    T.RedFormat,
  );
  contact.minFilter = contact.magFilter = T.LinearFilter;
  contact.needsUpdate = true;
  return contact;
}
