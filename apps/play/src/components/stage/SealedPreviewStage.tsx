import type { ReactElement } from "react";
import {
  SealedProduct3D,
  type SealedProductModelKind,
} from "@spellwake/sealed-products";
import { buildSealedProductSkin } from "../../routes/packs/SealedProductStill";
import { useSetShowcaseArt, useSetSymbol } from "../../routes/packs/pack-assets";
import { InspectorArtStage } from "./InspectorStage";

type SealedProductLine = Parameters<typeof buildSealedProductSkin>[0]["productLine"];

export type SealedPreviewStageProps = {
  setCode: string | null;
  setName: string;
  title: string;
  productLine?: SealedProductLine | null | undefined;
  modelKind?: SealedProductModelKind | undefined;
  artUrl?: string | null | undefined;
  /** Canvas size in CSS pixels. Default 276. */
  size?: number;
  interactive?: boolean;
  /** Wrap inside the canonical InspectorArtStage chamber. Default true. */
  framed?: boolean;
};

/**
 * Canonical 3D sealed product preview stage (the sealed counterpart to
 * CardPreviewStage). Resolves set symbol and showcase artwork automatically
 * and mounts the interactive 3D WebGL2 model with consistent framing.
 */
export function SealedPreviewStage({
  setCode,
  setName,
  title,
  productLine,
  modelKind = "booster_pack",
  artUrl,
  size = 276,
  interactive = true,
  framed = true,
}: SealedPreviewStageProps): ReactElement {
  const symbol = useSetSymbol(setCode, setName);
  const needsShowcase = !(modelKind === "booster_pack" && Boolean(artUrl));
  const showcase = useSetShowcaseArt(setCode, needsShowcase);
  const isReady = symbol.isSettled && (!needsShowcase || showcase.isSettled);

  const model = isReady ? (
    <SealedProduct3D
      kind={modelKind}
      skin={buildSealedProductSkin({
        setCode: setCode ?? "MTG",
        setName,
        title,
        productLine: productLine ?? "play_booster",
        symbolUrl: symbol.url,
        artUrl: artUrl ?? showcase.artUrl,
        secondaryArtUrl: showcase.secondaryArtUrl,
        commanderCardUrl: showcase.commanderCardUrl,
        dropCardUrls: showcase.dropCardUrls,
      })}
      size={size}
      interactive={interactive}
    />
  ) : (
    <div style={{ width: size, height: size }} aria-hidden="true" />
  );

  if (!framed) return model;
  return <InspectorArtStage>{model}</InspectorArtStage>;
}
