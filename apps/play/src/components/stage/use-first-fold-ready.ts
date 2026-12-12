import { useEffect, useMemo, useState } from "react";

const MAX_DECODED_URLS = 400;
const decodedUrls = new Set<string>();

export function isImageUrlDecoded(url: string | null | undefined): boolean {
  return Boolean(url && decodedUrls.has(url));
}

export function rememberImageUrlDecoded(url: string | null | undefined): void {
  if (!url || decodedUrls.has(url)) return;
  if (decodedUrls.size >= MAX_DECODED_URLS) {
    const oldest = decodedUrls.values().next().value;
    if (oldest) decodedUrls.delete(oldest);
  }
  decodedUrls.add(url);
}

/**
 * Pre-decodes the first visible fold of card/item `<img>` URLs in parallel so
 * pages can transition cleanly from a single `SplitStageSkeleton` directly into
 * a populated first screen instead of showing empty dark boxes first.
 *
 * Latches `true` once revealed so subsequent filtering/sorting never flashes a
 * skeleton, and returns `true` synchronously when all fold URLs are already
 * decoded in memory.
 */
export function useImageFoldReady(
  urls: readonly (string | null | undefined)[],
  enabled: boolean,
  options?: { limit?: number; timeoutMs?: number },
): boolean {
  const limit = options?.limit ?? 8;
  const timeoutMs = options?.timeoutMs ?? 750;

  const foldUrls = useMemo(() => {
    const unique: string[] = [];
    for (const url of urls) {
      if (!url) continue;
      if (!unique.includes(url)) unique.push(url);
      if (unique.length >= limit) break;
    }
    return unique;
  }, [urls, limit]);

  const foldKey = foldUrls.join("\u001f");
  const allKnownNow =
    enabled &&
    (foldUrls.length === 0 || foldUrls.every((url) => decodedUrls.has(url)));

  const [revealed, setRevealed] = useState(allKnownNow);

  useEffect(() => {
    if (revealed || !enabled) return;
    if (foldUrls.length === 0 || foldUrls.every((url) => decodedUrls.has(url))) {
      setRevealed(true);
      return;
    }
    let alive = true;
    let remaining = 0;
    const finish = () => {
      if (alive) setRevealed(true);
    };
    const timer = window.setTimeout(finish, timeoutMs);
    const onOneDone = (url: string, ok: boolean) => {
      if (ok) rememberImageUrlDecoded(url);
      remaining -= 1;
      if (remaining <= 0) {
        window.clearTimeout(timer);
        finish();
      }
    };

    const pending = foldUrls.filter((url) => !decodedUrls.has(url));
    remaining = pending.length;
    if (remaining === 0) {
      window.clearTimeout(timer);
      finish();
      return () => {
        alive = false;
      };
    }

    for (const url of pending) {
      const img = new Image();
      img.decoding = "async";
      if (!url.startsWith("blob:") && !url.startsWith("data:")) {
        img.crossOrigin = "anonymous";
      }
      img.onload = () => {
        if (typeof img.decode === "function") {
          void img.decode().then(
            () => onOneDone(url, true),
            () => onOneDone(url, true),
          );
        } else {
          onOneDone(url, true);
        }
      };
      img.onerror = () => onOneDone(url, false);
      img.src = url;
      if (img.complete && img.naturalWidth > 0) {
        img.onload = null;
        img.onerror = null;
        onOneDone(url, true);
      }
    }

    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [enabled, foldKey, revealed, timeoutMs]);

  return revealed || allKnownNow;
}

/**
 * Latches `true` once the first visible fold of async tiles (e.g. 3D sealed
 * product stills) signals ready or a short safety timeout elapses, preventing
 * a double-loading transition while keeping the actual tiles mounted behind
 * the single `SplitStageSkeleton` so they hydrate in parallel.
 */
export function useSignalFoldReady(
  targetCount: number,
  readyCount: number,
  enabled: boolean,
  timeoutMs = 1600,
): boolean {
  const isCompleteNow =
    enabled && (targetCount === 0 || readyCount >= targetCount);
  const [revealed, setRevealed] = useState(isCompleteNow);

  useEffect(() => {
    if (revealed || !enabled) return;
    if (targetCount === 0 || readyCount >= targetCount) {
      setRevealed(true);
      return;
    }
    const timer = window.setTimeout(() => {
      setRevealed(true);
    }, timeoutMs);
    return () => window.clearTimeout(timer);
  }, [enabled, readyCount, revealed, targetCount, timeoutMs]);

  return revealed || isCompleteNow;
}
