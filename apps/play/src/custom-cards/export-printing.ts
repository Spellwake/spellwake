import { loadFoilCardStage } from "@spellwake/booster-pack";
import { renderCardFrameToPngBytes, type CardFrameRenderInput } from "@spellwake/card-renderer";
import { parseCardTreatment } from "../cosmetics/card-foils";

/** Export a lit still, keeping the flat source separate for interactive previews. */
export async function exportPrintingPng(input: CardFrameRenderInput, finish: string) {
  const bytes = await renderCardFrameToPngBytes(input, { width: 1062 });
  const treatment = parseCardTreatment(finish);
  if (treatment.finish === "nonfoil") return bytes;
  const url = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "image/png" }));
  try {
    const stage = await loadFoilCardStage();
    const still = await stage.renderFoilCardStill({ url, ...treatment, printSize: true });
    if (!still) throw new Error("Foil renderer unavailable");
    return new Uint8Array(await (await fetch(still)).arrayBuffer());
  } finally {
    URL.revokeObjectURL(url);
  }
}
