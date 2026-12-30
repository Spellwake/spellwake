import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import { CircleUserRound } from "@spellwake/ui/icons";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { designPixels } from "@spellwake/ui";
import type { Portrait as PortraitData } from "./account-sources";
import { useDefaultPortraitArt } from "./default-portrait";
import { coveringCrop, type PortraitCrop } from "./portrait-crop";
import { seal2dUrl } from "./seal-assets";
import { loadWithRetry } from "../routes/route-preload";
import * as s from "./portrait.css";

const LazyPortraitSeal3D = lazy(loadWithRetry(() => import("./PortraitSeal3D")));

/** Card artwork is wider than tall. Used until the image reports its own shape. */
const USUAL_ASPECT = 626 / 457;

/** How artwork is placed so that `crop` sits under a circle the size of its box. */
export function artPlacement(
  crop: PortraitCrop,
  aspect: number,
): CSSProperties {
  const placed = coveringCrop(crop, aspect);
  return {
    [aspect >= 1 ? "height" : "width"]: `${placed.scale * 100}%`,
    transform: `translate(${-placed.x * 100}%, ${-placed.y * 100}%)`,
  };
}

/** Artwork drawn at its crop. It fades in once its shape is known, so it never jumps. */
export function CroppedArt({
  artUrl,
  crop,
  onAspect,
}: PortraitData & {
  /** Reports the artwork's width over height once it has loaded. */
  onAspect?: (aspect: number) => void;
}): ReactElement {
  const imgRef = useRef<HTMLImageElement | null>(null);
  const [loaded, setLoaded] = useState<{ url: string; aspect: number } | null>(
    null,
  );
  useLayoutEffect(() => {
    const img = imgRef.current;
    if (!img || !img.complete || img.naturalWidth === 0 || img.naturalHeight === 0) {
      return;
    }
    const next = img.naturalWidth / img.naturalHeight;
    setLoaded((prev) =>
      prev?.url === artUrl && prev.aspect === next
        ? prev
        : { url: artUrl, aspect: next },
    );
    onAspect?.(next);
  }, [artUrl, onAspect]);
  const aspect = loaded?.url === artUrl ? loaded.aspect : null;
  return (
    <img
      ref={imgRef}
      className={s.art}
      src={artUrl}
      crossOrigin="anonymous"
      alt=""
      draggable={false}
      data-art-ready={aspect !== null}
      style={artPlacement(crop, aspect ?? USUAL_ASPECT)}
      onLoad={(event) => {
        const image = event.currentTarget;
        if (image.naturalWidth === 0 || image.naturalHeight === 0) return;
        const next = image.naturalWidth / image.naturalHeight;
        setLoaded({ url: artUrl, aspect: next });
        onAspect?.(next);
      }}
    />
  );
}

/**
 * A person's circular portrait framed inside their resolved Spellwake portrait seal
 * (default slim pewter ring, competitive rank seal, or unlocked Patreon seal).
 *
 * Uses crisp 512px baked 2D WebPs everywhere by default (0ms load, zero WebGL overhead),
 * and optionally upgrades to interactive 3D WebGL (`interactive3D`) on Hero Profile and
 * Badge Picker surfaces.
 */
export function Portrait({
  portrait,
  sealId = DEFAULT_UNBADGED_SEAL_ID,
  diameter,
  interactive3D = false,
  hoverTilt = null,
  label,
  seed,
}: {
  portrait: PortraitData | null;
  /** Resolved 27-seal identifier (defaults to the slim weathered pewter ring). */
  sealId?: PortraitSealId | undefined;
  /** In design pixels. */
  diameter: number;
  /**
   * Upgrade to 3D WebGL GLB + sparkling gems. `true` enables drag-to-spin + sway;
   * `"preview"` renders the live 3D swaying model without capturing pointer clicks.
   */
  interactive3D?: boolean | "preview" | undefined;
  /** Optional normalized cursor hover vector `(-1..1)` from a parent card for crisp 3D tilt. */
  hoverTilt?: { readonly x: number; readonly y: number } | null | undefined;
  label?: string | undefined;
  /** Stable identifier (`accountId`, `seatId`, or username) for deterministic default art. */
  seed?: string | null | undefined;
}): ReactElement {
  const resolvedSeed = seed?.trim() || null;
  const defaultPortrait = useDefaultPortraitArt(
    !portrait?.artUrl && resolvedSeed !== null,
    resolvedSeed,
  );
  const resolvedPortrait = portrait?.artUrl ? portrait : defaultPortrait;
  const isCompact = diameter < 52;
  const is3D = interactive3D === true || interactive3D === "preview";
  const allowDrag = interactive3D === true;
  const [seal3DReady, setSeal3DReady] = useState(false);
  const [hideFallback2D, setHideFallback2D] = useState(false);
  useEffect(() => {
    if (!is3D) {
      setSeal3DReady(false);
      setHideFallback2D(false);
    }
  }, [is3D]);
  useEffect(() => {
    if (!is3D || !seal3DReady) {
      setHideFallback2D(false);
      return;
    }
    // Keep the 2D portrait visible underneath while PortraitSeal3D finishes its
    // 160ms opacity fade-in so avatars never blink blank on mount/remount.
    const timer = window.setTimeout(() => setHideFallback2D(true), 200);
    return () => window.clearTimeout(timer);
  }, [is3D, seal3DReady]);
  const handleSeal3DReady = useCallback(() => setSeal3DReady(true), []);
  const fallback2D = (
    <>
      <span className={s.clip} data-compact={isCompact || undefined}>
        {resolvedPortrait && resolvedPortrait.artUrl ? (
          <CroppedArt {...resolvedPortrait} />
        ) : (
          <CircleUserRound className={s.blank} strokeWidth={1.1} />
        )}
      </span>
      <img
        className={s.sealFrame}
        data-compact={isCompact || undefined}
        src={seal2dUrl(sealId)}
        alt=""
        aria-hidden="true"
        draggable={false}
      />
    </>
  );

  return (
    <span
      className={s.portrait}
      data-seal={sealId}
      data-mode={is3D ? "3d" : "2d"}
      style={assignInlineVars({ [s.size]: designPixels(diameter) })}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {(!is3D || !hideFallback2D) && fallback2D}
      {is3D && (
        <Suspense fallback={null}>
          <span className={s.stage3D}>
            <LazyPortraitSeal3D
              sealId={sealId}
              portrait={resolvedPortrait}
              size={Math.round(diameter)}
              interactive={allowDrag}
              hoverTilt={hoverTilt}
              onReady={handleSeal3DReady}
              label={label}
            />
          </span>
        </Suspense>
      )}
    </span>
  );
}
