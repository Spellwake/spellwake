import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";
import { resolveCardFlipPreview } from "../../routes/cards/card-preview-policy";
import type { CardZoomCard } from "../../routes/cards/CardZoomOverlay";

export type InspectorCardPreview = {
  url: string | null;
  backUrl?: string | null;
  name: string;
  backName?: string | null;
  finish?: string | null;
  setCode?: string | null;
  layout?: string | null;
  typeLine?: string | null;
  rulesText?: string | null;
  collectorNumber?: string | null;
  promoTypes?: readonly string[] | null;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialNumber?: string | null;
  borderColor?: CardBorderColor | null;
  squareCorners?: boolean;
  contentWarning?: boolean;
  hideFinishTag?: boolean;
};

/** Build a complete `CardZoomCard` payload from a builder `InspectorCardPreview`. */
export function buildBuilderZoomCard(
  preview: InspectorCardPreview,
): CardZoomCard {
  const flip = resolveCardFlipPreview({
    url: preview.url,
    backUrl: preview.backUrl,
    layout: preview.layout,
    rulesText: preview.rulesText,
    name: preview.name,
  });
  return {
    url: preview.url,
    backUrl: flip.backUrl,
    name: preview.name,
    backName: preview.backName,
    rulesText: preview.rulesText,
    finish: preview.finish || "Nonfoil",
    setCode: preview.setCode,
    collectorNumber: preview.collectorNumber,
    layout: flip.layout,
    typeLine: preview.typeLine,
    promoTypes: preview.promoTypes,
    neonColor: preview.neonColor,
    patternKind: preview.patternKind,
    serialNumber: preview.serialNumber,
    borderColor: preview.borderColor,
    squareCorners: preview.squareCorners,
    contentWarning: preview.contentWarning,
  };
}
