import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { designPixels } from "@spellwake/ui";
import {
  SealedProduct3D,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import {
  StageZoomOverlay,
  computeZoomOrigin,
  type CardZoomOrigin,
} from "../../routes/cards/CardZoomOverlay";
import {
  buildSealedProductSkin,
  SealedProductStill,
} from "../../routes/packs/SealedProductStill";
import { useActiveDiceId } from "../../cosmetics/use-active-playmat";
import { useSetShowcaseArt, useSetSymbol } from "../../routes/packs/pack-assets";
import { InspectorArtStage } from "./InspectorStage";

type SealedProductLine = Parameters<typeof buildSealedProductSkin>[0]["productLine"];

export type SealedPreviewStageProps = {
  setCode: string | null;
  setName: string;
  title: string;
  productLine?: SealedProductLine | null | undefined;
  modelKind?: SealedProductModelKind | undefined;
  artUrl?: string | null | undefined;
  packCount?: number | null | undefined;
  /** Canvas size in CSS pixels. Default 276. */
  size?: number;
  interactive?: boolean;
  /** Allow clicking the sealed preview to lift and zoom it to the center of the viewport. Defaults to `interactive`. */
  zoomable?: boolean;
  /** Portal the zoom overlay to `document.body`. Pass `false` when already inside a top-layer `<dialog>`. Default true. */
  zoomPortal?: boolean;
  /** Wrap inside the canonical InspectorArtStage chamber. Default true. */
  framed?: boolean;
};

/**
 * Canonical 3D sealed product preview stage (the sealed counterpart to
 * CardPreviewStage). Resolves set symbol and showcase artwork automatically
 * and mounts the interactive 3D WebGL2 model with consistent framing.
 */
export function SealedPreviewStage({
  setCode,
  setName,
  title,
  productLine,
  modelKind = "booster_pack",
  artUrl,
  packCount,
  size = 276,
  interactive = true,
  zoomable,
  zoomPortal = true,
  framed = true,
}: SealedPreviewStageProps): ReactElement {
  const hostRef = useRef<HTMLDivElement>(null);
  const productKey = `${setCode ?? ""}|${setName}|${title}|${modelKind}|${productLine ?? ""}|${artUrl ?? ""}|${packCount ?? ""}`;
  const [isZoomed, setIsZoomed] = useState(false);
  const [isLifted, setIsLifted] = useState(false);
  const [readyModelKey, setReadyModelKey] = useState<string | null>(null);
  const [live3DKey, setLive3DKey] = useState<string | null>(null);
  const [zoomSnapshot, setZoomSnapshot] = useState<string | null>(null);
  const [isZoomModelReady, setIsZoomModelReady] = useState(false);
  const wantsLive3D = live3DKey === productKey;
  const isModelReady = readyModelKey === productKey;
  const [zoomOrigin, setZoomOrigin] = useState<CardZoomOrigin | null>(null);
  const symbol = useSetSymbol(setCode, setName);
  const diceId = useActiveDiceId();
  const resolvedCode = symbol.code ?? setCode;
  const needsShowcase = !(modelKind === "booster_pack" && Boolean(artUrl));
  const showcase = useSetShowcaseArt(resolvedCode, needsShowcase);
  const isReady = symbol.isSettled && (!needsShowcase || showcase.isSettled);
  const canZoom = (zoomable ?? interactive) && isReady;
  const handleModelReady = useCallback(() => {
    setReadyModelKey(productKey);
  }, [productKey]);
  const handleZoomModelReady = useCallback(() => {
    setIsZoomModelReady(true);
  }, []);

  useEffect(() => {
    setIsZoomed(false);
    setIsLifted(false);
    setZoomSnapshot(null);
    setIsZoomModelReady(false);
  }, [productKey]);

  const skin = isReady
    ? buildSealedProductSkin({
        setCode: resolvedCode ?? "MTG",
        setName,
        title,
        productLine: productLine ?? "play_booster",
        symbolUrl: symbol.url,
        artUrl: artUrl ?? showcase.artUrl,
        secondaryArtUrl: showcase.secondaryArtUrl,
        commanderCardUrl: showcase.commanderCardUrl,
        dropCardUrls: showcase.dropCardUrls,
        ...(packCount ? { packCount } : {}),
        diceId,
      })
    : null;

  const openZoom = (): void => {
    if (!canZoom || !hostRef.current) return;
    let snapshot: string | null = null;
    const liveCanvas = hostRef.current.querySelector("canvas");
    if (liveCanvas && liveCanvas.width > 0 && liveCanvas.height > 0) {
      try {
        snapshot = liveCanvas.toDataURL();
      } catch {
        snapshot = null;
      }
    }
    setZoomSnapshot(snapshot);
    setIsZoomModelReady(false);
    setZoomOrigin(
      computeZoomOrigin(hostRef.current.getBoundingClientRect(), {
        aspectRatio: 1,
        maxWidth: 540,
      }),
    );
    setIsLifted(true);
    setIsZoomed(true);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (!canZoom) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      openZoom();
    }
  };

  const zoomSize = zoomOrigin?.width ?? 500;
  const model = (
    <>
      <div
        ref={hostRef}
        data-zoomable={canZoom ? "true" : undefined}
        data-lifted={isLifted ? "true" : undefined}
        role={canZoom ? "button" : undefined}
        tabIndex={canZoom ? 0 : undefined}
        aria-label={canZoom ? `Inspect ${title}` : undefined}
        onPointerEnter={(event) => {
          if (interactive && event.pointerType !== "touch") {
            setLive3DKey(productKey);
          }
        }}
        onFocus={() => {
          if (interactive) setLive3DKey(productKey);
        }}
        onClick={canZoom ? openZoom : undefined}
        onKeyDown={canZoom ? handleKeyDown : undefined}
        style={{
          position: "relative",
          width: `min(100%, ${designPixels(size)})`,
          maxHeight: "100%",
          aspectRatio: "1 / 1",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          cursor: canZoom ? "grab" : undefined,
          opacity: isLifted ? 0 : 1,
          pointerEvents: isLifted ? "none" : undefined,
        }}
      >
        {(!wantsLive3D || !isModelReady) && (
          <div
            aria-hidden="true"
            style={{
              position: "absolute",
              inset: 0,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              pointerEvents: "none",
            }}
          >
            <SealedProductStill
              setCode={setCode ?? "MTG"}
              setName={setName}
              title={title}
              productLine={productLine ?? "play_booster"}
              modelKind={modelKind}
              artUrl={artUrl ?? null}
              packCount={packCount ?? null}
              eager
            />
          </div>
        )}
        {skin && wantsLive3D && (
          <SealedProduct3D
            kind={modelKind}
            skin={skin}
            size={size}
            interactive={interactive}
            paused={isLifted}
            onReady={handleModelReady}
          />
        )}
      </div>
      <StageZoomOverlay
        isOpen={isZoomed && skin !== null}
        ariaLabel={title}
        origin={zoomOrigin}
        portal={zoomPortal}
        portalTarget={hostRef.current?.closest("dialog") ?? null}
        onClose={() => setIsZoomed(false)}
        onExitComplete={() => {
          setIsLifted(false);
          setZoomSnapshot(null);
          setIsZoomModelReady(false);
        }}
      >
        {skin && (
          <div
            style={{
              position: "relative",
              width: zoomSize,
              height: zoomSize,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            {/* Keep the clicked frame or cached still visible while the high-res 3D zoom canvas initializes. */}
            <div
              aria-hidden="true"
              style={{
                position: "absolute",
                inset: 0,
                zIndex: 0,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                pointerEvents: "none",
                opacity: isZoomModelReady ? 0 : 1,
                transition: "opacity 120ms ease 160ms",
              }}
            >
              {zoomSnapshot ? (
                <img
                  src={zoomSnapshot}
                  alt=""
                  draggable={false}
                  style={{
                    width: "100%",
                    height: "100%",
                    objectFit: "contain",
                    display: "block",
                  }}
                />
              ) : (
                <SealedProductStill
                  setCode={setCode ?? "MTG"}
                  setName={setName}
                  title={title}
                  productLine={productLine ?? "play_booster"}
                  modelKind={modelKind}
                  artUrl={artUrl ?? null}
                  packCount={packCount ?? null}
                  eager
                />
              )}
            </div>
            <div
              style={{
                position: "relative",
                zIndex: 1,
                width: "100%",
                height: "100%",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <SealedProduct3D
                kind={modelKind}
                skin={skin}
                size={zoomSize}
                interactive
                onReady={handleZoomModelReady}
              />
            </div>
          </div>
        )}
      </StageZoomOverlay>
    </>
  );

  if (!framed) return model;
  return <InspectorArtStage>{model}</InspectorArtStage>;
}
