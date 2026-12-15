import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import { isUnlimitedBasicLandPrinting } from "@spellwake/application-contracts";
import { SelectMenu } from "@spellwake/ui";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { scryfallImage } from "../data/scryfall-images";
import { useWholeInventory } from "../collection/connected-inventory";
import {
  formatPrintingTreatment,
  visibleFinishLabel,
} from "../cosmetics/card-foils";
import { SetBadge } from "./SetBadge";

export type PrintingChoice = {
  printingId: string;
  faceUrl: string | null;
  finish: string;
  promoTypes: readonly string[] | null;
  setCode: string | null;
  layout?: string | null;
  setName: string | null;
  collectorNumber: string | null;
  ownedCopies: number | null;
};

/**
 * Shared compact printing + finish/treatment picker for Deck Builder and Cube
 * Builder inspectors. Displays each printing with its official Scryfall set
 * symbol, set name, and finish/treatment (e.g. "Foundations · Extended Art Foil").
 */
export function PrintingPicker({
  definitionId,
  selectedPrintingId,
  currentFaceUrl,
  mode,
  ownedByPrinting: externalOwnedByPrinting,
  onSelect,
  onResolveActive,
}: {
  definitionId: string | null | undefined;
  selectedPrintingId: string | null | undefined;
  /** Currently rendered face URL, used as a tie-breaker when selectedPrintingId is null. */
  currentFaceUrl?: string | null;
  mode: "collection" | "open";
  /** Optional precomputed owned-copy map from the host builder to avoid duplicate inventory scans. */
  ownedByPrinting?: ReadonlyMap<string, number> | undefined;
  onSelect: (choice: PrintingChoice, allChoices: readonly PrintingChoice[]) => void;
  /** Optional callback invoked when the currently selected printing resolves from the catalogue. */
  onResolveActive?: (
    choice: PrintingChoice | null,
    allChoices: readonly PrintingChoice[],
  ) => void;
}): ReactElement | null {
  const { state, services } = useAccount();
  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const inventory = useWholeInventory(
    mode === "collection" && !externalOwnedByPrinting,
  );
  const ownedByPrinting = useMemo(() => {
    if (externalOwnedByPrinting) return externalOwnedByPrinting;
    const counts = new Map<string, number>();
    if (mode !== "collection") return counts;
    for (const page of inventory.pages) {
      for (const item of page) {
        if (item.asset.kind !== "card") continue;
        const available = Number(item.available);
        if (Number.isSafeInteger(available) && available > 0) {
          counts.set(
            item.asset.printingId,
            (counts.get(item.asset.printingId) ?? 0) + available,
          );
        }
      }
    }
    return counts;
  }, [externalOwnedByPrinting, mode, inventory.pages]);

  const [needsDeepFetch, setNeedsDeepFetch] = useState(false);

  useEffect(() => {
    setNeedsDeepFetch(false);
  }, [definitionId, mode]);

  const fetchAllPages = mode === "collection" || needsDeepFetch;

  const query = useQuery({
    queryKey: [
      "card-printings-picker",
      definitionId ?? null,
      fetchAllPages ? "all" : "capped",
    ],
    enabled: Boolean(definitionId && session && services),
    staleTime: 1000 * 60 * 10,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!definitionId || !session || !services) {
        return { items: [], hasMore: false };
      }
      const bearer = await ownerBearer(services, session);
      const all = [];
      let after: string | null = null;
      let hasMore = false;
      // Open mode fetches up to 6 pages (300 printings) by default so inspecting
      // high-reprint cards never triggers 40 sequential HTTP requests while
      // arrowing. Collection mode (and open-mode entries whose selectedPrintingId
      // lives past page 6) fetches up to 40 pages so owned/selected printings
      // are never truncated.
      const maxPages = fetchAllPages ? 40 : 6;
      for (let page = 0; page < maxPages; page++) {
        const res = await services.api.printings(
          bearer,
          definitionId,
          after,
          signal,
        );
        if (res.status !== "success") break;
        all.push(...res.data.items);
        if (!res.data.nextCursor) {
          hasMore = false;
          break;
        }
        hasMore = true;
        after = res.data.nextCursor;
      }
      return { items: all, hasMore };
    },
  });

  useEffect(() => {
    if (
      !fetchAllPages &&
      selectedPrintingId &&
      query.isSuccess &&
      query.data.hasMore &&
      !query.data.items.some((p) => p.id === selectedPrintingId)
    ) {
      setNeedsDeepFetch(true);
    }
  }, [fetchAllPages, selectedPrintingId, query.isSuccess, query.data]);

  const choices = useMemo<
    Array<
      PrintingChoice & { isUnlimitedBasic: boolean; isRawNonfoil: boolean }
    >
  >(() => {
    const raw = query.data?.items ?? [];
    if (raw.length === 0) return [];
    const mapped = raw.map(
      (
        printing,
      ): PrintingChoice & {
        isUnlimitedBasic: boolean;
        isRawNonfoil: boolean;
      } => {
        const isRawNonfoil =
          printing.finish.trim().toLowerCase() === "nonfoil" ||
          printing.finish.trim().toLowerCase() === "non-foil";
        const promoTypes =
          !isRawNonfoil && printing.promoTypes && printing.promoTypes.length > 0
            ? printing.promoTypes
            : null;
        const setCode = printing.set.code?.toUpperCase() ?? null;
        const owned =
          mode === "collection" ? (ownedByPrinting.get(printing.id) ?? 0) : null;
        const isUnlimitedBasic = isUnlimitedBasicLandPrinting({
          setCode,
          collectorNumber: printing.collectorNumber,
          finish: printing.finish,
        });
        return {
          printingId: printing.id,
          faceUrl: scryfallImage(printing.externalPrintingRef, "normal"),
          layout: printing.layout ?? null,
          finish: formatPrintingTreatment({
            finish: printing.finish,
            promoTypes,
            frameEffects: printing.frameEffects ?? null,
            borderColor: printing.borderColor ?? null,
            fullArt: printing.fullArt ?? null,
          }),
          promoTypes,
          setCode,
          setName: printing.set.name?.trim() || null,
          collectorNumber: printing.collectorNumber,
          ownedCopies: owned,
          isUnlimitedBasic,
          isRawNonfoil,
        };
      },
    );

    const finishRank = (choice: { isRawNonfoil: boolean }): number =>
      choice.isRawNonfoil ? 0 : 1;

    if (mode === "collection") {
      // Collection Play strictly allows printings the player owns (plus the
      // canonical unlimited nonfoil basic land printings). Never fall back to
      // unowned printings.
      const available = mapped.filter(
        (c) => (c.ownedCopies ?? 0) > 0 || c.isUnlimitedBasic,
      );
      return [...available].sort(
        (a, b) =>
          (b.ownedCopies ?? 0) - (a.ownedCopies ?? 0) ||
          (a.setName ?? a.setCode ?? "").localeCompare(
            b.setName ?? b.setCode ?? "",
          ) ||
          (a.collectorNumber ?? "").localeCompare(b.collectorNumber ?? "") ||
          finishRank(a) - finishRank(b) ||
          a.finish.localeCompare(b.finish),
      );
    }

    return [...mapped].sort(
      (a, b) =>
        (a.setName ?? a.setCode ?? "").localeCompare(
          b.setName ?? b.setCode ?? "",
        ) ||
        (a.collectorNumber ?? "").localeCompare(b.collectorNumber ?? "") ||
        finishRank(a) - finishRank(b) ||
        a.finish.localeCompare(b.finish),
    );
  }, [query.data, mode, ownedByPrinting]);

  const duplicateLabelCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const choice of choices) {
      const key = `${choice.setName ?? choice.setCode ?? "Printing"}|${visibleFinishLabel(choice.finish) ?? ""}`;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return counts;
  }, [choices]);

  const active = useMemo(
    () =>
      (selectedPrintingId
        ? choices.find((c) => c.printingId === selectedPrintingId)
        : null) ??
      (currentFaceUrl
        ? (choices.find(
            (c) => c.faceUrl === currentFaceUrl && c.isRawNonfoil,
          ) ?? choices.find((c) => c.faceUrl === currentFaceUrl))
        : null) ??
      choices.find((c) => c.isUnlimitedBasic) ??
      choices.find((c) => c.isRawNonfoil) ??
      choices[0] ??
      null,
    [choices, selectedPrintingId, currentFaceUrl],
  );

  const onResolveActiveRef = useRef(onResolveActive);
  onResolveActiveRef.current = onResolveActive;

  useEffect(() => {
    onResolveActiveRef.current?.(active, choices);
  }, [active, choices]);

  // Hide the dropdown whenever there is at most one available printing:
  // onResolveActive still fires above so the inspector resolves finish/art,
  // while avoiding a redundant single-option selector in both Collection and Open Play.
  if (!definitionId || choices.length <= 1 || !active) return null;

  const formatOptionLabel = (choice: PrintingChoice): string => {
    const setPart = choice.setName ?? choice.setCode ?? "Printing";
    const finishText = visibleFinishLabel(choice.finish);
    const labelKey = `${setPart}|${finishText ?? ""}`;
    const showNumber =
      Boolean(choice.collectorNumber) &&
      (duplicateLabelCounts.get(labelKey) ?? 0) > 1;
    const parts = [
      setPart,
      ...(showNumber ? [`#${choice.collectorNumber}`] : []),
      ...(finishText ? [finishText] : []),
    ];
    const base = parts.join(" · ");
    return mode === "collection" &&
      choice.ownedCopies !== null &&
      choice.ownedCopies > 0
      ? `${base} (×${choice.ownedCopies})`
      : base;
  };

  return (
    <div style={{ width: "100%", maxWidth: "286px", marginInline: "auto" }}>
      <SelectMenu
        label="Printing"
        size="compact"
        searchable
        searchPlaceholder="Search set or finish…"
        value={active.printingId}
        options={choices.map((choice) => ({
          value: choice.printingId,
          label: formatOptionLabel(choice),
          keywords: [
            choice.setCode,
            choice.setName,
            choice.collectorNumber
              ? `#${choice.collectorNumber} ${choice.collectorNumber}`
              : null,
            choice.finish,
            choice.isRawNonfoil ? "nonfoil non-foil" : null,
          ]
            .filter(Boolean)
            .join(" "),
          leading: choice.setCode ? (
            <SetBadge
              setCode={choice.setCode}
              setName={null}
              variant="icon"
              size="sm"
            />
          ) : undefined,
        }))}
        onValueChange={(nextId) => {
          const picked = choices.find((c) => c.printingId === nextId);
          if (picked) onSelect(picked, choices);
        }}
      />
    </div>
  );
}
