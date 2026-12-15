const SVG_RASTER_MAX = 512;

function isSvgBlob(blob: Blob, url: string): boolean {
  if (blob.type.toLowerCase().includes("svg")) return true;
  return /\.svg(?:[?#]|$)/i.test(url);
}

/**
 * Fetches an image or SVG with CORS (`credentials: "omit"`) and decodes it
 * into an `ImageBitmap` (or `HTMLImageElement` fallback).
 *
 * SVGs are decoded via `<img>` + `decode()` and rasterized to an offscreen
 * canvas *before* revoking the `blob:` URL so Chromium never races revocation
 * against `ctx.drawImage()` and never throws on `createImageBitmap(svgBlob)`.
 */
export async function fetchImageCors(
  url: string | null | undefined,
  signal?: AbortSignal,
): Promise<ImageBitmap | HTMLImageElement | null> {
  if (!url) return null;
  try {
    const res = await fetch(url, {
      mode: "cors",
      credentials: "omit",
      ...(signal ? { signal } : {}),
    });
    if (!res.ok) return null;
    const blob = await res.blob();
    const svg = isSvgBlob(blob, url);
    if (!svg && typeof createImageBitmap === "function") {
      try {
        return await createImageBitmap(blob);
      } catch {
        // Fall through to <img> decoding.
      }
    }
    const objectUrl = URL.createObjectURL(blob);
    try {
      const img = await new Promise<HTMLImageElement | null>((resolve) => {
        const el = new Image();
        el.onload = () => resolve(el);
        el.onerror = () => resolve(null);
        el.src = objectUrl;
      });
      if (!img) return null;
      if (typeof img.decode === "function") {
        await img.decode().catch(() => undefined);
      }
      const nw = img.naturalWidth || img.width;
      const nh = img.naturalHeight || img.height;
      if (
        svg &&
        nw > 0 &&
        nh > 0 &&
        typeof document !== "undefined" &&
        typeof createImageBitmap === "function"
      ) {
        const scale = SVG_RASTER_MAX / Math.max(nw, nh);
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.round(nw * scale));
        canvas.height = Math.max(1, Math.round(nh * scale));
        const ctx = canvas.getContext("2d");
        if (ctx) {
          ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
          try {
            return await createImageBitmap(canvas);
          } catch {
            // Fall back to the decoded <img> element.
          }
        }
      }
      return img;
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  } catch {
    return null;
  }
}
