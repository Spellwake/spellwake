import { useEffect, useState } from "react";
import { paintCosmeticSleeve2D, type CosmeticSleeve3DSpec } from "@spellwake/game-scene";
import { MAGIC_CARD_BACK_URL } from "./card-backs";

const painted = new Map<string, string>();

/** Share a single rendered reverse across every hidden slot without ever showing the previous choice. */
export function usePaintedSleeveDataUrl(
  spec: CosmeticSleeve3DSpec | null,
  enabled: boolean,
  width = 256,
  albedoOnly = false,
): string | undefined {
  const key = enabled && spec ? `${spec.id}:${width}:${albedoOnly}` : null;
  const [ready, setReady] = useState<{ key: string; url: string } | null>(null);

  useEffect(() => {
    if (!key || !spec || typeof document === "undefined") return;
    const cached = painted.get(key);
    if (cached) {
      setReady({ key, url: cached });
      return;
    }
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = Math.round(width * 1.4);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    return paintCosmeticSleeve2D(ctx, width, canvas.height, spec, {
      magicBackUrl: MAGIC_CARD_BACK_URL,
      drawBorder: false,
      albedoOnly,
      onReady: () => {
        const url = canvas.toDataURL("image/png");
        painted.set(key, url);
        setReady({ key, url });
      },
    });
  }, [key, spec, width, albedoOnly]);
  return ready?.key === key ? ready.url : undefined;
}
