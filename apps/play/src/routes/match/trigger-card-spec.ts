import type {
  CardFaceFrameInput,
  CardFrameAccent,
} from "@spellwake/card-renderer";

/**
 * Pure data specification for rasterizing triggered/activated ability cards
 * and Kingdoms role cards onto 3D WebGL card textures via `@spellwake/card-renderer`.
 */
export interface CompositedTriggerCardSpec {
  readonly name: string;
  readonly typeLine: string;
  readonly oracleText: string;
  readonly artUrl?: string | null | undefined;
  readonly artist?: string | null | undefined;
  readonly manaCost?: string | null | undefined;
  readonly frameAccent?: CardFrameAccent | undefined;
  readonly colorIndicator?: readonly ("W" | "U" | "B" | "R" | "G")[] | undefined;
  readonly isLegendary?: boolean | undefined;
}

export function buildFrameInput(
  spec: CompositedTriggerCardSpec,
  idPrefix: string,
): CardFaceFrameInput {
  return {
    kind: "card_face",
    layout: "normal",
    rarity: "common",
    frameStyle: "modern",
    borderColor: "black",
    securityStamp: "none",
    frameAccent: spec.colorIndicator?.length ? "auto" : (spec.frameAccent ?? "auto"),
    collector: null,
    hideCollectorFooter: true,
    setSymbolUrl: "/logo.svg",
    face: {
      name: spec.name,
      manaCost: null,
      typeLine: spec.typeLine,
      oracleText: spec.oracleText,
      artUrl: spec.artUrl ?? null,
      artist: spec.artist ?? null,
      ...(spec.colorIndicator?.length
        ? { colorIndicator: [...spec.colorIndicator] }
        : {}),
      power: null,
      toughness: null,
      loyalty: null,
      defense: null,
    },
    idPrefix,
  };
}
