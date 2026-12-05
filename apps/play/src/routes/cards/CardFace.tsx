import {
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { ImageOff } from "@spellwake/ui/icons";
import { CardsIcon } from "@spellwake/ui";
import {
  FOIL_FINISH_SPECS,
  parseCardTreatment,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import * as s from "./cards.css";

const FoilCardCanvas = lazy(() =>
  import("./FoilCardCanvas").then((mod) => ({ default: mod.FoilCardCanvas })),
);

/** Total tries at loading one face, the first included. */
const ART_ATTEMPTS = 3;

export type ArtState = "none" | "loading" | "loaded" | "failed";

/**
 * A card face at printed proportions. A face that fails to load is tried
 * again, three tries in all. Where there is no artwork, or it never loads, a
 * quiet card-sized frame keeps the card's name. Artwork is never invented.
 */
export function CardFace({
  url,
  name,
  finish,
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
  interactiveFoil = false,
  hideFinishTag = false,
  reportStatus = false,
  onStateChange,
  loading = "lazy",
}: {
  url: string | null;
  name: string;
  /** Optional card finish label covering all 18 WebGL2 foil treatments. */
  finish?: string | null | undefined;
  /** Optional Scryfall/MTGJSON promoTypes (neonink*, stepandcompleat, manafoil, serialized, etc.). */
  promoTypes?: readonly string[] | null | undefined;
  /** Optional explicit Neon Ink color override. */
  neonColor?: NeonInkColor | undefined;
  /** Optional explicit Pattern Foil lattice kind override. */
  patternKind?: PatternFoilKind | undefined;
  /** Optional serialized plaque stamp (e.g. "042 / 500"). */
  serialNumber?: string | null | undefined;
  /** Optional card border color ("black", "white", "silver", "gold", "borderless"). */
  borderColor?: CardBorderColor | null | undefined;
  /** Square-corner geometry for Collector's Edition (CED/CEI). */
  squareCorners?: boolean | undefined;
  /** Mounts the real interactive 3D WebGL2 foil shader (used in CardInspector & Live Opener). */
  interactiveFoil?: boolean;
  /** Suppresses the small corner finish tag when the host renders its own stage badge. */
  hideFinishTag?: boolean;
  /** Says "Loading artwork…" over the frame while the face loads, as the inspector does. */
  reportStatus?: boolean;
  onStateChange?: (state: ArtState) => void;
  loading?: "lazy" | "eager";
}): ReactElement {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<ArtState>(url ? "loading" : "none");
  const [stageReady, setStageReady] = useState(false);
  const retryTimerRef = useRef<number | null>(null);
  const treatment = parseCardTreatment(finish, promoTypes, serialNumber);
  const foilId = treatment.finish;
  const resolvedNeon = neonColor ?? treatment.neonColor;
  const resolvedPattern = patternKind ?? treatment.patternKind;
  const isFoil = foilId !== "nonfoil";
  const resolvedSerial = treatment.serialNumber ?? serialNumber ?? null;
  // Mount the interactive 3D WebGL2 stage for ALL cards when interactiveFoil is enabled
  // (foil finishes AND nonfoil cardstock/holo-stamp).
  const wantsInteractiveStage = interactiveFoil;

  const prevUrlRef = useRef<string | null>(url);
  useEffect(() => {
    if (retryTimerRef.current !== null) {
      window.clearTimeout(retryTimerRef.current);
      retryTimerRef.current = null;
    }
    const urlChanged = prevUrlRef.current !== url;
    prevUrlRef.current = url;
    if (urlChanged) {
      setAttempt(0);
      setState(url ? "loading" : "none");
      setStageReady(false);
    }
    return () => {
      if (retryTimerRef.current !== null) {
        window.clearTimeout(retryTimerRef.current);
        retryTimerRef.current = null;
      }
    };
  }, [url]);
  useEffect(() => {
    onStateChange?.(state);
  }, [state, onStateChange]);
  const isLocalBlobOrData =
    url !== null && (url.startsWith("blob:") || url.startsWith("data:"));
  const source =
    url && attempt > 0 && !isLocalBlobOrData
      ? `${url}${url.includes("?") ? "&" : "?"}try=${attempt}`
      : url;
  return (
    <span
      className={s.face}
      data-card-face=""
      data-foil={foilId}
      data-border={borderColor ?? undefined}
      data-square-corners={squareCorners ? "true" : undefined}
      data-interactive-stage={
        stageReady && wantsInteractiveStage ? "true" : undefined
      }
    >
      {source && state !== "failed" && (
        <img
          key={source}
          className={s.faceImage}
          style={stageReady && wantsInteractiveStage ? { opacity: 0 } : undefined}
          src={source}
          alt={name}
          crossOrigin={isLocalBlobOrData ? undefined : "anonymous"}
          loading={loading}
          decoding="async"
          draggable={false}
          onLoad={() => setState("loaded")}
          onError={() => {
            if (attempt + 1 < ART_ATTEMPTS) {
              if (retryTimerRef.current !== null) {
                window.clearTimeout(retryTimerRef.current);
              }
              retryTimerRef.current = window.setTimeout(() => {
                retryTimerRef.current = null;
                setAttempt((n) => n + 1);
              }, 400);
            } else {
              setState("failed");
            }
          }}
        />
      )}
      {source && isFoil && state === "loaded" && !wantsInteractiveStage && (
        <span className={s.foilOverlay} data-foil={foilId} aria-hidden="true" />
      )}
      {source && state === "loaded" && wantsInteractiveStage && (
        <>
          {isFoil && !stageReady && (
            <span
              className={s.foilOverlay}
              data-foil={foilId}
              aria-hidden="true"
            />
          )}
          <Suspense fallback={null}>
            <FoilCardCanvas
              url={source}
              finish={foilId}
              {...(resolvedNeon ? { neonColor: resolvedNeon } : {})}
              {...(resolvedPattern ? { patternKind: resolvedPattern } : {})}
              {...(resolvedSerial ? { serialNumber: resolvedSerial } : {})}
              {...(borderColor ? { borderColor } : {})}
              {...(squareCorners ? { squareCorners } : {})}
              onReady={() => setStageReady(true)}
            />
          </Suspense>
        </>
      )}
      {source &&
        isFoil &&
        state === "loaded" &&
        !wantsInteractiveStage &&
        !hideFinishTag && (
          <span className={s.foilTag} aria-hidden="true">
            {FOIL_FINISH_SPECS[foilId].shortLabel}
          </span>
        )}
      {source &&
        resolvedSerial &&
        state === "loaded" &&
        !wantsInteractiveStage && (
          <span className={s.serialBadge} aria-hidden="true">
            {resolvedSerial}
          </span>
        )}
      {(state === "none" || state === "failed") && (
        <span className={s.placeholder} role="img" aria-label={name}>
          {state === "failed" ? (
            <ImageOff className={s.placeholderIcon} aria-hidden="true" />
          ) : (
            <CardsIcon className={s.placeholderIcon} aria-hidden="true" />
          )}
          <span className={s.placeholderName}>{name}</span>
        </span>
      )}
      {reportStatus && state === "loading" && (
        <span className={s.artStatus} role="status">
          <span className={s.smallSpinner} aria-hidden="true" />
          Loading artwork…
        </span>
      )}
    </span>
  );
}
