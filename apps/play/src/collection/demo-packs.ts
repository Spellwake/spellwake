import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  UNIVERSAL_SEALED_CATALOG,
  UNIVERSAL_SEALED_CATALOG_LIST,
  loadLiveMtgjsonSetCatalog,
  openSealedProduct,
  type SealedProductDefinition,
} from "@spellwake/sealed-products";
import { useBuilderCatalogue } from "../data/builder-catalogue";
import { useDemoCollection, type DemoCollection } from "./demo-collection";
import { useDemoListingHolds } from "../market/demo-market-store";
import { FOIL_FINISH_SPECS } from "../cosmetics/card-foils";
import type { Opening, PackCard, PacksSource } from "./pack-sources";

/** How long the preview takes to display cards after collation completes. */
const CONTENTS_MS = 450;

/** Takes one pack away and adds its cards to the preview collection. */
function applyOpening(
  collection: DemoCollection,
  packId: string,
  names: readonly { name: string; foil: boolean }[],
): DemoCollection {
  const cards = { ...collection.cards };
  for (const { name, foil } of names) {
    const held = cards[name] ?? { nonfoil: 0, foil: 0 };
    cards[name] = foil
      ? { ...held, foil: held.foil + 1 }
      : { ...held, nonfoil: held.nonfoil + 1 };
  }
  return {
    ...collection,
    cards,
    packs: collection.packs
      .map((pack) =>
        pack.id === packId ? { ...pack, owned: pack.owned - 1 } : pack,
      )
      .filter((pack) => pack.owned > 0),
  };
}

function matchCatalogSku(
  catalog: ReadonlyMap<string, SealedProductDefinition>,
  preferredSku: string | null,
  productName: string,
  setCode: string,
): string | null {
  if (preferredSku && catalog.has(preferredSku)) return preferredSku;
  const lowerName = productName.toLowerCase();
  const byTitle = [...catalog.values()].find(
    (d) => d.title.toLowerCase() === lowerName,
  );
  if (byTitle) return byTitle.skuKey;
  const wantCollector = lowerName.includes("collector");
  const wantDraft = lowerName.includes("draft");
  const wantSet = lowerName.includes("set booster");
  const byLine = [...catalog.values()].find((d) => {
    if (d.setCode.toUpperCase() !== setCode.toUpperCase()) return false;
    if (wantCollector) return d.productLine === "collector_booster";
    if (wantDraft) return d.productLine === "draft_booster";
    if (wantSet) return d.productLine === "set_booster";
    return d.productLine === "play_booster" || d.productLine === "draft_booster";
  });
  if (byLine) return byLine.skuKey;
  const anyForSet = [...catalog.values()].find(
    (d) => d.setCode.toUpperCase() === setCode.toUpperCase() && !d.isContainer,
  );
  return anyForSet?.skuKey ?? [...catalog.keys()][0] ?? null;
}

/**
 * The local preview of Packs. Every pack opening ALWAYS loads the exact set's
 * live MTGJSON v5 collation & printings first, falling back to the built-in
 * showcase catalog only if offline or unavailable. Cards carry exact set
 * printings and era-authentic foil finishes. Nothing reaches an account.
 */
export function useDemoPacks(): PacksSource {
  const { catalogue, hasFailed } = useBuilderCatalogue();
  const [collection, update] = useDemoCollection();
  const holds = useDemoListingHolds();
  const [opening, setOpening] = useState<Opening | null>(null);
  const timers = useRef<number[]>([]);
  useEffect(
    () => () => {
      for (const timer of timers.current) window.clearTimeout(timer);
    },
    [],
  );
  const later = useCallback((ms: number, run: () => void) => {
    timers.current.push(window.setTimeout(run, ms));
  }, []);

  const open = useCallback(
    (packId: string) => {
      const pack = collection.packs.find(
        (candidate) => candidate.id === packId,
      );
      const listed = holds[packId] ?? 0;
      if (!pack || pack.owned - pack.held - listed < 1) return;
      setOpening({
        packId,
        product: pack.product,
        stage: "opening",
        cards: null,
      });

      const vaultSku = pack.id.startsWith("vault-")
        ? pack.id.slice("vault-".length)
        : null;

      void (async () => {
        try {
          let activeCat: ReadonlyMap<string, SealedProductDefinition> | null =
            null;
          let resolvedSku: string | null = null;
          try {
            const live = await loadLiveMtgjsonSetCatalog(pack.setCode);
            const matched = matchCatalogSku(
              live,
              vaultSku,
              pack.product,
              pack.setCode,
            );
            if (matched && live.has(matched)) {
              activeCat = live;
              resolvedSku = matched;
            }
          } catch {
            // Offline or set unavailable on MTGJSON CDN; try built-in showcase below.
          }

          if (!activeCat || !resolvedSku) {
            const fallback = matchCatalogSku(
              UNIVERSAL_SEALED_CATALOG,
              vaultSku,
              pack.product,
              pack.setCode,
            );
            const fallbackDef = fallback
              ? UNIVERSAL_SEALED_CATALOG.get(fallback)
              : UNIVERSAL_SEALED_CATALOG_LIST.find(
                  (d) =>
                    d.setCode.toUpperCase() === pack.setCode.toUpperCase() &&
                    !d.isContainer,
                );
            if (fallbackDef) {
              activeCat = UNIVERSAL_SEALED_CATALOG;
              resolvedSku = fallbackDef.skuKey;
            }
          }

          if (!activeCat || !resolvedSku) {
            setOpening(null);
            return;
          }

          const opened = openSealedProduct(activeCat, resolvedSku, {
            mode: "open_all",
          });
          const allCards = opened.packs.flatMap((p) => p.cards);
          update((current) =>
            applyOpening(
              current,
              packId,
              allCards.map((c) => ({
                name: c.name,
                foil: c.finishKind !== "nonfoil",
              })),
            ),
          );
          setOpening((current) => current && { ...current, stage: "loading" });
          later(CONTENTS_MS, () => {
            const revealedCards: PackCard[] = allCards
              .slice(0, 120)
              .map((c, index) => ({
                key: `${opened.receiptId}-${index}-${c.printingId}`,
                name: c.name,
                faceUrl: c.faceUrl,
                finish: FOIL_FINISH_SPECS[c.finishKind].label,
                promoTypes: c.promoTypes,
                ...(c.neonColor ? { neonColor: c.neonColor } : {}),
                ...(c.patternKind ? { patternKind: c.patternKind } : {}),
                ...(c.serialNumber ? { serialNumber: c.serialNumber } : {}),
                borderColor: c.borderColor,
                squareCorners: c.squareCorners,
              }));
            setOpening(
              (current) =>
                current && {
                  ...current,
                  stage: "opened",
                  cards: revealedCards,
                },
            );
          });
        } catch {
          setOpening(null);
        }
      })();
    },
    [collection.packs, update, later, holds],
  );

  return useMemo((): PacksSource => {
    if (!catalogue && !hasFailed) return { status: "loading" };
    return {
      status: "ready",
      packs: collection.packs.map((pack) => ({
        id: pack.id,
        setName: pack.setName,
        product: pack.product,
        setCode: pack.setCode,
        owned: pack.owned,
        held: pack.held,
        // Packs your preview market listings hold are owned but cannot be opened.
        available: Math.max(0, pack.owned - pack.held - (holds[pack.id] ?? 0)),
      })),
      isAppending: false,
      isUnread: false,
      notice: null,
      dismissNotice: () => undefined,
      canOpen: true,
      opening,
      open,
      checkOpening: () => undefined,
      closeOpening: () => setOpening(null),
    };
  }, [catalogue, hasFailed, collection.packs, opening, open, holds]);
}
