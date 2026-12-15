import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useQuery } from "@tanstack/react-query";
import {
  defaultFinishForProductLine,
  defaultPackThicknessForProductLine,
  renderSealedProductStill,
  type SealedProductLine,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "@spellwake/sealed-products";
import { inferPackTier, localPrintFonts } from "@spellwake/booster-pack";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { stripLeadingSetName } from "../../data/sealed-product-name";
import { paletteFor } from "./pack-palette";
import { useSetShowcaseArt, useSetSymbol } from "./pack-assets";
import {
  fetchServerSealedStill,
  hashStillSignatureHex,
  makeSealedStillCacheKey,
  readPersistedSealedStill,
  uploadServerSealedStill,
  writePersistedSealedStill,
} from "./sealed-still-cache";

const STILL_SIZE = 240;

function hexToInt(hex: string, fallback: number): number {
  const clean = hex.trim().replace(/^#/, "").slice(0, 6);
  if (clean.length !== 6) return fallback;
  const parsed = Number.parseInt(clean, 16);
  return Number.isFinite(parsed) ? parsed : fallback;
}

export function buildSealedProductSkin(options: {
  setCode: string;
  setName: string;
  title: string;
  productLine: SealedProductLine;
  symbolUrl: string | null;
  artUrl?: string | null;
  secondaryArtUrl?: string | null;
  commanderCardUrl?: string | null;
  revealedCardUrls?: readonly string[];
  dropCardUrls?: readonly string[];
  packCount?: number | null;
  hideInnerBoosterPacks?: boolean;
  diceId?: string | null;
}): SealedProductSkin {
  const {
    setCode,
    setName,
    title,
    productLine,
    symbolUrl,
    artUrl,
    secondaryArtUrl,
    commanderCardUrl,
    dropCardUrls,
    packCount,
    hideInnerBoosterPacks,
    diceId,
  } = options;
  const palette = paletteFor(setName);
  const cleanProductLabel = stripLeadingSetName(setName, title).trim();
  const packTier = setCode.toLowerCase() === "3ed"
    ? "vintage"
    : inferPackTier(cleanProductLabel || productLine.replaceAll("_", " "));
  const retailBadge =
    cleanProductLabel.length > 0 && cleanProductLabel.toLowerCase() !== setName.trim().toLowerCase()
      ? cleanProductLabel.toUpperCase()
      : productLine.replaceAll("_", " ").toUpperCase();
  return {
    setCode: setCode.toUpperCase(),
    title: setName,
    primaryColor: hexToInt(palette.hue, 0x162442),
    accentColor: hexToInt(palette.glow, 0xe2c489),
    trimColor: hexToInt(palette.deep, 0x0b101d),
    finish: defaultFinishForProductLine(productLine),
    artUrl: artUrl ?? null,
    ...(secondaryArtUrl ? { secondaryArtUrl } : {}),
    ...(commanderCardUrl ? { commanderCardUrl } : {}),
    ...(dropCardUrls && dropCardUrls.length > 0 ? { dropCardUrls } : {}),
    symbolUrl,
    ...(options.revealedCardUrls?.length ? { revealedCardUrls: options.revealedCardUrls } : {}),
    packTier,
    ...(productLine.includes("booster")
      ? { packThickness: defaultPackThicknessForProductLine(productLine) }
      : {}),
    ...(packCount ? { packCount } : {}),
    ...(hideInnerBoosterPacks ? { hideInnerBoosterPacks: true } : {}),
    ...(diceId ? { diceId } : {}),
    retailBadgeOverride: retailBadge,
  };
}

/**
 * Glitch-free, viewport-lazy 3D still renderer for all 16 sealed Magic product-line
 * models. Only renders once the card nears the viewport, uses each set's unique
 * palette + real Scryfall key art, and yields between WebGL jobs so the UI stays 60fps.
 */
export function SealedProductStill({
  setCode,
  setName,
  title,
  productLine,
  modelKind,
  artUrl,
  packCount,
  soldOut = false,
  eager = false,
  fillHeight = false,
  onReady,
  className,
}: {
  setCode: string;
  setName: string;
  title: string;
  productLine: SealedProductLine;
  modelKind: SealedProductModelKind;
  artUrl?: string | null;
  packCount?: number | null;
  soldOut?: boolean;
  /** Skip IntersectionObserver delay for above-the-fold tiles so cached stills paint on frame 1. */
  eager?: boolean;
  /** Size the 1:1 square canvas to match the host height (ideal for portrait booster slots with transparent side margins). */
  fillHeight?: boolean;
  /** Fires once the still finishes decoding (or settles in error) for atomic first-fold reveal. */
  onReady?: (() => void) | undefined;
  className?: string;
}): ReactElement {
  const hostRef = useRef<HTMLSpanElement>(null);
  const [inView, setInView] = useState(eager);
  const { state: accountState, services } = useAccount();
  const activeOwner =
    accountState.status === "ready" &&
    accountState.session.state === "active"
      ? accountState.session
      : null;
  const apiOrigin = services?.api.origin ?? "";

  useEffect(() => {
    if (eager) setInView(true);
  }, [eager]);

  useEffect(() => {
    const el = hostRef.current;
    if (!el || inView) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setInView(true);
          observer.disconnect();
        }
      },
      { rootMargin: "220px 0px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, [inView]);

  const symbol = useSetSymbol(setCode, setName);
  const resolvedCode = symbol.code ?? setCode;
  const needsShowcase = !(modelKind === "booster_pack" && Boolean(artUrl));
  const showcase = useSetShowcaseArt(resolvedCode, inView && needsShowcase);
  const resolvedArtUrl = artUrl ?? showcase.artUrl;
  // Closed-box grid stills (`openProgress = 0`) never show interior dice, so
  // omit user-equipped `diceId` to maximize shared server cache hits.
  const stillKey = [
    "sealed-product-still-v8-press",
    localPrintFonts ? "study" : "release",
    modelKind,
    productLine,
    resolvedCode.toUpperCase(),
    setName,
    title,
    resolvedArtUrl ?? null,
    showcase.secondaryArtUrl ?? null,
    showcase.commanderCardUrl ?? null,
    showcase.dropCardUrls.join("|"),
    symbol.url,
    packCount ?? null,
    null,
    STILL_SIZE,
  ] as const;
  const persistedKey = makeSealedStillCacheKey(stillKey);

  const still = useQuery({
    queryKey: stillKey,
    enabled:
      inView && symbol.isSettled && (!needsShowcase || showcase.isSettled),
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
    queryFn: async ({ signal }) => {
      const cachedBitmap = await readPersistedSealedStill(persistedKey, signal);
      if (cachedBitmap) return cachedBitmap;

      const stillKeyHex = apiOrigin && !localPrintFonts
        ? await hashStillSignatureHex(persistedKey)
        : null;
      if (apiOrigin && stillKeyHex) {
        const serverBitmap = await fetchServerSealedStill(
          apiOrigin,
          persistedKey,
          stillKeyHex,
          signal,
        );
        if (serverBitmap) return serverBitmap;
      }

      if (signal?.aborted) {
        throw typeof DOMException !== "undefined"
          ? new DOMException("Sealed product still render aborted.", "AbortError")
          : new Error("Sealed product still render aborted.");
      }
      const rendered = await renderSealedProductStill(
        modelKind,
        buildSealedProductSkin({
          setCode: resolvedCode,
          setName,
          title,
          productLine,
          symbolUrl: symbol.url,
          artUrl: resolvedArtUrl,
          secondaryArtUrl: showcase.secondaryArtUrl,
          commanderCardUrl: showcase.commanderCardUrl,
          dropCardUrls: showcase.dropCardUrls,
          packCount: packCount ?? null,
        }),
        0,
        STILL_SIZE,
        {
          signal,
          priority: eager ? "high" : "normal",
        },
      );
      void writePersistedSealedStill(persistedKey, rendered).then(
        async (blob) => {
          if (!blob || !apiOrigin || !stillKeyHex || !activeOwner || !services) {
            return;
          }
          try {
            const bearer = await ownerBearer(services, activeOwner);
            await uploadServerSealedStill(apiOrigin, bearer, stillKeyHex, blob);
          } catch {
            // Ignore transient auth/network error during best-effort cache upload.
          }
        },
      );
      return rendered;
    },
  });

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const bitmap = still.data ?? null;
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;
  const notifiedKeyRef = useRef<string | null>(null);

  useEffect(() => {
    if (!onReadyRef.current || notifiedKeyRef.current === persistedKey) return;
    if (bitmap || still.isError) {
      notifiedKeyRef.current = persistedKey;
      onReadyRef.current();
    }
  }, [bitmap, still.isError, persistedKey, onReady]);

  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx || !bitmap) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(bitmap, 0, 0);
  }, [bitmap]);

  return (
    <span
      ref={hostRef}
      className={className}
      data-ready={bitmap ? "true" : "false"}
      data-sold-out={soldOut ? "true" : "false"}
      aria-hidden="true"
      style={{
        width: "100%",
        height: "100%",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      {bitmap ? (
        <canvas
          ref={canvasRef}
          width={bitmap.width}
          height={bitmap.height}
          style={{
            ...(fillHeight
              ? {
                  height: "100%",
                  width: "auto",
                  aspectRatio: `${bitmap.width} / ${bitmap.height}`,
                  flexShrink: 0,
                }
              : {
                  width: "100%",
                  height: "100%",
                  objectFit: "contain",
                }),
            display: "block",
            filter: soldOut ? "grayscale(1) contrast(0.92)" : undefined,
            opacity: soldOut ? 0.56 : 1,
            transition: "opacity 180ms ease",
          }}
        />
      ) : (
        <span
          style={{
            height: modelKind === "booster_pack" ? "86%" : "72%",
            width: "auto",
            aspectRatio: modelKind === "booster_pack" ? "63 / 108" : "4 / 3",
            maxWidth: "88%",
            maxHeight: "90%",
            borderRadius: "6px",
            background:
              "linear-gradient(160deg, rgba(255,255,255,0.06) 0%, rgba(255,255,255,0.02) 100%)",
            border: "1px solid rgba(255,255,255,0.09)",
            display: "grid",
            placeItems: "center",
            flexShrink: 0,
          }}
        >
          {symbol.url ? (
            <span
              style={{
                width: "18px",
                height: "18px",
                display: "block",
                backgroundColor: soldOut
                  ? "rgba(246, 242, 232, 0.22)"
                  : "rgba(226, 196, 137, 0.32)",
                maskImage: `url("${symbol.url}")`,
                WebkitMaskImage: `url("${symbol.url}")`,
                maskSize: "contain",
                WebkitMaskSize: "contain",
                maskRepeat: "no-repeat",
                WebkitMaskRepeat: "no-repeat",
                maskPosition: "center",
                WebkitMaskPosition: "center",
              }}
            />
          ) : null}
        </span>
      )}
    </span>
  );
}
