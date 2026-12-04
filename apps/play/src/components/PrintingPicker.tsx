import { useEffect, useMemo, useRef, type ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import { SelectMenu } from "@spellwake/ui";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { scryfallImage } from "../data/scryfall-images";
import { useWholeInventory } from "../collection/connected-inventory";
import { formatPrintingTreatment } from "../cosmetics/card-foils";

export type PrintingChoice = {
  printingId: string;
  faceUrl: string | null;
  finish: string;
  promoTypes: readonly string[] | null;
  setCode: string | null;
  collectorNumber: string | null;
  ownedCopies: number | null;
};

/**
 * Shared exact printing + finish/treatment picker for Deck Builder and Cube
 * Builder inspectors. In Collection mode, highlights and prioritizes printings
 * you own with copy counts; in Open Play mode, offers every catalogue printing
 * and finish for the selected card.
 */
export function PrintingPicker({
  definitionId,
  selectedPrintingId,
  mode,
  onSelect,
  onResolveActive,
}: {
  definitionId: string | null | undefined;
  selectedPrintingId: string | null | undefined;
  mode: "collection" | "open";
  onSelect: (choice: PrintingChoice) => void;
  /** Optional callback invoked when the currently selected printing resolves from the catalogue. */
  onResolveActive?: (choice: PrintingChoice | null) => void;
}): ReactElement | null {
  const { state, services } = useAccount();
  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const inventory = useWholeInventory(mode === "collection");
  const ownedByPrinting = useMemo(() => {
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
  }, [mode, inventory.pages]);

  const query = useQuery({
    queryKey: ["card-printings-picker", definitionId ?? null],
    enabled: Boolean(definitionId && session && services),
    staleTime: 1000 * 60 * 10,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!definitionId || !session || !services) return [];
      const bearer = await ownerBearer(services, session);
      const res = await services.api.printings(bearer, definitionId, null, signal);
      return res.status === "success" ? res.data.items : [];
    },
  });

  const choices = useMemo<PrintingChoice[]>(() => {
    const raw = query.data ?? [];
    if (raw.length === 0) return [];
    const mapped = raw.map((printing): PrintingChoice => {
      const isRawNonfoil =
        printing.finish.trim().toLowerCase() === "nonfoil" ||
        printing.finish.trim().toLowerCase() === "non-foil";
      const promoTypes =
        !isRawNonfoil && printing.promoTypes && printing.promoTypes.length > 0
          ? printing.promoTypes
          : null;
      const owned =
        mode === "collection" ? (ownedByPrinting.get(printing.id) ?? 0) : null;
      return {
        printingId: printing.id,
        faceUrl: scryfallImage(printing.externalPrintingRef, "normal"),
        finish: formatPrintingTreatment({
          finish: printing.finish,
          promoTypes,
          frameEffects: printing.frameEffects ?? null,
          borderColor: printing.borderColor ?? null,
        }),
        promoTypes,
        setCode: printing.set.code?.toUpperCase() ?? null,
        collectorNumber: printing.collectorNumber,
        ownedCopies: owned,
      };
    });

    if (mode === "collection") {
      const ownedOnly = mapped.filter((c) => (c.ownedCopies ?? 0) > 0);
      const list = ownedOnly.length > 0 ? ownedOnly : mapped;
      return [...list].sort(
        (a, b) =>
          (b.ownedCopies ?? 0) - (a.ownedCopies ?? 0) ||
          (a.setCode ?? "").localeCompare(b.setCode ?? "") ||
          (a.collectorNumber ?? "").localeCompare(b.collectorNumber ?? "") ||
          a.finish.localeCompare(b.finish),
      );
    }

    return [...mapped].sort(
      (a, b) =>
        (a.setCode ?? "").localeCompare(b.setCode ?? "") ||
        (a.collectorNumber ?? "").localeCompare(b.collectorNumber ?? "") ||
        a.finish.localeCompare(b.finish),
    );
  }, [query.data, mode, ownedByPrinting]);

  const active = useMemo(
    () =>
      (selectedPrintingId
        ? choices.find((c) => c.printingId === selectedPrintingId)
        : null) ??
      choices[0] ??
      null,
    [choices, selectedPrintingId],
  );

  const onResolveActiveRef = useRef(onResolveActive);
  onResolveActiveRef.current = onResolveActive;

  useEffect(() => {
    onResolveActiveRef.current?.(active);
  }, [active]);

  if (!definitionId || choices.length === 0 || !active) return null;

  const formatOptionLabel = (choice: PrintingChoice): string => {
    const setPart = choice.setCode
      ? choice.collectorNumber
        ? `${choice.setCode} #${choice.collectorNumber}`
        : choice.setCode
      : choice.collectorNumber
        ? `#${choice.collectorNumber}`
        : "Printing";
    const base = `${setPart} · ${choice.finish}`;
    return mode === "collection" &&
      choice.ownedCopies !== null &&
      choice.ownedCopies > 0
      ? `${base} (×${choice.ownedCopies})`
      : base;
  };

  return (
    <div style={{ width: "100%" }}>
      <SelectMenu
        label="Printing"
        value={active.printingId}
        options={choices.map((choice) => ({
          value: choice.printingId,
          label: formatOptionLabel(choice),
        }))}
        onValueChange={(nextId) => {
          const picked = choices.find((c) => c.printingId === nextId);
          if (picked) onSelect(picked);
        }}
        disabled={choices.length <= 1}
      />
    </div>
  );
}
