import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import {
  SealedProduct3D,
  openingMotion,
  type SealedProductLine,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import { buildSealedProductSkin } from "./SealedProductStill";
import { useActiveDiceId } from "../../cosmetics/use-active-playmat";
import { useSetShowcaseArt, useSetSymbol } from "./pack-assets";
import * as s from "./packs.css";

const PEAK_HOLD_MS = 280;
const DEAL_MS = 480;
const STAGGER_MS = 28;
const MAX_STAGGER = 10;
const READY_FALLBACK_MS = 2400;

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
  contentsRef,
  isResolved,
  finishRef,
  onOpeningStart,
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
  contentsRef: RefObject<HTMLUListElement | null>;
  isResolved: boolean;
  finishRef: RefObject<(() => void) | null>;
  onOpeningStart: () => void;
  onLanded: () => void;
}): ReactElement {
  const [openProgress, setOpenProgress] = useState(0);
  const [readyKey, setReadyKey] = useState<string | null>(null);
  const [exiting, setExiting] = useState(false);
  const modelRef = useRef<HTMLDivElement>(null);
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
    modelKind === "collector_tin" ||
    modelKind === "toolkit_box" ||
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
    showcase.secondaryArtUrl ?? "",
    symbol.url ?? "",
    packCount ?? "",
    previewCardUrls?.join("|") ?? "",
    resolvedCommanderCardUrl ?? "",
    resolvedDropCardUrls?.join("|") ?? "",
    hideInnerBoosterPacks ? "1" : "0",
    diceId ?? "",
  ].join("::");
  // A late result can replace the waiting model. Only its own first
  // rendered frame can start the opening. Never restart an active clip.
  const [started, setStarted] = useState(false);
  const modelReady = started || readyKey === skinKey;
  useEffect(() => {
    if (!isResolved || modelReady) return;
    // If loading fails, hand off directly rather than animate an empty stage.
    const timer = window.setTimeout(() => finishRef.current?.(), READY_FALLBACK_MS);
    return () => window.clearTimeout(timer);
  }, [isResolved, modelReady, skinKey, finishRef]);

  // Animate the actual result elements. Their final layout is also the hit
  // area used by the inspection overlays. Never clone a foil or a WebGL stage.
  useLayoutEffect(() => {
    if (!exiting || landedRef.current) return;
    const list = contentsRef.current;
    const source = modelRef.current?.getBoundingClientRect();
    const viewport = list?.parentElement?.getBoundingClientRect();
    if (!list || !source || !viewport || !list.offsetWidth || !list.animate) {
      finishRef.current?.();
      return;
    }
    const scale = list.getBoundingClientRect().width / list.offsetWidth;
    const visible = [...list.children]
      .map((item) => ({ item, rect: item.getBoundingClientRect() }))
      .filter(({ rect }) => rect.top < viewport.bottom && rect.bottom > viewport.top);
    const animations = [
      list.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, fill: "forwards" }),
    ];
    // A full deck can extend hundreds of rows below the visible window.
    // Only the first screen deals. Everything else is already in place.
    for (const [index, { item, rect }] of visible.entries()) {
      const x = (source.left + source.width / 2 - rect.left - rect.width / 2) / scale;
      const y = (source.top + source.height * .46 - rect.top - rect.height / 2) / scale;
      const tilt = Math.max(-12, Math.min(12, -x * .035));
      animations.push(item.animate([
        { opacity: 0, transform: `translate(${x}px, ${y}px) rotate(${tilt}deg) scale(.46)` },
        { opacity: 1, offset: .38 },
        { opacity: 1, transform: "translate(0, 0) rotate(0) scale(1)" },
      ], {
        delay: Math.min(index, MAX_STAGGER) * STAGGER_MS,
        duration: DEAL_MS,
        easing: "cubic-bezier(.22,.7,.23,1)",
        fill: "backwards",
      }));
    }
    const timer = window.setTimeout(() => {
      if (landedRef.current) return;
      landedRef.current = true;
      latestOnLanded.current();
    }, DEAL_MS + Math.min(Math.max(0, visible.length - 1), MAX_STAGGER) * STAGGER_MS);
    return () => {
      window.clearTimeout(timer);
      animations.forEach((animation) => animation.cancel());
    };
  }, [contentsRef, exiting, finishRef]);

  useEffect(() => {
    if (!isResolved || !modelReady || landedRef.current) return;
    onOpeningStart();
    setStarted(true);
    let rafId = 0;
    let peakTimer: number | null = null;
    const durationMs = modelKind === "booster_pack" ? 1080 : openingMotion[modelKind][0];
    const startMs = performance.now();

    const step = (nowMs: number): void => {
      if (landedRef.current) return;
      const elapsed = nowMs - startMs;
      const t = Math.min(1, elapsed / durationMs);
      setOpenProgress(t);
      if (t < 1) {
        rafId = window.requestAnimationFrame(step);
      } else {
        peakTimer = window.setTimeout(() => {
          if (landedRef.current) return;
          setExiting(true);
        }, PEAK_HOLD_MS);
      }
    };

    rafId = window.requestAnimationFrame(step);
    return () => {
      window.cancelAnimationFrame(rafId);
      if (peakTimer !== null) window.clearTimeout(peakTimer);
    };
  }, [isResolved, modelReady, modelKind, onOpeningStart]);

  return (
    <div
      className={exiting ? s.sealedStageExiting : s.sealedStageHost}
      aria-hidden="true"
    >
      <div ref={modelRef} className={s.sealedStageModel}>
        <SealedProduct3D
          kind={modelKind}
          skin={skin}
          openProgress={openProgress}
          size={640}
          interactive={false}
          opening
          onReady={() => setReadyKey(skinKey)}
        />
      </div>
    </div>
  );
}
