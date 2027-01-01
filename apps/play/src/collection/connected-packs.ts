import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { scryfallImage } from "../data/scryfall-images";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import {
  formatPrintingTreatment,
  parseBorderColor,
} from "../cosmetics/card-foils";
import type {
  SealedRevealMode,
  SealedRevealTree,
} from "@spellwake/application-contracts";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
  type SealedProductLine,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import { useEconomyCommand } from "../data/economy-commands";
import { RejectedIntentError } from "../data/intent-recovery";
import { packOpeningError } from "../lib/friendly-errors";
import type { EconomyJournal } from "../data/economy-recovery";
import { usePackOutcome, usePackProducts } from "../data/economy-queries";
import { useAllSets } from "../market/connected-supply";
import {
  READ_ATTEMPTS,
  useInventoryGap,
  useWholeInventory,
} from "./connected-inventory";
import type {
  Opening,
  OpeningStage,
  OwnedPack,
  PackCard,
  PacksSource,
  SealedGrantItem,
} from "./pack-sources";

const LOAD_FAILED = "Couldn’t load packs.";
const REJECTED = "This pack is no longer available.";
const RESTRICTED = "Pack opening is unavailable.";
const RETRY_PAUSE_MS = 500;

type Target = {
  assetId: string;
  product: string;
  productLine?: SealedProductLine;
  modelKind?: SealedProductModelKind;
  packCount?: number | null;
};
function openingTarget(pack: OwnedPack): Target {
  return {
    assetId: pack.id,
    product: pack.product,
    ...(pack.productLine ? { productLine: pack.productLine } : {}),
    ...(pack.modelKind ? { modelKind: pack.modelKind } : {}),
    ...(pack.packCount !== undefined ? { packCount: pack.packCount } : {}),
  };
}
type Owner = { origin: string; accountId: string };

/** Whether an earlier opening of this pack never got its answer. Reading it sends nothing. */
function hasUnresolvedOpening(owner: Owner, assetId: string): boolean {
  try {
    const raw = window.localStorage.getItem(
      `spellwake.economy-command.v1:${owner.origin}:${owner.accountId}:pack_open:${assetId}`,
    );
    return (
      raw !== null &&
      (JSON.parse(raw) as { state?: string }).state === "unresolved"
    );
  } catch {
    return false;
  }
}

/** Card names, real Scryfall art, and exact 11-shader foil/serial metadata for an opening's printings. */
function useOpeningCards(
  contents: readonly { printingId: string; quantity: string }[] | null,
  revealTree: SealedRevealTree | null | undefined,
  revealMode: SealedRevealMode | null | undefined,
) {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const printingIds = contents?.map((card) => card.printingId) ?? [];
  return useQuery({
    queryKey: [
      "opening-cards",
      owner?.accountId,
      owner?.sessionId,
      printingIds,
      revealTree?.containerSkuKey ?? null,
    ],
    enabled: !!owner && !!services && printingIds.length > 0,
    staleTime: Infinity,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }): Promise<PackCard[]> => {
      if (!owner || !services || !contents)
        throw new Error("Sign in to open packs.");
      const look = async (definitionIds: string[], ids: string[]) => {
        const result = await services.api.catalogue(
          await ownerBearer(services, owner),
          { definitionIds, printingIds: ids },
          signal,
        );
        if (result.status !== "success")
          throw new Error("Cards could not be named.");
        return result.data;
      };
      const printings = new Map<
        string,
        {
          definitionId: string;
          rarity: string;
          finish: string;
          collectorNumber: string | null;
          externalPrintingRef: string | null;
          setCode: string | null;
          promoTypes: readonly string[] | null;
          frameEffects: readonly string[] | null;
          borderColor: string | null;
          layout: string | null;
          squareCorners: boolean;
        }
      >();
      for (let at = 0; at < printingIds.length; at += 100)
        for (const printing of (await look([], printingIds.slice(at, at + 100)))
          .printings)
          printings.set(printing.id, {
            definitionId: printing.definitionId,
            rarity: printing.rarity,
            finish: printing.finish,
            collectorNumber: printing.collectorNumber ?? null,
            externalPrintingRef: printing.externalPrintingRef,
            setCode: printing.set.code?.toUpperCase() ?? null,
            promoTypes:
              printing.promoTypes && printing.promoTypes.length > 0
                ? printing.promoTypes
                : null,
            frameEffects:
              printing.frameEffects && printing.frameEffects.length > 0
                ? printing.frameEffects
                : null,
            borderColor: printing.borderColor ?? null,
            layout: printing.layout ?? null,
            squareCorners: Boolean(printing.squareCorners),
          });
      const definitionIds = [
        ...new Set([...printings.values()].map((p) => p.definitionId)),
      ];
      const names = new Map<string, string>();
      const typeLines = new Map<string, string>();
      for (let at = 0; at < definitionIds.length; at += 100)
        for (const card of (await look(definitionIds.slice(at, at + 100), []))
          .cards) {
          names.set(card.id, card.name);
          if (card.typeLine) typeLines.set(card.id, card.typeLine);
        }

      // Prefer exact pack-ordered revealTree (carrying per-slot finishKind & serialNumber) when present.
      if (revealTree && revealTree.packs.length > 0) {
        const ordered: PackCard[] = [];
        for (const [packIdx, pack] of revealTree.packs.entries()) {
          for (const [cardIdx, slot] of pack.cards.entries()) {
            const printing = printings.get(slot.printingId);
            const name = printing
              ? names.get(printing.definitionId)
              : undefined;
            const typeLine = printing
              ? typeLines.get(printing.definitionId)
              : undefined;
            const setCode = printing?.setCode ?? pack.setCode.toUpperCase();
            const squareCorners =
              Boolean(printing?.squareCorners) ||
              setCode === "CED" ||
              setCode === "CEI";
            const borderColor =
              parseBorderColor(printing?.borderColor) ??
              (squareCorners ? ("gold" as const) : null);
            const rawSlotFinish = (
              slot.finishKind ??
              printing?.finish ??
              "nonfoil"
            )
              .trim()
              .toLowerCase();
            const isRawNonfoil =
              rawSlotFinish === "nonfoil" || rawSlotFinish === "non-foil";
            const promoTypes = !isRawNonfoil ? (printing?.promoTypes ?? null) : null;
            ordered.push({
              key: `${pack.packCode}-${packIdx}-${cardIdx}-${slot.printingId}`,
              name: name ?? "",
              faceUrl: printing?.externalPrintingRef
                ? scryfallImage(printing.externalPrintingRef, "normal")
                : null,
              finish: formatPrintingTreatment({
                finish: slot.finishKind ?? printing?.finish ?? "nonfoil",
                promoTypes: printing?.promoTypes ?? null,
                frameEffects: printing?.frameEffects ?? null,
                borderColor: printing?.borderColor ?? null,
              }),
              setCode: printing?.setCode ?? null,
              collectorNumber: printing?.collectorNumber ?? null,
              reveal: slot.reveal ?? revealMode ?? "mystery",
              ...(promoTypes ? { promoTypes } : {}),
              ...(printing?.layout ? { layout: printing.layout } : {}),
              ...(typeLine ? { typeLine } : {}),
              ...(slot.serialNumber ? { serialNumber: slot.serialNumber } : {}),
              ...(squareCorners ? { squareCorners: true } : {}),
              ...(borderColor ? { borderColor } : {}),
            });
          }
        }
        return ordered;
      }

      // Duplicates arrive as separate cards, never as a count.
      // Order in authentic booster progression: Commons -> Uncommons -> Rare/Mythic -> Special -> Foil.
      const rarityRank = (rarity: string | undefined): number => {
        switch ((rarity ?? "").trim().toLowerCase()) {
          case "common":
            return 0;
          case "uncommon":
            return 1;
          case "rare":
            return 2;
          case "mythic":
            return 3;
          case "special":
          case "bonus":
            return 4;
          default:
            return 0;
        }
      };
      const ranked = contents.flatMap((card) => {
        const printing = printings.get(card.printingId);
        const name = printing ? names.get(printing.definitionId) : undefined;
        const squareCorners =
          Boolean(printing?.squareCorners) ||
          printing?.setCode === "CED" ||
          printing?.setCode === "CEI";
        const borderColor =
          parseBorderColor(printing?.borderColor) ??
          (squareCorners ? ("gold" as const) : null);
        const rawFinish = (printing?.finish ?? "nonfoil").trim().toLowerCase();
        const isRawNonfoil =
          rawFinish === "nonfoil" || rawFinish === "non-foil";
        const promoTypes = !isRawNonfoil ? (printing?.promoTypes ?? null) : null;
        const slotRank = rarityRank(printing?.rarity) + (isRawNonfoil ? 0 : 10);
        const collectorNum = Number.parseInt(
          printing?.collectorNumber ?? "",
          10,
        );
        const sortCollector = Number.isFinite(collectorNum)
          ? collectorNum
          : Number.MAX_SAFE_INTEGER;
        return Array.from({ length: Number(card.quantity) }, (_, copy) => ({
          slotRank,
          sortCollector,
          card: {
            key: `${card.printingId}-${copy}`,
            name: name ?? "",
            faceUrl: printing?.externalPrintingRef
              ? scryfallImage(printing.externalPrintingRef, "normal")
              : null,
            finish: formatPrintingTreatment({
              finish: printing?.finish ?? "nonfoil",
              promoTypes: printing?.promoTypes ?? null,
              frameEffects: printing?.frameEffects ?? null,
              borderColor: printing?.borderColor ?? null,
            }),
            setCode: printing?.setCode ?? null,
            collectorNumber: printing?.collectorNumber ?? null,
            reveal: revealMode ?? "mystery",
            ...(promoTypes ? { promoTypes } : {}),
            ...(printing?.layout ? { layout: printing.layout } : {}),
            ...(printing && typeLines.get(printing.definitionId)
              ? { typeLine: typeLines.get(printing.definitionId) ?? null }
              : {}),
            ...(squareCorners ? { squareCorners: true } : {}),
            ...(borderColor ? { borderColor } : {}),
          } satisfies PackCard,
        }));
      });
      ranked.sort(
        (a, b) =>
          a.slotRank - b.slotRank ||
          a.sortCollector - b.sortCollector ||
          a.card.name.localeCompare(b.card.name),
      );
      return ranked.map((entry) => entry.card);
    },
  });
}

/**
 * The account's packs and one opening at a time. An opening is sent once,
 * under the existing journaled economy command. If its outcome is unknown the
 * stage stays open and only Check opening asks about that same attempt; a
 * reload restores that state without sending anything. The catalogue has no
 * pack artwork, so wrappers are drawn in code, and no card artwork, so the
 * opened cards show quiet frames with their names.
 */
export function useConnectedPacks(): PacksSource {
  const gap = useInventoryGap();
  const inventory = useWholeInventory();
  const products = usePackProducts();
  const { state, services } = useAccount();
  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const owner = useMemo(
    () =>
      session && services
        ? { origin: services.api.origin, accountId: session.accountId }
        : null,
    [session?.accountId, services],
  );
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } =
    products;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);

  const [target, setTarget] = useState<Target | null>(null);
  const [stage, setStage] = useState<OpeningStage | null>(null);
  const [outcomeId, setOutcomeId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [isLoadNoticeDismissed, setIsLoadNoticeDismissed] = useState(false);
  const [wantsSubmit, setWantsSubmit] = useState(false);
  const outcomeTries = useRef(0);
  const command = useEconomyCommand(
    target ? { kind: "pack_open", targetId: target.assetId } : null,
  );
  const outcome = usePackOutcome(outcomeId, outcomeId !== null);
  const contents = outcome.data?.outcome.contents ?? null;
  const revealTree = outcome.data?.outcome.revealTree ?? null;
  const revealMode = outcome.data?.outcome.revealMode ?? null;
  const rawSealedGrants = outcome.data?.outcome.sealedGrants ?? null;
  const opened = useOpeningCards(contents, revealTree, revealMode);

  const sets = useAllSets();
  const setByCodeMap = useMemo(() => {
    const byCode = new Map<
      string,
      { name: string; code: string | null; keyArtUrl: string | null }
    >();
    for (const page of sets.data?.pages ?? []) {
      for (const entry of page.items) {
        if (entry.code) {
          byCode.set(entry.code.toUpperCase(), {
            name: entry.name,
            code: entry.code ?? null,
            keyArtUrl: entry.keyArtUrl ?? null,
          });
        }
      }
    }
    return byCode;
  }, [sets.data]);

  const sealedGrants = useMemo((): readonly SealedGrantItem[] | null => {
    if (!rawSealedGrants || rawSealedGrants.length === 0) return null;
    return rawSealedGrants.map((grant, idx) => {
      const code = grant.setCode?.toUpperCase() ?? null;
      const setMeta = code ? setByCodeMap.get(code) : undefined;
      return {
        key: `${grant.skuKey}-${idx}`,
        sealedProductId: grant.sealedProductId ?? null,
        inventoryAssetId: grant.inventoryAssetId ?? null,
        skuKey: grant.skuKey,
        title: grant.title,
        setCode: code ?? setMeta?.code ?? null,
        setName: setMeta?.name ?? code ?? "",
        keyArtUrl: setMeta?.keyArtUrl ?? null,
        productLine: grant.productLine as SealedProductLine,
        modelKind: grant.physicalModelKind as SealedProductModelKind,
        packCount: grant.packCount ?? null,
        quantity: Number(grant.quantity),
      };
    });
  }, [rawSealedGrants, setByCodeMap]);

  const packs = useMemo((): OwnedPack[] => {
    const setById = new Map<
      string,
      { code: string | null; keyArtUrl: string | null }
    >();
    const setByName = new Map<
      string,
      { code: string | null; keyArtUrl: string | null }
    >();
    for (const page of sets.data?.pages ?? []) {
      for (const entry of page.items) {
        const meta = {
          code: entry.code ?? null,
          keyArtUrl: entry.keyArtUrl ?? null,
        };
        setById.set(entry.id, meta);
        setByName.set(entry.name.toLowerCase(), meta);
      }
    }
    const named = new Map(
      (products.data?.pages ?? []).flatMap((page) =>
        page.items.map((product) => [product.id, product] as const),
      ),
    );
    return inventory.pages.flatMap((items) =>
      items.flatMap((item): OwnedPack[] => {
        if (item.asset.kind === "sealed_product") {
          const code = item.asset.setCode?.toUpperCase() ?? null;
          const setMeta = code ? setByCodeMap.get(code) : undefined;
          const title = item.asset.title ?? "";
          const productLine =
            (item.asset.productLine as SealedProductLine | undefined) ??
            classifyMtgjsonProductLine(undefined, undefined, title);
          const modelKind =
            (item.asset.physicalModelKind as SealedProductModelKind | undefined) ??
            resolveSealedModelKind(productLine, title);
          return [
            {
              id: item.id,
              setName: setMeta?.name ?? code ?? "",
              product: title,
              setCode: code ?? setMeta?.code ?? null,
              keyArtUrl: setMeta?.keyArtUrl ?? null,
              productLine,
              modelKind,
              owned: Number(item.owned),
              held: Number(item.held),
              available: Number(item.available),
            },
          ];
        }
        if (item.asset.kind !== "pack") return [];
        const product = named.get(item.asset.recipeId);
        const setMeta = product
          ? (setById.get(product.setId) ??
            setByName.get(product.setName.toLowerCase()))
          : undefined;
        const title = product?.name ?? "";
        const productLine = classifyMtgjsonProductLine(
          undefined,
          undefined,
          title,
        );
        return [
          {
            id: item.id,
            setName: product?.setName ?? "",
            product: title,
            setCode: product?.setCode ?? setMeta?.code ?? null,
            keyArtUrl: product?.keyArtUrl ?? setMeta?.keyArtUrl ?? null,
            productLine,
            modelKind: resolveSealedModelKind(productLine, title),
            owned: Number(item.owned),
            held: Number(item.held),
            available: Number(item.available),
          },
        ];
      }),
    );
  }, [inventory.pages, products.data, sets.data, setByCodeMap]);

  const close = useCallback((message: string | null) => {
    setTarget(null);
    setStage(null);
    setOutcomeId(null);
    setWantsSubmit(false);
    if (message) setNotice(message);
  }, []);
  /** Where an answered attempt leads: its cards, a closed stage, or Check opening. */
  const settle = useCallback(
    (journal: EconomyJournal | null) => {
      if (journal?.state === "accepted") {
        outcomeTries.current = 0;
        setOutcomeId(journal.ack.resourceId);
        setStage("loading");
      } else if (journal?.state === "rejected") {
        const errors = journal.errors;
        if ("account" in errors) close(RESTRICTED);
        else if ("pack" in errors) close(packOpeningError(errors.pack));
        else if ("assets" in errors || "inventory" in errors) close(REJECTED);
        else close("Couldn’t open pack. Try again.");
      } else setStage("unconfirmed");
    },
    [close],
  );
  const openingFailed = useCallback(
    (error: Error) => {
      if (error instanceof RejectedIntentError) {
        close(packOpeningError(error.message));
      } else {
        setStage("unconfirmed");
      }
    },
    [close],
  );

  // A reload restores an opening that never got its answer, and sends nothing.
  useEffect(() => {
    if (!owner || target) return;
    const waiting = packs.find((pack) => hasUnresolvedOpening(owner, pack.id));
    if (waiting) {
      setTarget(openingTarget(waiting));
      setStage("unconfirmed");
    }
  }, [owner, packs, target]);

  // The first attempt is sent once its pack's journal is in hand.
  const { journal, run } = command;
  useEffect(() => {
    if (!wantsSubmit || !target) return;
    setWantsSubmit(false);
    if (journal.status === "unavailable") return close(RESTRICTED);
    const prior = journal.status === "saved" ? journal.value : null;
    // An earlier attempt for this pack is still unanswered: it is settled first.
    if (prior?.state === "unresolved") return setStage("unconfirmed");
    run.mutate(
      {
        type: "submit",
        expected: prior,
        draft: {
          kind: "pack_open",
          command: {
            requestId: crypto.randomUUID(),
            inventoryAssetId: target.assetId,
          },
        },
      },
      { onSuccess: settle, onError: openingFailed },
    );
  }, [wantsSubmit, target, journal, run, settle, openingFailed, close]);

  // The opening's committed receipt, read again up to three tries in all.
  const {
    isError: outcomeFailed,
    errorUpdatedAt: outcomeErrorUpdatedAt,
    refetch: refetchOutcome,
  } = outcome;
  useEffect(() => {
    if (!outcomeFailed) return;
    if (outcomeTries.current + 1 >= READ_ATTEMPTS) {
      setStage("unconfirmed");
      return;
    }
    const timer = window.setTimeout(() => {
      outcomeTries.current += 1;
      void refetchOutcome();
    }, RETRY_PAUSE_MS);
    return () => window.clearTimeout(timer);
  }, [outcomeFailed, outcomeErrorUpdatedAt, refetchOutcome]);
  const hasResolvedGrantsOnly =
    contents !== null &&
    contents.length === 0 &&
    sealedGrants !== null &&
    sealedGrants.length > 0;
  useEffect(() => {
    if ((opened.data || hasResolvedGrantsOnly) && stage === "loading") {
      setStage("opened");
    }
    if (opened.isError && stage === "loading") setStage("unconfirmed");
  }, [opened.data, opened.isError, hasResolvedGrantsOnly, stage]);

  const checkOpening = useCallback(() => {
    if (outcomeId) {
      // The opening was accepted: only its receipt is read again.
      outcomeTries.current = 0;
      setStage("loading");
      void refetchOutcome();
      void opened.refetch();
      return;
    }
    if (journal.status !== "saved" || journal.value.state !== "unresolved") {
      settle(journal.status === "saved" ? journal.value : null);
      if (journal.status !== "saved") close(RESTRICTED);
      return;
    }
    setStage("checking");
    run.mutate(
      { type: "recover", expected: journal.value },
      { onSuccess: settle, onError: openingFailed },
    );
  }, [outcomeId, journal, run, settle, openingFailed, close, refetchOutcome, opened]);

  const opening: Opening | null =
    target && stage
      ? {
          packId: target.assetId,
          product: target.product,
          ...(target.productLine ? { productLine: target.productLine } : {}),
          ...(target.modelKind ? { modelKind: target.modelKind } : {}),
          ...(target.packCount !== undefined
            ? { packCount: target.packCount }
            : {}),
          stage,
          cards:
            stage === "opened"
              ? (opened.data ?? (hasResolvedGrantsOnly ? [] : null))
              : null,
          sealedGrants: stage === "opened" ? sealedGrants : null,
        }
      : null;

  const hydratedAccountRef = useRef<string | null>(null);
  const currentOwnerKey = session?.accountId ?? null;
  if (gap) {
    hydratedAccountRef.current = null;
    return { status: gap };
  }
  const hasHydrated =
    currentOwnerKey !== null && hydratedAccountRef.current === currentOwnerKey;
  const hasPackItems = inventory.pages.some((items) =>
    items.some(
      (item) =>
        item.asset.kind === "pack" || item.asset.kind === "sealed_product",
    ),
  );
  const productsLoading =
    products.isPending ||
    (products.hasNextPage && !products.isFetchNextPageError);
  const setsLoading =
    sets.isPending || (sets.hasNextPage && !sets.isFetchNextPageError);
  // Hold the loading skeleton until all initial inventory pages resolve so
  // packs don't trickle in 2 -> 6 -> 12, but never bounce back to loading
  // after initial hydration or during an active pack opening.
  if (
    !hasHydrated &&
    target === null &&
    (inventory.isPending ||
      inventory.isAppending ||
      (hasPackItems && (productsLoading || setsLoading)))
  ) {
    return { status: "loading" };
  }
  if (currentOwnerKey !== null) {
    hydratedAccountRef.current = currentOwnerKey;
  }
  const isUnread = inventory.isExhausted && inventory.pages.length === 0;
  return {
    status: "ready",
    packs,
    isAppending: inventory.isAppending,
    isUnread,
    notice:
      notice ??
      (inventory.isExhausted && !isLoadNoticeDismissed ? LOAD_FAILED : null),
    dismissNotice: () => {
      if (notice) setNotice(null);
      else setIsLoadNoticeDismissed(true);
    },
    canOpen: session?.state === "active",
    opening,
    open: (packId) => {
      const pack = packs.find((candidate) => candidate.id === packId);
      // Open another starts from a resolved opening; anything unresolved blocks a new one.
      if (!pack || pack.available < 1 || (target && stage !== "opened")) return;
      setOutcomeId(null);
      setTarget(openingTarget(pack));
      setStage("opening");
      setWantsSubmit(true);
    },
    checkOpening,
    closeOpening: () => {
      if (stage === "opened") close(null);
    },
  };
}
