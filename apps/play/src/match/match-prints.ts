import type { PlayerObject, PrintingSummary } from "@spellwake/application-contracts";
import {
  originalFoilFrame,
  parseBorderColor,
  parseCardTreatment,
} from "../cosmetics/card-foils";
import { scryfallImage } from "../data/scryfall-images";

/** Keep the finish with the printing. Several finishes can share the same scan. */
export function matchPrint(
  printing: Pick<
    PrintingSummary,
    | "externalPrintingRef"
    | "finish"
    | "promoTypes"
    | "borderColor"
    | "squareCorners"
    | "layout"
  > & {
    set?: Pick<PrintingSummary["set"], "code">;
    collectorNumber?: string | null;
  },
) {
  const borderColor = parseBorderColor(printing.borderColor);
  const treatment = parseCardTreatment(printing.finish, printing.promoTypes);
  const setCode = printing.set?.code;
  return {
    setCode,
    layout: printing.layout,
    collectorNumber: printing.collectorNumber,
    url: scryfallImage(printing.externalPrintingRef, "normal"),
    finish: printing.finish,
    promoTypes: printing.promoTypes,
    squareCorners: printing.squareCorners === true,
    treatment: {
      ...treatment,
      originalFrame: treatment.originalFrame ?? originalFoilFrame(
        treatment.finish,
        setCode,
        printing.layout,
        printing.collectorNumber,
      ),
      ...(borderColor && { borderColor }),
    },
  };
}

export type MatchPrints = ReadonlyMap<string, ReturnType<typeof matchPrint>>;

export function customMatchPrint(finish: string, url: string): ReturnType<typeof matchPrint> {
  const treatment = parseCardTreatment(finish);
  return {
    url, finish, promoTypes: undefined, layout: undefined, setCode: undefined,
    collectorNumber: undefined, squareCorners: false,
    treatment: { ...treatment, originalFrame: treatment.originalFrame ?? null },
  };
}

/** Never infer a finish from rules characteristics or a concealed identity. */
export function visiblePrint(
  prints: MatchPrints,
  object: Pick<PlayerObject, "identity"> | undefined | null,
) {
  const identity = object?.identity;
  if (identity?.kind === "known" && identity.customCardRevisionId) {
    return prints.get("custom:" + identity.customCardRevisionId);
  }
  return identity?.kind === "known" && identity.printingId
    ? prints.get(identity.printingId)
    : undefined;
}
