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
import { scryfallImage, setSymbolImage, toArtCropUrl } from "../data/scryfall-images";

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
    name?: string | null | undefined;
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
    serialNumber?: string | null | undefined;
  },
) {
  const borderColor = parseBorderColor(printing.borderColor);
  const treatment = parseCardTreatment(
    printing.finish,
    printing.promoTypes,
    printing.serialNumber,
  );
  const setCode = printing.set?.code ?? null;
  const setIconUrl =
    printing.set?.iconSvgUrl ??
    (setCode ? setSymbolImage(setCode) : null);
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
    cardName: printing.name ?? null,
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
      ...(printing.squareCorners === true ? { squareCorners: true } : {}),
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
    cardName: null,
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
  Partial<Pick<PlayerObject, "faceDown" | "exiledFaceDown" | "foretoldOnTurn" | "publicProperties">>;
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
let tokenIdsByShape: Map<string, string> | null = null;

function tokenColorFallbackId(exactKey: string): string | undefined {
  if (!tokenIdsByShape) {
    tokenIdsByShape = new Map();
    for (const [k, id] of Object.entries(tokenIds)) {
      const parts = k.split("|");
      if (parts.length !== 5) continue;
      const [name, types, _colors, power, toughness] = parts;
      const shapeKey = `${name}|${types}|${power}|${toughness}`;
      if (!tokenIdsByShape.has(shapeKey)) tokenIdsByShape.set(shapeKey, id);
    }
  }
  const parts = exactKey.split("|");
  if (parts.length !== 5) return undefined;
  const [name, types, _colors, power, toughness] = parts;
  return tokenIdsByShape.get(`${name}|${types}|${power}|${toughness}`);
}

function resolveCachedTokenPrint(id: string) {
  let print = resolvedTokens.get(id);
  if (!print) {
    print = matchPrint({ externalPrintingRef: id, layout: "token", finish: "nonfoil" });
    resolvedTokens.set(id, print);
  }
  return print;
}

/**
 * Color-agnostic token artwork fallback used ONLY during reactive battlefield
 * reconstruction (e.g. a white Soldier token turned into a 3/3 green Elk by Oko
 * so its live colors no longer match its printed token scan).
 */
export function tokenReconstructionFallbackPrint(object: PrintSource) {
  const { identity, publicProperties } = object;
  if (identity.kind !== "known" || object.faceDown || !publicProperties) return;
  const face = identity.characteristics;
  if (!/^Token\b/i.test(face.typeLine)) return;
  const key = tokenKey(face.name, face.typeLine, publicProperties.colors.map(c => colors[c]),
    face.printedPower, face.printedToughness);
  const id = tokenIds[key] ?? tokenColorFallbackId(key);
  return id ? resolveCachedTokenPrint(id) : undefined;
}

export function matchesPrintCardName(printCardName: string, liveName: string): boolean {
  const normLive = liveName.trim().toLowerCase();
  if (!normLive) return true;
  const normPrint = printCardName.trim().toLowerCase();
  if (normPrint === normLive) return true;
  return normPrint.split(/\s*\/\/\s*/).some((part) => part.trim() === normLive);
}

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
  return id ? resolveCachedTokenPrint(id) : undefined;
}

function canUseNamedFace(object: PrintSource) {
  return object.identity.kind === "known" && !object.identity.customCardRevisionId &&
    !object.faceDown && !object.exiledFaceDown && object.foretoldOnTurn === undefined;
}

/** A previous frame may still have a cached physical printing. Only current,
 * visible faces may supply aliases to other objects, including in replays. */
export function visibleMatchPrints(resolved: MatchPrints, objects: readonly PrintSource[]) {
  const now = new Map<string, MatchPrint>();
  for (const object of objects) {
    const { identity } = object;
    if (identity.kind !== "known" || identity.customCardRevisionId) continue;
    const key = identity.printingId ?? "def:" + identity.definitionId;
    const print = resolved.get(key);
    if (!print) continue;
    now.set(key, print);
    if (!print.cardName || !canUseNamedFace(object)) continue;
    const name = print.cardName.trim().toLowerCase();
    now.set("name:" + name, print);
    for (const face of name.split("//")) now.set("name:" + face.trim(), print);
  }
  return now;
}

/** Copies keep their host's physical printing. Only a visible, named
 * definition can supply an alternative face. Never search the catalogue
 * for a concealed object or for a custom revision. */
export function missingCopyNames(prints: MatchPrints, objects: readonly PrintSource[]) {
  const names = new Set<string>();
  for (const object of objects) {
    const { identity } = object;
    if (identity.kind !== "known" || !canUseNamedFace(object)) continue;
    const { name, typeLine } = identity.characteristics;
    if (!name.trim() || /^(?:Token|Plane|Phenomenon|Ongoing Scheme|Scheme|Emblem)\b/i.test(typeLine)) continue;
    if (identity.printingId || identity.definitionId) {
      const physical = prints.get(identity.printingId ?? "def:" + identity.definitionId);
      if (!physical?.cardName || matchesPrintCardName(physical.cardName, name)) continue;
    }
    if (!prints.has("name:" + name.trim().toLowerCase())) names.add(name);
  }
  return [...names].sort();
}

/** A copied face isn't itself a transforming card. A copy of a reverse
 * side must use its back scan and crop even on a single-faced host. */
function copiedFace(prints: MatchPrints, object: PrintSource): MatchPrint | undefined {
  if (object.identity.kind !== "known" || !canUseNamedFace(object)) return;
  const name = object.identity.characteristics.name.trim().toLowerCase();
  const donor = prints.get("name:" + name);
  if (!donor?.cardName || !matchesPrintCardName(donor.cardName, name)) return;
  if (!donor.backUrl) return donor;
  const faces = donor.cardName.toLowerCase().split(/\s*\/\/\s*/);
  const back = faces[1] === name;
  return {
    ...donor,
    cardName: object.identity.characteristics.name,
    layout: "normal",
    typeLine: donor.typeLine?.split(/\s*\/\/\s*/)[back ? 1 : 0] ?? object.identity.characteristics.typeLine,
    url: back ? donor.backUrl : donor.url,
    artCropUrl: back ? toArtCropUrl(donor.backUrl) : donor.artCropUrl,
    backUrl: null,
  };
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
  if (!identity.printingId) {
    const token = tokenPrint(object);
    if (token) return token;
  }
  if (identity.printingId || identity.definitionId) {
    const physical = prints.get(identity.printingId ?? "def:" + identity.definitionId);
    if (physical?.cardName && !matchesPrintCardName(physical.cardName, identity.characteristics.name)) {
      return copiedFace(prints, object) ?? tokenPrint(object);
    }
    return physical;
  }
  return copiedFace(prints, object);
}

/**
 * Authoritative face image URL for a visible card on the tabletop, respecting
 * transformed back-face-up state consistently across live play, spectator, and replay.
 */
export function visibleFaceUrl(
  prints: MatchPrints,
  object:
    | (PrintSource & Partial<Pick<PlayerObject, "transformFace">>)
    | undefined
    | null,
): string | undefined {
  if (!object) return undefined;
  const print = visiblePrint(prints, object);
  if (object.transformFace?.backFaceUp && print?.backUrl) {
    return print.backUrl;
  }
  return print?.url ?? undefined;
}
