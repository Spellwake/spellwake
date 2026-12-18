import type { PlayerObject, PrintingSummary } from "@spellwake/application-contracts";
import {
  originalFoilFrame,
  parseBorderColor,
  parseCardTreatment,
  resolveBackFaceUrl,
} from "../cosmetics/card-foils";
import { tokenKey } from "../data/token-key";
import tokenPrints from "../data/token-prints.json";
import schemePrints from "../data/scheme-prints.json";
import planarPrints from "../data/planar-prints.json";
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
    rarity?: string | null | undefined;
    language?: string | null | undefined;
    frameEffects?: readonly string[] | null | undefined;
    isUniversesBeyond?: boolean | null | undefined;
    set?: {
      code?: string | null | undefined;
      iconSvgUrl?: string | null | undefined;
    };
    collectorNumber?: string | null | undefined;
    backImageRef?: string | null | undefined;
    typeLine?: string | null | undefined;
  },
) {
  const borderColor = parseBorderColor(printing.borderColor);
  const treatment = parseCardTreatment(printing.finish, printing.promoTypes);
  const setCode = printing.set?.code ?? null;
  const setIconUrl =
    printing.set?.iconSvgUrl ??
    (setCode ? `https://svgs.scryfall.io/sets/${setCode.toLowerCase()}.svg` : null);
  const url = scryfallImage(printing.externalPrintingRef, "normal");
  const artCropUrl = scryfallImage(printing.externalPrintingRef, "art_crop");
  const backUrl = resolveBackFaceUrl({
    backImageRef: printing.backImageRef,
    externalPrintingRef: printing.externalPrintingRef,
    layout: printing.layout,
    imageUrl: url,
  });
  return {
    externalPrintingRef: printing.externalPrintingRef,
    setCode,
    setIconUrl,
    rarity: printing.rarity ?? null,
    language: printing.language ?? null,
    frameEffects: printing.frameEffects ?? null,
    isUniversesBeyond: printing.isUniversesBeyond === true,
    layout: printing.layout,
    typeLine: printing.typeLine ?? null,
    collectorNumber: printing.collectorNumber,
    url,
    artCropUrl,
    backUrl,
    finish: printing.finish,
    promoTypes: printing.promoTypes,
    squareCorners: printing.squareCorners === true,
    treatment: {
      ...treatment,
      originalFrame: treatment.originalFrame ?? originalFoilFrame(
        treatment.finish,
        setCode ?? undefined,
        printing.layout,
        printing.collectorNumber,
      ),
      ...(borderColor && { borderColor }),
    },
  };
}

export type MatchPrint = ReturnType<typeof matchPrint>;
export type MatchPrints = ReadonlyMap<string, MatchPrint>;

export function customMatchPrint(
  finish: string,
  url: string,
  backUrl: string | null = null,
  metadata?: { layout: string; typeLine: string },
): MatchPrint {
  const treatment = parseCardTreatment(finish);
  return {
    externalPrintingRef: "",
    url,
    artCropUrl: null,
    backUrl,
    finish,
    promoTypes: undefined,
    layout: metadata?.layout,
    typeLine: metadata?.typeLine ?? null,
    setCode: null,
    setIconUrl: null,
    rarity: null,
    language: null,
    frameEffects: null,
    isUniversesBeyond: false,
    collectorNumber: undefined,
    squareCorners: false,
    treatment: { ...treatment, originalFrame: treatment.originalFrame ?? null },
  };
}

type PrintSource = Pick<PlayerObject, "identity"> &
  Partial<Pick<PlayerObject, "faceDown" | "publicProperties">>;
const colors = { white: "W", blue: "U", black: "B", red: "R", green: "G", colourless: "" };
const tokenIds: Readonly<Record<string, string>> = tokenPrints;
const schemeIds: Readonly<Record<string, string>> = schemePrints;
export function schemePrint(name: string) {
  const id = schemeIds[name.trim().toLowerCase()];
  return id ? matchPrint({ externalPrintingRef: id, layout: "scheme", finish: "nonfoil" }) : undefined;
}
const planarIds: Readonly<Record<string, string>> = planarPrints;
export function planarPrint(name: string) {
  const id = planarIds[name.trim().toLowerCase()];
  return id ? matchPrint({ externalPrintingRef: id, layout: "planar", finish: "nonfoil" }) : undefined;
}

const resolvedTokens = new Map<string, ReturnType<typeof matchPrint>>();

/** Materialized tokens have no deck printing. Match their base stats so a
 * pump spell or damage never swaps the displayed scan. */
function tokenPrint(object: PrintSource) {
  const { identity, publicProperties } = object;
  if (identity.kind !== "known" || object.faceDown || !publicProperties) return;
  const face = identity.characteristics;
  if (!/^Token\b/i.test(face.typeLine)) return;
  const key = tokenKey(face.name, face.typeLine, publicProperties.colors.map(c => colors[c]),
    face.printedPower, face.printedToughness);
  const id = tokenIds[key];
  if (!id) return;
  let print = resolvedTokens.get(id);
  if (!print) {
    print = matchPrint({ externalPrintingRef: id, layout: "token", finish: "nonfoil" });
    resolvedTokens.set(id, print);
  }
  return print;
}

/** Never infer a finish from rules characteristics or a concealed identity. */
export function visiblePrint(
  prints: MatchPrints,
  object: PrintSource | undefined | null,
) {
  const identity = object?.identity;
  if (identity?.kind === "known" && identity.customCardRevisionId) {
    return prints.get("custom:" + identity.customCardRevisionId);
  }
  if (!object || identity?.kind !== "known") return;
  if (!identity.printingId && /^(Plane|Phenomenon)\b/i.test(identity.characteristics.typeLine)) {
    if (object.faceDown) return;
    return planarPrint(identity.characteristics.name);
  }
  if (!identity.printingId && /^(?:Ongoing )?Scheme\b/i.test(identity.characteristics.typeLine)) {
    return object.faceDown ? undefined : schemePrint(identity.characteristics.name);
  }
  if (identity.printingId) return prints.get(identity.printingId);
  const token = tokenPrint(object);
  if (token) return token;
  if (identity.definitionId) {
    const defPrint = prints.get("def:" + identity.definitionId);
    if (defPrint) return defPrint;
  }
  const copyName = identity.characteristics.name.trim().toLowerCase();
  return copyName ? prints.get("name:" + copyName) : undefined;
}
