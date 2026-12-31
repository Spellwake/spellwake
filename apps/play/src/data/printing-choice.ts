import {
  isUnlimitedBasicLandPrinting,
  type PrintingSummary,
} from "@spellwake/application-contracts";
import {
  formatPrintingTreatment,
  parseBorderColor,
  resolveBackFaceUrl,
  type CardBorderColor,
} from "../cosmetics/card-foils";
import type { DeckLine } from "./deck-draft";
import { scryfallImage } from "./scryfall-images";

export type PrintingChoice = {
  printingId: string;
  /** Optional alternate printing / flavor name (Godzilla reskin or Universes Within title). */
  flavorName?: string | null;
  faceUrl: string | null;
  backUrl?: string | null;
  finish: string;
  promoTypes: readonly string[] | null;
  setCode: string | null;
  layout?: string | null;
  setName: string | null;
  collectorNumber: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  ownedCopies: number | null;
};

/** Use the same face and treatment for saved deck entries and picker results. */
export function printingChoice(
  printing: PrintingSummary,
  ownedCopies: number | null,
): PrintingChoice & { isUnlimitedBasic: boolean; isRawNonfoil: boolean } {
  const isRawNonfoil = /^non-?foil$/i.test(printing.finish.trim());
  const promoTypes =
    !isRawNonfoil && printing.promoTypes?.length ? printing.promoTypes : null;
  const setCode = printing.set.code?.toUpperCase() ?? null;
  const faceUrl = scryfallImage(printing.externalPrintingRef, "normal");
  const backUrl = resolveBackFaceUrl({
    backImageRef: printing.backImageRef,
    externalPrintingRef: printing.externalPrintingRef,
    layout: printing.layout,
    imageUrl: faceUrl,
  });
  return {
    printingId: printing.id,
    flavorName: printing.flavorName ?? null,
    faceUrl,
    backUrl,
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
    borderColor: parseBorderColor(printing.borderColor) ?? null,
    squareCorners: printing.squareCorners === true,
    ownedCopies,
    isUnlimitedBasic: isUnlimitedBasicLandPrinting({
      setCode,
      collectorNumber: printing.collectorNumber,
      finish: printing.finish,
    }),
    isRawNonfoil,
  };
}

/** Saved rows have exact artwork immediately. Edits can add printings from the picker. */
export function deckPrintingChoices(
  lines: readonly DeckLine[],
  saved: ReadonlyMap<string, PrintingChoice>,
  choicesByDefinition: Readonly<Record<string, readonly PrintingChoice[]>>,
): ReadonlyMap<string, PrintingChoice> {
  let result: Map<string, PrintingChoice> | undefined;
  for (const { card } of lines) {
    if (!card?.printingId || saved.has(card.printingId)) continue;
    const choice = choicesByDefinition[card.definitionId]?.find(
      (p) => p.printingId === card.printingId,
    );
    if (choice) {
      result ??= new Map(saved);
      result.set(card.printingId, choice);
    }
  }
  return result ?? saved;
}
