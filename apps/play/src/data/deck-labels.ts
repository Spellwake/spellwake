import type {
  CardMetadata,
  CatalogueLabels,
} from "@spellwake/application-contracts";
import { parseCardCharacteristics } from "./card-metadata-adapter";

/** Only substitute rich metadata for unavailable labels if every saved identity matches. */
export function labelsFromMetadata(
  entries: readonly { definitionId: string; printingId: string | null }[],
  metadata: readonly CardMetadata[],
): CatalogueLabels | null {
  const byCard = new Map(metadata.map((m) => [m.definitionId, m]));
  const byPrinting = new Map(metadata.map((m) => [m.printingId, m]));
  const cards = new Map<string, CatalogueLabels["cards"][number]>();
  const printings = new Map<string, CatalogueLabels["printings"][number]>();
  for (const { definitionId, printingId } of entries) {
    const meta = printingId
      ? byPrinting.get(printingId)
      : byCard.get(definitionId);
    if (!meta || meta.definitionId !== definitionId) return null;
    cards.set(definitionId, {
      id: definitionId,
      name: meta.name,
      oracleRef: meta.oracleRef,
    });
    if (printingId)
      printings.set(printingId, {
        id: printingId,
        definitionId,
        externalPrintingRef: meta.externalPrintingRef,
        rarity: meta.rarity,
        finish: meta.finish,
        layout: meta.layout ?? null,
        language: null,
        collectorNumber: parseCardCharacteristics(meta).collectorNumber,
        set: { id: meta.setId, name: meta.setName, code: meta.setCode },
      });
  }
  return { cards: [...cards.values()], printings: [...printings.values()] };
}
