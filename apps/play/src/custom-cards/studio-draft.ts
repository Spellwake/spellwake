import type {
  CustomCardColor,
  CustomCardFrameAccent,
  CustomCardReverseFaceHint,
  CustomCardSummary,
} from "@spellwake/application-contracts";

export type VaultCard = CustomCardSummary;

export interface StudioDraftFace {
  name: string;
  flavorName?: string | null;
  manaCost: string | null;
  typeLine: string;
  oracleText: string;
  power: string | null;
  toughness: string | null;
  loyalty: string | null;
  defense: string | null;
  prototypeManaCost?: string | null;
  prototypePower?: string | null;
  prototypeToughness?: string | null;
  backPowerToughness?: string | null;
  reverseFaceHint?: CustomCardReverseFaceHint | null;
  colorIndicator: CustomCardColor[] | null;
  flavorText: string;
  frameAccent: CustomCardFrameAccent;
  artist: string;
  artUrl: string | null;
  artMimeType: "image/webp" | "image/png" | null;
  artBase64: string | null;
  copyFromRevisionId: string | null;
  cropX: number;
  cropY: number;
  zoom: number;
}

export function createEmptyDraftFace(name = ""): StudioDraftFace {
  return {
    name,
    manaCost: "{1}{U}",
    typeLine: "Creature \u2014 Wizard",
    oracleText: "Flying",
    power: "2",
    toughness: "1",
    loyalty: null,
    defense: null,
    colorIndicator: null,
    flavorText: "",
    frameAccent: "auto",
    artist: "",
    artUrl: null,
    artMimeType: null,
    artBase64: null,
    copyFromRevisionId: null,
    cropX: 0,
    cropY: 0,
    zoom: 1,
  };
}
