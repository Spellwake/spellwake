import type {
  CustomCardCompileInput,
  CustomCardCompileResult,
  CustomCardDeckUsageItem,
  CustomCardFaceRules,
  CustomCardFrameAccent,
  CustomCardFrameStyle,
  CustomCardLayout,
  CustomCardPlaytestResponse,
  CustomCardRarity,
  CustomCardSaveArtItem,
  SetRulesPlugin,
  StandardizeResult,
  VisionImportResult,
} from "@spellwake/application-contracts";
import type { StudioDraftFace, VaultCard } from "../../custom-cards/studio-draft";

export interface CustomCardsStudioSource {
  mode: "connected" | "preview";
  apiOrigin: string;
  bearer: string | null;
  cards: VaultCard[];
  activeCount: number | null;
  activeLimit: number | null;
  isLoading: boolean;
  compile: (
    input: CustomCardCompileInput,
  ) => Promise<CustomCardCompileResult | null>;
  standardize: (
    input: CustomCardCompileInput,
  ) => Promise<
    { ok: true; data: StandardizeResult } | { ok: false; message: string }
  >;
  listCardDecks: (cardId: string) => Promise<CustomCardDeckUsageItem[]>;
  saveCard: (input: {
    cardId: string | null;
    expectedRevisionId: string | null;
    layout: CustomCardLayout;
    rarity: CustomCardRarity;
    faces: CustomCardFaceRules[];
    primaryPrinting: { finish: string; frameStyle: CustomCardFrameStyle };
    visualFrameAccents: CustomCardFrameAccent[];
    flavorTexts: Array<string | null>;
    collectorNote: string | null;
    art: CustomCardSaveArtItem[];
    setPlugin?: SetRulesPlugin;
    confirmRemoveFromDecks?: boolean;
  }) => Promise<
    | {
        ok: true;
        cardId: string;
        revisionId: string;
        compile: CustomCardCompileResult;
        removedFromDecks?: CustomCardDeckUsageItem[];
      }
    | { ok: false; message: string; unplayableInDecks?: boolean }
  >;
  archiveCard: (cardId: string, archived: boolean) => Promise<boolean>;
  deleteCard: (cardId: string) => Promise<"deleted" | "archived" | null>;
  importVision: (input: {
    sourceKind: "external_png" | "external_image";
    imageDataUrl: string;
    fileName: string;
  }) => Promise<
    { ok: true; data: VisionImportResult } | { ok: false; message: string }
  >;
  playtestCard: (input: {
    customCardRevisionId: string;
    setPlugin?: SetRulesPlugin;
  }) => Promise<
    | { ok: true; data: CustomCardPlaytestResponse }
    | { ok: false; message: string }
  >;
}

export function vaultCardToDraftFaces(card: VaultCard): StudioDraftFace[] {
  const rev = card.currentRevision;
  return rev.faces.map((face, idx) => {
    const artMeta = rev.art.find((a) => a.faceIndex === idx);
    return {
      name: face.name,
      manaCost: face.manaCost,
      typeLine: face.typeLine,
      oracleText: face.oracleText,
      power: face.power,
      toughness: face.toughness,
      loyalty: face.loyalty,
      defense: face.defense,
      colorIndicator: face.colorIndicator ?? null,
      flavorText: rev.flavorTexts[idx] ?? "",
      frameAccent: rev.visualFrameAccents[idx] ?? "auto",
      artist: artMeta?.artist ?? "",
      artUrl: null,
      artMimeType: null,
      artBase64: null,
      copyFromRevisionId: artMeta?.hasArt ? rev.revisionId : null,
      cropX: artMeta?.cropX ?? 0,
      cropY: artMeta?.cropY ?? 0,
      zoom: artMeta?.zoom ?? 1,
    };
  });
}

export function deriveManaValueFromCost(manaCost: string | null): number {
  if (!manaCost) return 0;
  let total = 0;
  for (const match of manaCost.matchAll(/\{([^}]+)\}/g)) {
    const token = (match[1] ?? "").trim().toUpperCase();
    if (/^\d+$/.test(token)) total += Number(token);
    else if (token !== "X" && token !== "Y" && token !== "Z") total += 1;
  }
  return total;
}
