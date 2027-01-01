import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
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
  renderCosmeticSleeveTile3D,
  renderCosmeticSleeveTileBitmap3D,
  sleeveFilmKind,
  resolveDice3DSpec,
} from "@spellwake/game-scene";
import { Model3D } from "@spellwake/stage-3d";
import type { PlaymatEffectId } from "spellwake-renderer-benchmark/playmat-effects";
import {
  renderCosmeticEffectTile3D,
  renderCosmeticPlaymatTile3D,
} from "spellwake-renderer-benchmark/cosmetic-effect-3d";
import type { WearTierId } from "spellwake-renderer-benchmark/wear-effects";
import {
  MAGIC_CARD_BACK_URL,
  resolveSleeveFinish,
} from "../../cosmetics/card-backs";
import {
  displayCosmeticName,
  type CosmeticItem,
  type CosmeticKind,
} from "../../cosmetics/cosmetic-sources";
import { usePlaymatEffectSeeds } from "../../cosmetics/playmat-effects";
import { resolveDeckSleeve, resolveSleeve3DSpec } from "../../cosmetics/sleeve-catalog";
import { useActivePlaymat } from "../../cosmetics/use-active-playmat";
import { useAccountSummary } from "../../data/account";
import { usePaintedSleeveDataUrl } from "../../cosmetics/use-painted-sleeve";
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
const CHARCOAL_SLEEVE_COLOR_HEX = 0x16181e;

/**
 * Track whether a live WebGL tile (<Model3D>) is currently near the viewport
 * so scrolling through 40+ cosmetics unmounts off-screen WebGL contexts instead
 * of exhausting Chrome's per-origin WebGL context limit.
 */
function useTileInViewport(
  ref: RefObject<HTMLElement | null>,
  disabled: boolean,
): boolean {
  const [visible, setVisible] = useState(
    () => disabled || typeof IntersectionObserver === "undefined",
  );

  useEffect(() => {
    if (disabled) {
      setVisible(true);
      return;
    }
    const el = ref.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setVisible(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        setVisible(entries.some((entry) => entry.isIntersecting));
      },
      { rootMargin: "480px 0px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, disabled]);

  return disabled || visible;
}

/**
 * Track when a tile canvas approaches the viewport (480px preload margin) so
 * upcoming rows render ahead of scroll while distant off-screen rows stay idle.
 */
function useTileNearViewport(
  ref: RefObject<HTMLElement | null>,
  disabled: boolean,
): boolean {
  const [near, setNear] = useState(
    () => disabled || typeof IntersectionObserver === "undefined",
  );

  useEffect(() => {
    if (disabled) return;
    const el = ref.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setNear(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        const latest = entries[entries.length - 1];
        if (latest) setNear(latest.isIntersecting);
      },
      { rootMargin: "480px 0px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref, disabled]);

  return disabled || near;
}

/** A deck or cube can supply its own card face, back, sleeve and playmat. */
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
  const defaults = useAccountSummary().data?.defaults;
  const selection = useMemo(() => ({
    backId: defaults?.backId ?? null,
    sleeveId: defaults?.sleeveId ?? null,
    ...value,
  }), [defaults?.backId, defaults?.sleeveId, value]);
  return (
    <CosmeticPreviewContext.Provider value={selection}>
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
  const frameRef = useRef<HTMLSpanElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(frameRef, size === "preview");
  const previewCtx = useContext(CosmeticPreviewContext);
  const { seedFor } = useWearSeeds();
  const seed = seedFor(target, tier);
  const backId = previewCtx.backId ?? null;
  const sleeveId = previewCtx.sleeveId ?? null;
  const activeSleeve = resolveSleeve3DSpec(sleeveId);
  const activeBack = resolveDeckSleeve({ sleeveId: null, backId });
  const reverse = resolveDeckSleeve({ sleeveId, backId });
  const sleeveColorHex =
    activeSleeve?.solidHex ??
    (activeSleeve?.finishKind?.startsWith("charcoal")
      ? CHARCOAL_SLEEVE_COLOR_HEX
      : activeSleeve
        ? 0x172540
        : CHARCOAL_SLEEVE_COLOR_HEX);
  const visible = size === "preview" || nearViewport;
  const magicBackUrl = usePaintedSleeveDataUrl(activeBack, visible, 512);
  const sleeveFilm = sleeveFilmKind(activeSleeve);
  const sleeveFinish = resolveSleeveFinish(activeSleeve?.id);
  const sleeveBackUrl = usePaintedSleeveDataUrl(
    reverse,
    target === "sleeve" && visible,
    sleeveFilm ? 768 : 256,
    Boolean(sleeveFilm),
  );
  const cardFaceUrl = previewCtx.cardFaceUrl || DEFAULT_PREVIEW_CARD_FACE_URL;
  const width = 200;
  const height = 280;
  const cacheKey = `${target}:${tier}:${seed}:${cardFaceUrl}:${activeBack?.id}:${target === "sleeve" ? `${activeSleeve?.id ?? sleeveColorHex}:${sleeveFinish}:${sleeveBackUrl ? "1" : "0"}` : ""}`;

  useEffect(() => {
    if (size === "preview") return;
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.clearRect(0, 0, width, height);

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
    if (!magicBackUrl || (target === "sleeve" && !sleeveBackUrl)) return;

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
            sleeveFilm,
            sleeveFinish,
            ...(sleeveBackUrl ? { sleeveBackUrl } : {}),
          } as const);

    const renderWithRetry = async (attempt: number): Promise<void> => {
      const rendered = await renderCosmeticEffectTile3D(
        tileSpec,
        width,
        height,
        controller.signal,
      );
      if (cancelled) return;
      if (rendered) {
        WEAR_TILE_CACHE.set(cacheKey, rendered);
        paintDataUrl(rendered);
        return;
      }
      if (attempt < 2) {
        await new Promise((resolve) => setTimeout(resolve, attempt === 0 ? 600 : 1500));
        if (!cancelled) void renderWithRetry(attempt + 1);
      }
    };
    void renderWithRetry(0);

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
    sleeveFilm,
    sleeveFinish,
    sleeveBackUrl,
  ]);

  if (size === "preview") {
    if (!magicBackUrl || (target === "sleeve" && !sleeveBackUrl)) return <span />;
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
                sleeveFilm,
                sleeveFinish,
                ...(sleeveBackUrl ? { sleeveBackUrl } : {}),
              }
        }
        height={292}
      />
    );
  }

  return (
    <span ref={frameRef} className={s.wearFrame} aria-hidden="true">
      {nearViewport && (
        <canvas
          ref={canvasRef}
          width={width}
          height={height}
          className={s.wearCanvas}
        />
      )}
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
  effectId,
  effectSeed,
  size,
}: {
  playmatId: string;
  effectId?: PlaymatEffectId;
  effectSeed?: number;
  size: "tile" | "preview";
}): ReactElement {
  const frameRef = useRef<HTMLSpanElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(frameRef, size === "preview");
  const width = 260;
  const height = 164;
  const cacheKey = `3d:${playmatId}:${effectId ?? "clean"}:${effectSeed ?? 0}`;
  const spec = useMemo(() => ({
    mode: "playmat" as const,
    playmatId,
    effectId,
    effectSeed,
    assetBaseUrl: import.meta.env.BASE_URL,
  }), [playmatId, effectId, effectSeed]);

  useEffect(() => {
    if (size === "preview") return;
    const ctx = canvasRef.current?.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, width, height);
    const cached = PLAYMAT_TILE_CACHE.get(cacheKey);
    if (!cached && !nearViewport) return;

    const controller = new AbortController();
    const { signal } = controller;
    const paint = async (attempt: number): Promise<void> => {
      const rendered = cached ?? await renderCosmeticPlaymatTile3D(spec, width, height, signal);
      if (signal.aborted) return;
      if (!rendered) {
        if (attempt < 2) {
          await new Promise((resolve) => setTimeout(resolve, attempt === 0 ? 600 : 1500));
          if (!signal.aborted) void paint(attempt + 1);
          return;
        }
        console.error("Unable to render playmat", spec.playmatId);
        return;
      }
      PLAYMAT_TILE_CACHE.set(cacheKey, rendered);
      const img = new Image();
      img.onload = () => {
        if (!signal.aborted) ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = rendered;
    };
    void paint(0);

    return () => controller.abort();
  }, [spec, size, nearViewport, cacheKey]);

  if (size === "preview") {
    return <CosmeticEffect3D spec={spec} height={292} />;
  }

  return (
    <span ref={frameRef} className={s.playmatFrame} aria-hidden="true">
      {nearViewport && (
        <canvas
          ref={canvasRef}
          width={width}
          height={height}
          className={s.playmatCanvas}
        />
      )}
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
  const previewCtx = useContext(CosmeticPreviewContext);
  const equippedPlaymatId = useActivePlaymat();
  const { seedFor } = usePlaymatEffectSeeds();
  // A bare table has no surface to demonstrate wear on. Use a sample only in this preview.
  const playmatId = previewCtx.playmatId ?? equippedPlaymatId ?? "gilded-sunburst";
  return (
    <PlaymatLookCanvas
      playmatId={playmatId}
      effectId={effectId}
      effectSeed={seedFor(effectId)}
      size={size}
    />
  );
}

const SLEEVE_TILE_CACHE = new Map<string, string>();
const SLEEVE_TILE_BITMAP_CACHE = new Map<string, ImageBitmap>();
const DEFAULT_PREVIEW_CARD_FACE_URL =
  "https://cards.scryfall.io/normal/front/f/2/f29ba16f-c8fb-42fe-aabf-87089cb214a7.jpg";

function Sleeve3DLookCanvas({
  sleeveId,
}: {
  sleeveId: string;
}): ReactElement {
  const frameRef = useRef<HTMLSpanElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nearViewport = useTileNearViewport(frameRef, false);
  const previewCtx = useContext(CosmeticPreviewContext);
  const spec = resolveSleeve3DSpec(sleeveId);
  const cardBackStyle =
    spec?.defaultBackStyle ??
    resolveSleeve3DSpec(previewCtx.backId)?.defaultBackStyle;
  const width = 160;
  const height = 224;
  const cacheKey = `3d:${sleeveId}:${cardBackStyle}:${width}x${height}`;

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    ctx.clearRect(0, 0, width, height);
    if (!spec || !cardBackStyle) return;

    let cancelled = false;
    const paintBitmap = (bitmap: ImageBitmap): void => {
      if (cancelled) return;
      ctx.clearRect(0, 0, width, height);
      ctx.drawImage(bitmap, 0, 0, width, height);
    };
    const paintDataUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.drawImage(img, 0, 0, width, height);
      };
      img.src = url;
    };

    const cachedBitmap = SLEEVE_TILE_BITMAP_CACHE.get(cacheKey);
    if (cachedBitmap) {
      paintBitmap(cachedBitmap);
      return () => {
        cancelled = true;
      };
    }
    const cachedUrl = SLEEVE_TILE_CACHE.get(cacheKey);
    if (cachedUrl) {
      paintDataUrl(cachedUrl);
      return () => {
        cancelled = true;
      };
    }

    if (!nearViewport) return;

    const controller = new AbortController();
    const supportsBitmap = typeof createImageBitmap === "function";
    const renderWithRetry = async (attempt: number): Promise<void> => {
      if (supportsBitmap) {
        const bitmap = await renderCosmeticSleeveTileBitmap3D(spec, {
          cardFaceUrl: DEFAULT_PREVIEW_CARD_FACE_URL,
          magicBackUrl: MAGIC_CARD_BACK_URL,
          cardBackStyle,
          width,
          height,
          signal: controller.signal,
        });
        if (cancelled) return;
        if (bitmap) {
          SLEEVE_TILE_BITMAP_CACHE.set(cacheKey, bitmap);
          paintBitmap(bitmap);
          return;
        }
      } else {
        const rendered = await renderCosmeticSleeveTile3D(spec, {
          cardFaceUrl: DEFAULT_PREVIEW_CARD_FACE_URL,
          magicBackUrl: MAGIC_CARD_BACK_URL,
          cardBackStyle,
          width,
          height,
          signal: controller.signal,
        });
        if (cancelled) return;
        if (rendered) {
          SLEEVE_TILE_CACHE.set(cacheKey, rendered);
          paintDataUrl(rendered);
          return;
        }
      }
      if (attempt < 2) {
        await new Promise((resolve) =>
          setTimeout(resolve, attempt === 0 ? 600 : 1500),
        );
        if (!cancelled) void renderWithRetry(attempt + 1);
        return;
      }
      console.error("Unable to render cosmetic", spec.id);
    };
    void renderWithRetry(0);

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [spec, cardBackStyle, nearViewport, cacheKey]);

  return (
    <span ref={frameRef} className={s.sleeveTileFrame} aria-hidden="true">
      {nearViewport && (
        <canvas
          ref={canvasRef}
          width={width}
          height={height}
          className={s.sleeveTileCanvas}
        />
      )}
    </span>
  );
}

function Dice3DLookCanvas({
  diceId,
}: {
  diceId: string;
}): ReactElement {
  const frameRef = useRef<HTMLSpanElement>(null);
  const inViewport = useTileInViewport(frameRef, false);
  const spec = resolveDice3DSpec(diceId);

  const createSubject = useMemo(
    () => () => createCosmeticDiceTileSubject(spec!),
    [spec],
  );

  if (!spec) {
    return <span className={s.diceTileFrame} aria-hidden="true" />;
  }

  return (
    <span ref={frameRef} className={s.diceTileFrame} aria-hidden="true">
      {inViewport && (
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
      )}
    </span>
  );
}

function PetLook({ pet, preview }: { pet: PetSpec; preview: boolean }): ReactElement {
  const frameRef = useRef<HTMLSpanElement>(null);
  const inViewport = useTileInViewport(frameRef, preview);
  const flare = useRef(0);
  const press = useRef<[number, number] | null>(null);
  const factory = useMemo(
    () => () => pet.subject(import.meta.env.BASE_URL, flare, preview),
    [pet, preview],
  );
  const model = inViewport ? (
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
  ) : null;
  if (!preview)
    return (
      <span
        ref={frameRef}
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
  const previewCardFaceUrl =
    previewCtx.cardFaceUrl || DEFAULT_PREVIEW_CARD_FACE_URL;
  const activeBackStyle = resolveSleeve3DSpec(
    previewCtx.backId,
  )?.defaultBackStyle;
  if (kind === "pet" && item) {
    const pet = petForId(item.id);
    if (pet) return <PetLook pet={pet} preview={size === "preview"} />;
  }
  if (item?.look && "sleeve3d" in item.look) {
    const spec = resolveSleeve3DSpec(item.look.sleeve3d.id);
    if (spec && size === "preview") {
      const cardBackStyle = spec.defaultBackStyle ?? activeBackStyle;
      if (!cardBackStyle) return <span />;
      return (
        <CosmeticSleeve3D
          spec={spec}
          cardFaceUrl={previewCardFaceUrl}
          cardBackStyle={cardBackStyle}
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
      return <CosmeticDice3D key={spec.id} spec={spec} />;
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
  if (kind === "dice" && item?.look && "dice3d" in item.look) {
    return <ItemLook item={item} kind={kind} size="preview" />;
  }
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
      <span
        className={s.sleeve3dStage}
        data-subject={"sleeve3d" in item.look ? "sleeve" : undefined}
      >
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
  scrollRef,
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
  /** Ref attached to the actual scrollable grid element so tab/filter switches reset scroll to top. */
  scrollRef?: RefObject<HTMLDivElement | null>;
}): ReactElement {
  if (tiles.length === 0) {
    if (state === "loading")
      return (
        <LoadingState label="Loading cosmetics">
          <div ref={scrollRef} className={s.grid}>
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
  const artBoxClass =
    kind === "playmat" || kind === "playmat_effect"
      ? `${s.cosmeticTileArtBox} ${s.cosmeticTileArtBoxWide}`
      : kind === "dice" || kind === "pet"
        ? `${s.cosmeticTileArtBox} ${s.cosmeticTileArtBoxCompact}`
        : s.cosmeticTileArtBox;
  return (
    <div ref={scrollRef} className={s.grid}>
      {tiles.map(({ item, detail }, index) => {
        const itemId = item?.id ?? null;
        const isSelected = itemId === selectedId;
        const isTicked = showTick && itemId === tickedId;
        return (
          <motion.div
            key={itemId ?? "none"}
            className={s.gridItem}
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
              artBoxClassName={artBoxClass}
              tiltOptions={{ scale: 1.04 }}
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
