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
import { useSetShowcaseArt, useSetSymbol } from "./pack-assets";
import * as s from "./packs.css";

const OPEN_DURATION_MS = 920;
const HOLD_OPEN_MS = 260;

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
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
  const [exiting, setExiting] = useState(false);
  const latestOnLanded = useRef(onLanded);
  latestOnLanded.current = onLanded;
  const landedRef = useRef(false);

  const symbol = useSetSymbol(setCode, setName);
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
    modelKind === "bundle_box";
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
        ...(resolvedDropCardUrls && resolvedDropCardUrls.length > 0
          ? { dropCardUrls: resolvedDropCardUrls }
          : {}),
        ...(packCount != null ? { packCount } : {}),
        ...(hideInnerBoosterPacks ? { hideInnerBoosterPacks: true } : {}),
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
      symbol.url,
      packCount,
      hideInnerBoosterPacks,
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

  useEffect(() => {
    if (!isResolved || landedRef.current) return;
    let rafId = 0;
    let holdTimer: number | null = null;
    const startMs = performance.now();

    const step = (nowMs: number): void => {
      if (landedRef.current) return;
      const elapsed = nowMs - startMs;
      const t = Math.min(1, elapsed / OPEN_DURATION_MS);
      setOpenProgress(easeOutCubic(t));
      if (t < 1) {
        rafId = window.requestAnimationFrame(step);
      } else {
        setExiting(true);
        holdTimer = window.setTimeout(() => {
          if (landedRef.current) return;
          landedRef.current = true;
          latestOnLanded.current();
        }, HOLD_OPEN_MS);
      }
    };

    rafId = window.requestAnimationFrame(step);
    return () => {
      window.cancelAnimationFrame(rafId);
      if (holdTimer !== null) window.clearTimeout(holdTimer);
    };
  }, [isResolved]);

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
        />
      </div>
    </div>
  );
}
