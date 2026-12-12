import type { PlayerObject, PrintingSummary } from "@spellwake/application-contracts";
import { parseBorderColor, parseCardTreatment } from "../cosmetics/card-foils";
import { scryfallImage } from "../data/scryfall-images";

/** Keep the finish with the printing. Several finishes can share the same scan. */
export function matchPrint(
  printing: Pick<
    PrintingSummary,
    "externalPrintingRef" | "finish" | "promoTypes" | "borderColor" | "squareCorners"
  >,
) {
  const borderColor = parseBorderColor(printing.borderColor);
  return {
    url: scryfallImage(printing.externalPrintingRef, "normal"),
    finish: printing.finish,
    promoTypes: printing.promoTypes,
    squareCorners: printing.squareCorners === true,
    treatment: {
      ...parseCardTreatment(printing.finish, printing.promoTypes),
      ...(borderColor && { borderColor }),
    },
  };
}

export type MatchPrints = ReadonlyMap<string, ReturnType<typeof matchPrint>>;

/** Never infer a finish from rules characteristics or a concealed identity. */
export function visiblePrint(
  prints: MatchPrints,
  object: Pick<PlayerObject, "identity"> | undefined | null,
) {
  const identity = object?.identity;
  return identity?.kind === "known" && identity.printingId
    ? prints.get(identity.printingId)
    : undefined;
}
