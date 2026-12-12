import {
  createContext,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import { motion } from "motion/react";
import {
  CardsBlank,
  Check,
  DiceD20,
  NotdogRectangle,
  NotdogRectangleVertical,
  PawPrint,
  Playmat,
  RectangleVertical,
  Shuffle,
  type IconComponent,
} from "@spellwake/ui/icons";
import {
  CardsIcon,
  LoadingShape,
  LoadingState,
  SplitStageBackdrop,
} from "@spellwake/ui";
import {
  petForId,
  type PetSpec,
  createCosmeticDiceTileSubject,
  paintCosmeticSleeve2D,
  renderCosmeticSleeveTile3D,
  resolveDice3DSpec,
} from "@spellwake/game-scene";
import { Model3D } from "@spellwake/stage-3d";
import {
  paintPlaymatCanvas,
  resolvePlaymat,
} from "spellwake-renderer-benchmark/playmats";
import type { PlaymatEffectId } from "spellwake-renderer-benchmark/playmat-effects";
import {
  renderCosmeticEffectTile3D,
  renderCosmeticPlaymatTile3D,
} from "spellwake-renderer-benchmark/cosmetic-effect-3d";
import type { WearTierId } from "spellwake-renderer-benchmark/wear-effects";
import {
  cardBackUrl,
  MAGIC_CARD_BACK_URL,
  resolveSleeveFinish,
} from "../../cosmetics/card-backs";
import {
  KIND_LABEL,
  displayCosmeticName,
  type CosmeticItem,
  type CosmeticKind,
} from "../../cosmetics/cosmetic-sources";
import { usePlaymatEffectSeeds } from "../../cosmetics/playmat-effects";
import { resolveSleeve3DSpec } from "../../cosmetics/sleeve-catalog";
import { useActivePlaymat } from "../../cosmetics/use-active-playmat";
import {
  resolveCardBack3DStyle,
  useCardBackUrl,
  useEquippedCardBackStyle,
  useEquippedSleeveSpec,
} from "../../cosmetics/use-card-back-url";
import { useWearSeeds, type WearTarget } from "../../cosmetics/wear-effects";
import { BrowseTile } from "../../components/stage";
import { CosmeticDice3D } from "./CosmeticDice3D";
import { CosmeticEffect3D } from "./CosmeticEffect3D";
import { CosmeticSleeve3D } from "./CosmeticSleeve3D";
import * as s from "./cosmetics.css";
import * as pets from "./pets.css";

const KIND_ICON: Readonly<Record<CosmeticKind, IconComponent>> = {
  sleeve: CardsBlank,
  back: RectangleVertical,
  dice: DiceD20,
  playmat: Playmat,
  card_effect: CardsIcon,
  sleeve_effect: NotdogRectangleVertical,
  playmat_effect: NotdogRectangle,
  pet: PawPrint,
};
/** Pip positions for the five face, which the approved dice show. */
const FIVE: readonly (readonly [number, number])[] = [
  [28, 28],
  [72, 28],
  [50, 50],
  [28, 72],
  [72, 72],
];

const WEAR_TILE_CACHE = new Map<string, string>();
const SLEEVE_WEAR_BACK_CACHE = new Map<string, string>();
const FALLBACK_SLEEVE_COLOR_HEX = 0x16181e;

/**
 * Latch true once a tile canvas approaches the viewport (140px margin) so
 * off-screen cosmetic tiles do not queue GPU 3D renders on dialog open.
 */
function useTileNearViewport(
  ref: RefObject<HTMLElement | null>,
  disabled: boolean,
): boolean {
  const [near, setNear] = useState(
    () => disabled || typeof IntersectionObserver === "undefined",
  );

  useEffect(() => {
    if (disabled || near) return;
    const el = ref.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setNear(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNear(true);
          observer.disconnect();
        }
      },
      { rootMargin: "140px 0px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, disabled, near]);

  return disabled || near;
}

function usePaintedSleeveDataUrl(
  spec: ReturnType<typeof resolveSleeve3DSpec>,
  magicBackUrl: string,
  enabled: boolean,
): string | undefined {
  const key = enabled && spec ? `${spec.id}:${magicBackUrl}` : null;
  const [url, setUrl] = useState<string | undefined>(() =>
    key ? SLEEVE_WEAR_BACK_CACHE.get(key) : undefined,
  );

  useEffect(() => {
    if (!key || !spec) {
      setUrl(undefined);
      return;
    }
    const cached = SLEEVE_WEAR_BACK_CACHE.get(key);
    if (cached) {
      setUrl(cached);
      return;
    }
    if (typeof document === "undefined") return;
    let cancelled = false;
    const canvas = document.createElement("canvas");
    canvas.width = 256;
    canvas.height = 358;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const publish = (): void => {
      if (cancelled) return;
      try {
        const dataUrl = canvas.toDataURL("image/png");
        SLEEVE_WEAR_BACK_CACHE.set(key, dataUrl);
        setUrl(dataUrl);
      } catch {
        // Ignore tainted canvas in non-CORS test environments.
      }
    };
    const cancel = paintCosmeticSleeve2D(ctx, 256, 358, spec, {
      magicBackUrl,
      drawBorder: false,
      onReady: publish,
    });
    return () => {
      cancelled = true;
      cancel();
    };
  }, [key, spec, magicBackUrl]);

  return url;
}

/**
 * Optional deck/cube appearance context for effect & sleeve previews:
 * - `cardFaceUrl`: deck/cube showcase card front face (falls back to Lightning Bolt)
 * - `backId`: deck/cube selected card back (falls back to account default -> Magic back)
 * - `sleeveId`: deck/cube selected sleeve (falls back to account default -> Obsidian)
 * - `playmatId`: deck/cube selected playmat (falls back to account default -> Gilded Sunburst)
 */
export type CosmeticPreviewContextValue = {
  cardFaceUrl?: string | null;
  backId?: string | null;
  sleeveId?: string | null;
  playmatId?: string | null;
};

const CosmeticPreviewContext = createContext<CosmeticPreviewContextValue>({});

export function CosmeticPreviewProvider({
  value,
  children,
}: {
  value: CosmeticPreviewContextValue;
  children: ReactNode;
}): ReactElement {
  return (
    <CosmeticPreviewContext.Provider value={value}>
      {children}
    </CosmeticPreviewContext.Provider>
  );
}

function WearLookCanvas({
  target,
  tier,
  size,
}: {
  target: WearTarget;
  tier: WearTierId;
  size: "tile" | "preview";
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(canvasRef, size === "preview");
  const previewCtx = useContext(CosmeticPreviewContext);
  const { seedFor } = useWearSeeds();
  const equippedBackUrl = useCardBackUrl();
  const equippedSleeve = useEquippedSleeveSpec();
  const seed = seedFor(target, tier);
  const activeSleeve =
    (previewCtx.sleeveId ? resolveSleeve3DSpec(previewCtx.sleeveId) : null) ??
    equippedSleeve;
  const sleeveColorHex =
    activeSleeve?.solidHex ??
    (activeSleeve?.finishKind?.startsWith("charcoal")
      ? FALLBACK_SLEEVE_COLOR_HEX
      : activeSleeve
        ? 0x172540
        : FALLBACK_SLEEVE_COLOR_HEX);
  const magicBackUrl =
    (previewCtx.backId ? cardBackUrl(previewCtx.backId) : null) ||
    equippedBackUrl ||
    MAGIC_CARD_BACK_URL;
  const sleeveFinish = resolveSleeveFinish(activeSleeve?.id);
  const sleeveBackUrl = usePaintedSleeveDataUrl(
    activeSleeve,
    magicBackUrl,
    target === "sleeve" && (size === "preview" || nearViewport),
  );
  const cardFaceUrl = previewCtx.cardFaceUrl || DEFAULT_PREVIEW_CARD_FACE_URL;
  const width = 200;
  const height = 280;
  const cacheKey = `${target}:${tier}:${seed}:${cardFaceUrl}:${magicBackUrl}:${target === "sleeve" ? `${activeSleeve?.id ?? sleeveColorHex}:${sleeveFinish}:${sleeveBackUrl ? "1" : "0"}` : ""}`;

  useEffect(() => {
    if (size === "preview") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;

    let cancelled = false;
    const paintDataUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = url;
    };

    const cached = WEAR_TILE_CACHE.get(cacheKey);
    if (cached) {
      paintDataUrl(cached);
      return () => {
        cancelled = true;
      };
    }

    if (!nearViewport) return;
    if (target === "sleeve" && activeSleeve && !sleeveBackUrl) return;

    const controller = new AbortController();
    const tileSpec =
      target === "card"
        ? ({
            mode: "card_wear",
            tier,
            seed,
            cardFaceUrl,
            magicBackUrl,
          } as const)
        : ({
            mode: "sleeve_wear",
            tier,
            seed,
            cardFaceUrl,
            magicBackUrl,
            sleeveColorHex,
            sleeveFinish,
            ...(sleeveBackUrl ? { sleeveBackUrl } : {}),
          } as const);

    void renderCosmeticEffectTile3D(
      tileSpec,
      width,
      height,
      controller.signal,
    ).then((rendered) => {
      if (cancelled || !rendered) return;
      WEAR_TILE_CACHE.set(cacheKey, rendered);
      paintDataUrl(rendered);
    });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    target,
    tier,
    seed,
    size,
    nearViewport,
    cacheKey,
    cardFaceUrl,
    magicBackUrl,
    sleeveColorHex,
    sleeveFinish,
    sleeveBackUrl,
  ]);

  if (size === "preview") {
    return (
      <CosmeticEffect3D
        spec={
          target === "card"
            ? {
                mode: "card_wear",
                tier,
                seed,
                cardFaceUrl,
                magicBackUrl,
              }
            : {
                mode: "sleeve_wear",
                tier,
                seed,
                cardFaceUrl,
                magicBackUrl,
                sleeveColorHex,
                sleeveFinish,
                ...(sleeveBackUrl ? { sleeveBackUrl } : {}),
              }
        }
        height={292}
      />
    );
  }

  return (
    <span className={s.wearFrame} aria-hidden="true">
      <canvas
        ref={canvasRef}
        width={width}
        height={height}
        className={s.wearCanvas}
      />
    </span>
  );
}

/** Discreet top-right Randomize control for wear and playmat effects. */
export function WearSeedControls({
  item,
}: {
  item: CosmeticItem | null;
}): ReactElement | null {
  const wearSeeds = useWearSeeds();
  const playmatSeeds = usePlaymatEffectSeeds();

  if (item?.look && "playmatEffect" in item.look) {
    const effectId = item.look.playmatEffect.id;
    if (effectId === "clean") return null;
    return (
      <div className={s.seedControls}>
        <button
          type="button"
          className={s.seedButton}
          onClick={() => playmatSeeds.randomizeSeed(effectId)}
        >
          <Shuffle aria-hidden="true" />
          <span>Randomize</span>
        </button>
      </div>
    );
  }

  if (!item?.look || !("wear" in item.look)) return null;
  const { target, tier } = item.look.wear;
  if (tier === "nm") return null;
  return (
    <div className={s.seedControls}>
      <button
        type="button"
        className={s.seedButton}
        onClick={() => wearSeeds.randomizeSeed(target, tier)}
      >
        <Shuffle aria-hidden="true" />
        <span>Randomize</span>
      </button>
    </div>
  );
}

const PLAYMAT_TILE_CACHE = new Map<string, string>();

function PlaymatLookCanvas({
  playmatId,
  size,
}: {
  playmatId: string;
  size: "tile" | "preview";
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(canvasRef, size === "preview");
  const spec = resolvePlaymat(playmatId);
  const width = 260;
  const height = 164;
  const cacheKey = `3d:${playmatId}:${width}x${height}`;

  useEffect(() => {
    if (size === "preview") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !spec) return;

    let cancelled = false;
    const paintDataUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = url;
    };

    const cached = PLAYMAT_TILE_CACHE.get(cacheKey);
    if (cached) {
      paintDataUrl(cached);
      return () => {
        cancelled = true;
      };
    }

    if (!nearViewport) return;

    const controller = new AbortController();
    let cancelFallback: (() => void) | undefined;
    void renderCosmeticPlaymatTile3D(
      {
        mode: "playmat",
        playmatId,
        assetBaseUrl: import.meta.env.BASE_URL,
      },
      width,
      height,
      controller.signal,
    ).then((rendered) => {
      if (cancelled) return;
      if (rendered) {
        PLAYMAT_TILE_CACHE.set(cacheKey, rendered);
        paintDataUrl(rendered);
        return;
      }
      cancelFallback = paintPlaymatCanvas(ctx, width, height, spec, {
        assetBaseUrl: import.meta.env.BASE_URL,
      });
    });

    return () => {
      cancelled = true;
      controller.abort();
      cancelFallback?.();
    };
  }, [spec, playmatId, size, nearViewport, cacheKey]);

  if (size === "preview") {
    return (
      <CosmeticEffect3D
        spec={{
          mode: "playmat",
          playmatId,
          assetBaseUrl: import.meta.env.BASE_URL,
        }}
        height={292}
      />
    );
  }

  return (
    <span className={s.playmatFrame} aria-hidden="true">
      <canvas
        ref={canvasRef}
        width={width}
        height={height}
        className={s.playmatCanvas}
      />
    </span>
  );
}

function PlaymatEffectLookCanvas({
  effectId,
  size,
}: {
  effectId: PlaymatEffectId;
  size: "tile" | "preview";
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(canvasRef, size === "preview");
  const previewCtx = useContext(CosmeticPreviewContext);
  const equippedPlaymatId = useActivePlaymat();
  const { seedFor } = usePlaymatEffectSeeds();
  const seed = seedFor(effectId);
  const width = 260;
  const height = 164;
  const fallbackPlaymatId = "gilded-sunburst";
  const baseSpec =
    (previewCtx.playmatId ? resolvePlaymat(previewCtx.playmatId) : null) ??
    resolvePlaymat(equippedPlaymatId) ??
    resolvePlaymat(fallbackPlaymatId);
  const resolvedPlaymatId = baseSpec?.slug ?? fallbackPlaymatId;
  const cacheKey = `3d-fx:${resolvedPlaymatId}:${effectId}:${seed}:${width}x${height}`;

  useEffect(() => {
    if (size === "preview") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !baseSpec) return;

    let cancelled = false;
    const paintDataUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = url;
    };

    const cached = PLAYMAT_TILE_CACHE.get(cacheKey);
    if (cached) {
      paintDataUrl(cached);
      return () => {
        cancelled = true;
      };
    }

    if (!nearViewport) return;

    const controller = new AbortController();
    let cancelFallback: (() => void) | undefined;
    void renderCosmeticPlaymatTile3D(
      {
        mode: "playmat",
        playmatId: resolvedPlaymatId,
        effectId,
        effectSeed: seed,
        assetBaseUrl: import.meta.env.BASE_URL,
      },
      width,
      height,
      controller.signal,
    ).then((rendered) => {
      if (cancelled) return;
      if (rendered) {
        PLAYMAT_TILE_CACHE.set(cacheKey, rendered);
        paintDataUrl(rendered);
        return;
      }
      cancelFallback = paintPlaymatCanvas(ctx, width, height, baseSpec, {
        assetBaseUrl: import.meta.env.BASE_URL,
        effect: { id: effectId, seed },
      });
    });

    return () => {
      cancelled = true;
      controller.abort();
      cancelFallback?.();
    };
  }, [baseSpec, resolvedPlaymatId, effectId, seed, size, nearViewport, cacheKey]);

  if (size === "preview") {
    return (
      <CosmeticEffect3D
        spec={{
          mode: "playmat",
          playmatId: resolvedPlaymatId,
          effectId,
          effectSeed: seed,
          assetBaseUrl: import.meta.env.BASE_URL,
        }}
        height={292}
      />
    );
  }

  return (
    <span className={s.playmatFrame} aria-hidden="true">
      <canvas
        ref={canvasRef}
        width={width}
        height={height}
        className={s.playmatCanvas}
      />
    </span>
  );
}

const SLEEVE_TILE_CACHE = new Map<string, string>();
const DEFAULT_PREVIEW_CARD_FACE_URL =
  "https://cards.scryfall.io/normal/front/f/2/f29ba16f-c8fb-42fe-aabf-87089cb214a7.jpg";

function Sleeve3DLookCanvas({
  sleeveId,
}: {
  sleeveId: string;
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(canvasRef, false);
  const previewCtx = useContext(CosmeticPreviewContext);
  const equippedBackStyle = useEquippedCardBackStyle();
  const spec = resolveSleeve3DSpec(sleeveId);
  const cardBackStyle =
    spec?.defaultBackStyle ??
    (previewCtx.backId
      ? resolveCardBack3DStyle(previewCtx.backId)
      : equippedBackStyle);
  const width = 200;
  const height = 280;
  const cacheKey = `3d:${sleeveId}:${cardBackStyle}:${width}x${height}`;

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !spec) return;

    let cancelled = false;
    const paintDataUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = url;
    };

    const cached = SLEEVE_TILE_CACHE.get(cacheKey);
    if (cached) {
      paintDataUrl(cached);
      return () => {
        cancelled = true;
      };
    }

    if (!nearViewport) return;

    const controller = new AbortController();
    let cancelFallback: (() => void) | null = null;
    void renderCosmeticSleeveTile3D(spec, {
      cardFaceUrl: DEFAULT_PREVIEW_CARD_FACE_URL,
      magicBackUrl: MAGIC_CARD_BACK_URL,
      cardBackStyle,
      width,
      height,
      signal: controller.signal,
    }).then((rendered) => {
      if (cancelled) return;
      if (rendered) {
        SLEEVE_TILE_CACHE.set(cacheKey, rendered);
        paintDataUrl(rendered);
        return;
      }
      // Non-WebGL fallback only.
      cancelFallback = paintCosmeticSleeve2D(ctx, width, height, spec, {
        magicBackUrl: MAGIC_CARD_BACK_URL,
      });
    });

    return () => {
      cancelled = true;
      controller.abort();
      cancelFallback?.();
    };
  }, [spec, cardBackStyle, nearViewport, cacheKey]);

  return (
    <span className={s.sleeveTileFrame} aria-hidden="true">
      <canvas
        ref={canvasRef}
        width={width}
        height={height}
        className={s.sleeveTileCanvas}
      />
    </span>
  );
}

function Dice3DLookCanvas({
  diceId,
}: {
  diceId: string;
}): ReactElement {
  const spec = resolveDice3DSpec(diceId);

  const createSubject = useMemo(
    () => () => createCosmeticDiceTileSubject(spec!),
    [spec],
  );

  if (!spec) {
    return <span className={s.diceTileFrame} aria-hidden="true" />;
  }

  return (
    <span className={s.diceTileFrame} aria-hidden="true">
      <Model3D
        createSubject={createSubject}
        subjectKey={`dice-tile:${diceId}`}
        lighting="dice"
        exposure={1.15}
        stillWidth={180}
        stillHeight={180}
        maxTiltY={0.28}
        maxTiltX={0.18}
        className={s.sleeveTileCanvas}
      />
    </span>
  );
}

function PetLook({ pet, preview }: { pet: PetSpec; preview: boolean }): ReactElement {
  const flare = useRef(0);
  const press = useRef<[number, number] | null>(null);
  const factory = useMemo(
    () => () => pet.subject(import.meta.env.BASE_URL, flare, preview),
    [pet, preview],
  );
  const model = (
    <Model3D
      style={{ position: "absolute", inset: 0 }}
      createSubject={factory}
      subjectKey={`${pet.id}-${preview ? "preview" : "tile"}`}
      orbit={preview}
      hoverTilt={false}
      stillWidth={220}
      stillHeight={220}
      className={s.sleeveTileCanvas}
    />
  );
  if (!preview)
    return (
      <span
        aria-hidden="true"
        className={s.diceTileFrame}
        style={{ position: "relative" }}
      >
        {model}
      </span>
    );
  return (
    <button
      type="button"
      aria-label={pet.action}
      className={pets.preview}
      onPointerDown={(event) => {
        press.current = [event.clientX, event.clientY];
      }}
      onClick={(event) => {
        const start = press.current;
        if (
          event.detail === 0 ||
          (start &&
            Math.hypot(event.clientX - start[0], event.clientY - start[1]) < 6)
        )
          flare.current++;
        press.current = null;
      }}
    >
      {model}
    </button>
  );
}

const paintOf = (item: CosmeticItem): string | null =>
  !item.look ||
  "sleeve3d" in item.look ||
  "dice3d" in item.look ||
  "wear" in item.look ||
  "playmat" in item.look ||
  "playmatEffect" in item.look
    ? null
    : "imageUrl" in item.look
      ? `url("${item.look.imageUrl}")`
      : item.look.paint;

/**
 * One item drawn as what it is: a card for sleeves and backs, a die, a mat,
 * or a live procedural wear preview. An item with no artwork draws as an empty frame.
 */
export function ItemLook({
  item,
  kind,
  size = "tile",
}: {
  item: CosmeticItem | null;
  kind: CosmeticKind;
  size?: "tile" | "preview";
}): ReactElement {
  const previewCtx = useContext(CosmeticPreviewContext);
  const equippedBackStyle = useEquippedCardBackStyle();
  const previewCardFaceUrl =
    previewCtx.cardFaceUrl || DEFAULT_PREVIEW_CARD_FACE_URL;
  const activeBackStyle = previewCtx.backId
    ? resolveCardBack3DStyle(previewCtx.backId)
    : equippedBackStyle;
  if (kind === "pet" && item) {
    const pet = petForId(item.id);
    if (pet) return <PetLook pet={pet} preview={size === "preview"} />;
  }
  if (item?.look && "sleeve3d" in item.look) {
    const spec = resolveSleeve3DSpec(item.look.sleeve3d.id);
    if (spec && size === "preview") {
      return (
        <CosmeticSleeve3D
          spec={spec}
          cardFaceUrl={previewCardFaceUrl}
          cardBackStyle={spec.defaultBackStyle ?? activeBackStyle}
          magicBackUrl={MAGIC_CARD_BACK_URL}
          cameraPreset="back"
          autoRotate={false}
          showPedestal={false}
          hoverTilt
          height={340}
          transparent
        />
      );
    }
    if (spec) {
      return <Sleeve3DLookCanvas sleeveId={spec.id} />;
    }
  }
  if (item?.look && "dice3d" in item.look) {
    const spec = resolveDice3DSpec(item.look.dice3d.id);
    if (spec && size === "preview") {
      return (
        <CosmeticDice3D
          spec={spec}
          autoRotate
          height={340}
          transparent
          showPedestal={false}
          showCoinButton={false}
        />
      );
    }
    if (spec) {
      return <Dice3DLookCanvas diceId={spec.id} />;
    }
  }
  if (item?.look && "wear" in item.look) {
    return (
      <WearLookCanvas
        target={item.look.wear.target}
        tier={item.look.wear.tier}
        size={size}
      />
    );
  }
  if (item?.look && "playmat" in item.look) {
    return <PlaymatLookCanvas playmatId={item.look.playmat.id} size={size} />;
  }
  if (item?.look && "playmatEffect" in item.look) {
    return (
      <PlaymatEffectLookCanvas
        effectId={item.look.playmatEffect.id}
        size={size}
      />
    );
  }
  if (item?.look && "imageUrl" in item.look) {
    return (
      <span
        className={s.renderFrame}
        data-kind={kind}
        data-size={size}
        aria-hidden="true"
      >
        <img
          className={s.renderImage}
          src={item.look.imageUrl}
          alt=""
          loading={size === "preview" ? "eager" : "lazy"}
          decoding="async"
          draggable={false}
        />
      </span>
    );
  }
  const painted = item ? paintOf(item) : null;
  if (!item || !painted) {
    if (!item && kind === "pet") {
      return <PawPrint aria-hidden="true" className={pets.insetPaw} />;
    }
    const Icon = KIND_ICON[kind];
    return (
      <span className={s.blank} data-kind={kind} aria-hidden="true">
        {item && <Icon />}
      </span>
    );
  }
  const style = assignInlineVars({ [s.look]: painted }) as CSSProperties;
  if (kind === "dice")
    return (
      <span className={s.die} style={style} aria-hidden="true">
        {FIVE.map(([left, top]) => (
          <span
            key={`${left}-${top}`}
            className={s.pip}
            style={{ left: `${left}%`, top: `${top}%` }}
          />
        ))}
      </span>
    );
  return (
    <span
      className={kind === "playmat" ? s.mat : s.card}
      style={style}
      aria-hidden="true"
    />
  );
}

/** The chosen item, large, in its own light. A sleeve is shown as a fan of three. */
export function ItemPreview({
  item,
  kind,
  showBackdrop = true,
}: {
  item: CosmeticItem | null;
  kind: CosmeticKind;
  showBackdrop?: boolean;
}): ReactElement {
  if (kind === "pet" && item) {
    const pet = petForId(item.id);
    if (pet) return <PetLook pet={pet} preview />;
  }
  let shown: ReactNode = null;
  if (
    item?.look &&
    ("sleeve3d" in item.look ||
      "dice3d" in item.look ||
      "wear" in item.look ||
      "playmat" in item.look ||
      "playmatEffect" in item.look)
  ) {
    shown = (
      <span className={s.sleeve3dStage}>
        <ItemLook item={item} kind={kind} size="preview" />
      </span>
    );
  } else if (item?.look && "imageUrl" in item.look) {
    shown = (
      <span className={s.renderStage}>
        <ItemLook item={item} kind={kind} size="preview" />
      </span>
    );
  } else if (item && paintOf(item)) {
    if (kind === "sleeve")
      shown = (
        <span className={s.fan}>
          {(["left", "right", "middle"] as const).map((side) => (
            <span key={side} className={s.fanned} data-side={side}>
              <ItemLook item={item} kind={kind} size="preview" />
            </span>
          ))}
        </span>
      );
    else
      shown = (
        <span
          className={
            kind === "dice"
              ? s.bigDie
              : kind === "playmat"
                ? s.bigMat
                : s.single
          }
        >
          <ItemLook item={item} kind={kind} size="preview" />
        </span>
      );
  } else if (item)
    shown = (
      <span className={s.single}>
        <ItemLook item={item} kind={kind} size="preview" />
      </span>
    );
  const backdropArtUrl =
    showBackdrop && item?.look && "imageUrl" in item.look
      ? item.look.imageUrl
      : null;
  return (
    <>
      {showBackdrop && <SplitStageBackdrop artUrl={backdropArtUrl} />}
      <span className={s.stage} aria-hidden="true">
        <span className={s.floor} />
        {/* None previews as an empty stage. */}
        {shown && (
          <span key={`${kind}:${item?.id ?? "none"}`} className={s.shown}>
            {shown}
          </span>
        )}
      </span>
    </>
  );
}

export const COSMETIC_KIND_ICON = KIND_ICON;

/** Horizontal animated category strip for the Split Stage Appearance modal. */
export function CategoryStrip({
  categories,
  current,
  onChange,
  panelId,
}: {
  categories: readonly CosmeticKind[];
  current: CosmeticKind;
  onChange: (kind: CosmeticKind) => void;
  panelId: string;
}): ReactElement {
  const plateId = useId();
  return (
    <div
      className={s.splitTabs}
      role="tablist"
      aria-label="Cosmetic categories"
      onKeyDown={(event: KeyboardEvent<HTMLDivElement>) => {
        const index = categories.indexOf(current);
        if (index < 0) return;
        let nextIndex: number | null = null;
        if (event.key === "ArrowRight") {
          nextIndex = (index + 1) % categories.length;
        } else if (event.key === "ArrowLeft") {
          nextIndex = (index - 1 + categories.length) % categories.length;
        } else if (event.key === "Home") {
          nextIndex = 0;
        } else if (event.key === "End") {
          nextIndex = categories.length - 1;
        }
        if (nextIndex === null) return;
        event.preventDefault();
        const nextKind = categories[nextIndex];
        if (!nextKind) return;
        onChange(nextKind);
        const tabs =
          event.currentTarget.querySelectorAll<HTMLButtonElement>(
            '[role="tab"]',
          );
        tabs[nextIndex]?.focus();
      }}
    >
      {categories.map((kind) => {
        const Icon = KIND_ICON[kind];
        const isActive = kind === current;
        return (
          <button
            key={kind}
            type="button"
            role="tab"
            aria-selected={isActive}
            aria-controls={panelId}
            tabIndex={isActive ? 0 : -1}
            className={s.splitTab}
            onClick={() => onChange(kind)}
          >
            {isActive && (
              <motion.span
                layoutId={`split-cat-${plateId}`}
                className={s.splitTabPlate}
                transition={{
                  type: "spring",
                  stiffness: 480,
                  damping: 36,
                }}
              />
            )}
            <span className={s.splitTabInner}>
              <Icon aria-hidden="true" />
              <span>{KIND_LABEL[kind]}</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}

export type Tile = {
  /** Null is the None choice. */
  item: CosmeticItem | null;
  /** Shown under the name, such as a price. */
  detail?: string | null;
};

/** The choices of one category. The inspected tile is outlined, and a tick marks the active default. */
export function TileGrid({
  kind,
  tiles,
  selectedId,
  showTick,
  checkedId,
  onSelect,
  state,
  emptyText,
  footer,
}: {
  kind: CosmeticKind;
  tiles: readonly Tile[];
  selectedId: string | null;
  /** True where a checkmark marks the active choice. */
  showTick: boolean;
  /** Explicit item id that receives the checkmark; defaults to `selectedId` when omitted. */
  checkedId?: string | null | undefined;
  onSelect: (itemId: string | null) => void;
  /** "failed" with nothing loaded shows an empty gallery, never "nothing here". */
  state: "loading" | "ready" | "failed";
  emptyText: string;
  /** Optional footer rendered at the bottom of the scrollable grid. */
  footer?: ReactNode;
}): ReactElement {
  if (tiles.length === 0) {
    if (state === "loading")
      return (
        <LoadingState label="Loading cosmetics">
          <div className={s.grid}>
            {[0, 1, 2, 3, 4, 5].map((index) => (
              <LoadingShape key={index} width="100%" height="180px" />
            ))}
          </div>
        </LoadingState>
      );
    return (
      <>
        <p className={s.empty}>{state === "ready" ? emptyText : ""}</p>
        {footer}
      </>
    );
  }
  const tickedId = checkedId !== undefined ? checkedId : selectedId;
  return (
    <div className={s.grid}>
      {tiles.map(({ item, detail }, index) => {
        const itemId = item?.id ?? null;
        const isSelected = itemId === selectedId;
        const isTicked = showTick && itemId === tickedId;
        return (
          <motion.div
            key={itemId ?? "none"}
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{
              duration: 0.22,
              ease: [0.22, 1, 0.36, 1],
              delay: Math.min(index, 11) * 0.022,
            }}
          >
            <BrowseTile
              selected={isSelected}
              className={s.cosmeticTile}
              artBoxClassName={s.cosmeticTileArtBox}
              tiltOptions={{ maxX: 12, maxY: 14, scale: 1.04 }}
              art={<ItemLook item={item} kind={kind} />}
              artOverlay={
                isTicked ? (
                  <span className={s.tick} aria-hidden="true">
                    <Check />
                  </span>
                ) : undefined
              }
              onClick={() => onSelect(itemId)}
            >
              <span className={s.tileBody}>
                <span className={s.tileName}>
                  {item ? displayCosmeticName(item.name, item.kind) : "None"}
                </span>
                {detail && <span className={s.tilePrice}>{detail}</span>}
              </span>
            </BrowseTile>
          </motion.div>
        );
      })}
      {footer}
    </div>
  );
}
