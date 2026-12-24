import { useEffect, useMemo, useRef, useState } from "react";
import {
  inlineStaticAssetUrl,
  renderCardFrameToPreviewBlob,
} from "@spellwake/card-renderer";
import {
  buildFrameInput,
  type CompositedTriggerCardSpec,
} from "./CompositedTriggerCard";

export type StackAbilitySpecEntry = {
  readonly handle: string;
  readonly cacheKey: string;
  readonly spec: CompositedTriggerCardSpec;
};

/**
 * Rasterizes triggered/activated ability and text-only stack cards using
 * Spellwake's composited 1062x1482 MTG frame renderer into object URLs
 * consumed directly by the 3D WebGL stack actors in `live-match-scene.ts`.
 *
 * Uses mounted + active-key tracking so adding another trigger mid-render never
 * cancels an in-flight rasterization for a still-visible stack entry, and
 * revokes unused blob URLs deterministically when abilities leave the stack or
 * on unmount so prolonged matches never leak memory.
 */
export function useStackAbilityFaces(
  entries: readonly StackAbilitySpecEntry[],
): ReadonlyMap<string, string> {
  const urlsRef = useRef(new Map<string, string>());
  const pendingRef = useRef(new Set<string>());
  const neededKeysRef = useRef(new Set<string>());
  const mountedRef = useRef(true);
  const [version, setVersion] = useState(0);

  const signature = entries.map((entry) => entry.cacheKey).join("\n");

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      neededKeysRef.current.clear();
      for (const url of urlsRef.current.values()) {
        URL.revokeObjectURL(url);
      }
      urlsRef.current.clear();
      pendingRef.current.clear();
    };
  }, []);

  useEffect(() => {
    const needed = new Set(entries.map((entry) => entry.cacheKey));
    neededKeysRef.current = needed;

    // Revoke blob URLs for abilities that left the stack.
    let revokedAny = false;
    for (const [key, url] of urlsRef.current) {
      if (needed.has(key)) continue;
      URL.revokeObjectURL(url);
      urlsRef.current.delete(key);
      revokedAny = true;
    }
    if (revokedAny) setVersion((v) => v + 1);

    for (const entry of entries) {
      if (
        urlsRef.current.has(entry.cacheKey) ||
        pendingRef.current.has(entry.cacheKey)
      ) {
        continue;
      }
      pendingRef.current.add(entry.cacheKey);
      const idPrefix = `swst-${Math.abs(hashString(entry.cacheKey)).toString(36)}`;
      const input = buildFrameInput(entry.spec, idPrefix);
      void Promise.all([
        inlineStaticAssetUrl(input.face.artUrl),
        inlineStaticAssetUrl(input.setSymbolUrl),
      ])
        .then(([artUrl, setSymbolUrl]) =>
          renderCardFrameToPreviewBlob(
            {
              ...input,
              face: { ...input.face, artUrl },
              setSymbolUrl,
            },
            { width: 520 },
          ),
        )
        .then((blob) => {
          pendingRef.current.delete(entry.cacheKey);
          if (!mountedRef.current || !neededKeysRef.current.has(entry.cacheKey)) {
            return;
          }
          const url = URL.createObjectURL(blob);
          const prior = urlsRef.current.get(entry.cacheKey);
          if (prior) URL.revokeObjectURL(prior);
          urlsRef.current.set(entry.cacheKey, url);
          setVersion((v) => v + 1);
        })
        .catch(() => {
          pendingRef.current.delete(entry.cacheKey);
        });
    }
    // `signature` captures every active entry key and spec identity.
  }, [signature]);

  return useMemo(() => {
    void version;
    return new Map(urlsRef.current);
  }, [version]);
}

function hashString(text: string): number {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash | 0;
}
