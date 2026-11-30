import type { ReactElement } from "react";
import { MeshyPortraitSeal3D } from "@spellwake/rank-emblem";
import type { PortraitSealId } from "@spellwake/rank-emblem/spec";
import type { Portrait as PortraitData } from "./account-sources";
import { seal2dUrl, sealGlbBaseUrl } from "./seal-assets";

/**
 * Lazy-loaded interactive 3D WebGL portrait seal using the 27 locked Meshy GLBs and
 * 5-layer sparkling refractive gemstones. Kept in its own module so Three.js is code-split
 * behind Hero Profile and Badge Picker surfaces only.
 */
export default function PortraitSeal3D({
  sealId,
  portrait,
  size,
  label,
}: {
  sealId: PortraitSealId;
  portrait: PortraitData | null;
  size: number;
  label?: string | undefined;
}): ReactElement {
  return (
    <MeshyPortraitSeal3D
      sealId={sealId}
      glbBaseUrl={sealGlbBaseUrl()}
      portraitUrl={portrait?.artUrl ?? null}
      portraitCrop={portrait?.crop ?? null}
      fallbackImageUrl={seal2dUrl(sealId)}
      size={size}
      interactive
      sway
      ariaLabel={label}
    />
  );
}
