import type { ReactElement } from "react";
import { PortraitSeal3D as PortraitSeal3DCanvas } from "@spellwake/rank-emblem";
import type { PortraitSealId } from "@spellwake/rank-emblem/spec";
import type { Portrait as PortraitData } from "./account-sources";
import { seal2dUrl, sealGlbBaseUrl } from "./seal-assets";

/**
 * Lazy-loaded interactive 3D WebGL portrait seal using the 27 locked 3D seal GLBs and
 * 5-layer sparkling refractive gemstones. Kept in its own module so Three.js is code-split
 * behind Hero Profile and Framing Picker surfaces only.
 */
export default function PortraitSeal3D({
  sealId,
  portrait,
  size,
  interactive = true,
  hoverTilt = null,
  onReady,
  label,
}: {
  sealId: PortraitSealId;
  portrait: PortraitData | null;
  size: number;
  interactive?: boolean | undefined;
  hoverTilt?: { readonly x: number; readonly y: number } | null | undefined;
  onReady?: (() => void) | undefined;
  label?: string | undefined;
}): ReactElement {
  return (
    <PortraitSeal3DCanvas
      sealId={sealId}
      glbBaseUrl={sealGlbBaseUrl()}
      portraitUrl={portrait?.artUrl ?? null}
      portraitCrop={portrait?.crop ?? null}
      fallbackImageUrl={seal2dUrl(sealId)}
      size={size}
      fitContainer
      interactive={interactive}
      hoverTilt={hoverTilt}
      sway={interactive}
      onReady={onReady}
      ariaLabel={label}
    />
  );
}
