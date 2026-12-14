import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import {
  SealedProduct3D,
  type SealedProductLine,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import { buildSealedProductSkin } from "./SealedProductStill";
import { useActiveDiceId } from "../../cosmetics/use-active-playmat";
import { useSetShowcaseArt, useSetSymbol } from "./pack-assets";
import * as s from "./packs.css";

const MULTI_STAGE_OPEN_MS = 1380;
const STANDARD_OPEN_MS = 1080;
const PEAK_HOLD_MS = 160;
const EXIT_FADE_MS = 220;
const READY_FALLBACK_MS = 1400;

function openDurationForModel(kind: SealedProductModelKind): number {
  switch (kind) {
    case "prerelease_pack":
    case "bundle_box":
    case "secret_lair_sleeve":
    case "spellbook_vault":
    case "scene_box":
    case "planeswalker_window_box":
    case "theme_booster":
      return MULTI_STAGE_OPEN_MS;
    default:
      return STANDARD_OPEN_MS;
  }
}

function easeInOutCubic(t: number): number {
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
}

/**
 * 3D opening animation for non-booster-pack sealed products (Booster Box,
 * Master Carton, Prerelease Pack, Bundle, Commander Deck, Starter Kit,
 * Secret Lair, Collector Vault, Vintage Deck Box).
 *
 * Hovers closed while the opening command resolves, then animates the product's
 * authentic 3D openProgress from 0 -> 1 before handing off to the result grid.
 */
export function SealedOpeningStage({
  modelKind,
  productLine,
  setName,
  setCode,
  artUrl,
  product,
  packCount,
  hasSealedGrants = false,
  previewCardUrls,
  isResolved,
  finishRef,
  onLanded,
}: {
  modelKind: SealedProductModelKind;
  productLine?: SealedProductLine;
  setName: string;
  setCode: string | null;
  artUrl?: string | null;
  product: string;
  packCount?: number | null;
  /** Whether this opening actually grants child booster packs/boxes (vs fixed cards). */
  hasSealedGrants?: boolean;
  /** Actual card face URLs from the opening (used to skin reveal cards inside deck/box models). */
  previewCardUrls?: readonly string[];
  isResolved: boolean;
  finishRef: RefObject<(() => void) | null>;
  onLanded: () => void;
}): ReactElement {
  const [openProgress, setOpenProgress] = useState(0);
  const [modelReady, setModelReady] = useState(false);
  const [exiting, setExiting] = useState(false);
  const latestOnLanded = useRef(onLanded);
  latestOnLanded.current = onLanded;
  const landedRef = useRef(false);

  const symbol = useSetSymbol(setCode, setName);
  const diceId = useActiveDiceId();
  const resolvedCode = symbol.code ?? setCode ?? "MTG";
  const hasPreviewCards = (previewCardUrls?.length ?? 0) > 0;
  const showcase = useSetShowcaseArt(resolvedCode, !artUrl || !hasPreviewCards);
  const resolvedArtUrl = artUrl ?? showcase.artUrl;
  const resolvedDropCardUrls = hasPreviewCards
    ? previewCardUrls
    : showcase.dropCardUrls;
  const resolvedCommanderCardUrl =
    previewCardUrls?.[0] ?? showcase.commanderCardUrl;
  const isHybridPackModel =
    modelKind === "multiplayer_board_box" ||
    modelKind === "collector_vault_box" ||
    modelKind === "bundle_box" ||
    modelKind === "planeswalker_window_box" ||
    modelKind === "scene_box";
  const isFixedCardLine =
    productLine === "multiplayer_box" ||
    productLine === "box_set" ||
    productLine === "anthology_box";
  const hideInnerBoosterPacks =
    isHybridPackModel && !hasSealedGrants && (isResolved || isFixedCardLine);

  const skin = useMemo(
    () =>
      buildSealedProductSkin({
        setCode: resolvedCode,
        setName,
        title: product,
        productLine: productLine ?? "booster_box",
        symbolUrl: symbol.url,
        artUrl: resolvedArtUrl,
        secondaryArtUrl: showcase.secondaryArtUrl,
        commanderCardUrl: resolvedCommanderCardUrl,
        ...(previewCardUrls?.length ? { revealedCardUrls: previewCardUrls } : {}),
        ...(resolvedDropCardUrls && resolvedDropCardUrls.length > 0
          ? { dropCardUrls: resolvedDropCardUrls }
          : {}),
        ...(packCount != null ? { packCount } : {}),
        ...(hideInnerBoosterPacks ? { hideInnerBoosterPacks: true } : {}),
        diceId,
      }),
    [
      resolvedCode,
      setName,
      product,
      productLine,
      resolvedArtUrl,
      showcase.secondaryArtUrl,
      resolvedCommanderCardUrl,
      resolvedDropCardUrls,
      previewCardUrls,
      symbol.url,
      packCount,
      hideInnerBoosterPacks,
      diceId,
    ],
  );

  useEffect(() => {
    finishRef.current = () => {
      if (landedRef.current) return;
      landedRef.current = true;
      setOpenProgress(1);
      latestOnLanded.current();
    };
    return () => {
      finishRef.current = null;
    };
  }, [finishRef]);

  const skinKey = [
    modelKind,
    resolvedCode,
    resolvedArtUrl ?? "",
    resolvedCommanderCardUrl ?? "",
    resolvedDropCardUrls?.join("|") ?? "",
    hideInnerBoosterPacks ? "1" : "0",
    diceId ?? "",
  ].join("::");
  const startedRef = useRef(false);

  // When pulled card URLs or hideInnerBoosterPacks arrive on resolve, reset
  // modelReady so the 0 -> 1 opening waits for the rebuilt model's real card art.
  useEffect(() => {
    if (!startedRef.current && !landedRef.current) {
      setModelReady(false);
    }
  }, [skinKey]);

  // Safety fallback so a slow texture/GLB fetch never blocks the opening transition.
  useEffect(() => {
    if (!isResolved || modelReady) return;
    const timer = window.setTimeout(() => setModelReady(true), READY_FALLBACK_MS);
    return () => window.clearTimeout(timer);
  }, [isResolved, modelReady, skinKey]);

  useEffect(() => {
    if (!isResolved || !modelReady || landedRef.current) return;
    startedRef.current = true;
    let rafId = 0;
    let peakTimer: number | null = null;
    let exitTimer: number | null = null;
    const durationMs = openDurationForModel(modelKind);
    const startMs = performance.now();

    const step = (nowMs: number): void => {
      if (landedRef.current) return;
      const elapsed = nowMs - startMs;
      const t = Math.min(1, elapsed / durationMs);
      setOpenProgress(easeInOutCubic(t));
      if (t < 1) {
        rafId = window.requestAnimationFrame(step);
      } else {
        peakTimer = window.setTimeout(() => {
          if (landedRef.current) return;
          setExiting(true);
          exitTimer = window.setTimeout(() => {
            if (landedRef.current) return;
            landedRef.current = true;
            latestOnLanded.current();
          }, EXIT_FADE_MS);
        }, PEAK_HOLD_MS);
      }
    };

    rafId = window.requestAnimationFrame(step);
    return () => {
      window.cancelAnimationFrame(rafId);
      if (peakTimer !== null) window.clearTimeout(peakTimer);
      if (exitTimer !== null) window.clearTimeout(exitTimer);
    };
  }, [isResolved, modelReady, modelKind]);

  return (
    <div
      className={exiting ? s.sealedStageExiting : s.sealedStageHost}
      aria-hidden="true"
    >
      <div className={s.sealedStageModel}>
        <SealedProduct3D
          kind={modelKind}
          skin={skin}
          openProgress={openProgress}
          size={520}
          interactive={false}
          onReady={() => setModelReady(true)}
        />
      </div>
    </div>
  );
}
