import { inferPackTier } from "@spellwake/booster-pack";
import {
  printEdition,
  loadPrintFonts,
  defaultCount,
  type PackPrint,
  type PackTier,
  type PrintEdition,
} from "@spellwake/booster-pack/three";
import type { SealedProductSkin } from "./product-spec";
import { fetchImageCors } from "./fetch-image-cors";

const packNames: Record<PackTier, string> = {
  vintage: "Vintage Booster",
  draft: "Draft Booster",
  set: "Set Booster",
  play: "Play Booster",
  collector: "Collector Booster",
  jumpstart: "Jumpstart Booster",
};
const labels = [
  "Booster",
  "Theme Booster",
  "Prerelease",
  "Play Boosters",
  "Collector Boosters",
  "Bundle",
  "Commander Deck",
  "Planeswalker Deck",
  "Starter Kit",
  "Drop Series",
  "Scene Box",
  "Signature Spellbook",
  "Commander Anthology",
  "Starter Deck",
  "Game Night",
  "Master Carton",
];
const hex = (v: number) => "#" + v.toString(16).padStart(6, "0");
export function pouchPrint(skin: SealedProductSkin, media?: Media): PackPrint {
  const tier =
    media?.packTier ??
    skin.packTier ??
    (skin.finish === "collector_foil" ? "collector" : "play");
  const kind = media?.packType || skin.retailBadgeOverride || packNames[tier];
  const count = media?.edition?.sku.packCards;
  return {
    setName: media?.name ?? skin.title,
    kind,
    tier,
    ...(media ? {} : { setCode: skin.setCode }),
    cardCountText: media
      ? count
        ? count + " cards"
        : defaultCount(tier)
      : skin.contentsLineOverride || defaultCount(tier),
    palette: {
      deep: hex(skin.trimColor),
      hue: hex(skin.primaryColor),
      glow: hex(skin.accentColor),
    },
    symbolUrl: media?.edition?.icon ?? skin.symbolUrl ?? null,
    artUrl: media?.edition?.art ?? skin.artUrl ?? null,
    serif: "Book",
  };
}
export function panelCopy(
  i: number,
  skin: SealedProductSkin,
  edition?: PrintEdition,
) {
  const sku = edition?.sku;
  const label = skin.retailBadgeOverride?.trim() || "";
  const name = edition?.title ?? skin.title;
  const qty =
    sku?.quantity ??
    ([2, 3, 4, 5, 10, 15].includes(i) ? skin.packCount : undefined) ??
    [1, 1, 6, 36, 12, 9, 1, 1, 2, 1, 3, 1, 4, 1, 5, 6][i] ??
    1;
  const packTier: PackTier =
    i === 4
      ? "collector"
      : sku?.packName
        ? inferPackTier(sku.packName)
        : (skin.packTier ?? "play");
  const packType = sku?.packName || packNames[packTier];
  const theme = (
    edition?.variant ?? label.replace(/theme booster( pack)?/i, "")
  ).trim();
  const kind =
    i === 1
      ? (theme + " Theme Booster").trim()
      : edition
        ? labels[i]!
        : label || labels[i]!;
  const deckName =
    sku?.decks[0] ??
    (label
      .replace(/^(commander |planeswalker )?deck\s*[:–-]?\s*/i, "")
      .trim() ||
      name);
  const count =
    skin.contentsLineOverride ||
    (sku?.cardCount
      ? sku.cardCount + " cards"
      : i === 1
        ? "35 cards"
        : i === 6
          ? "100 cards"
          : "");
  const packs = qty + " " + packType + (qty === 1 ? "" : "s");
  const contents =
    skin.contentsLineOverride ||
    (i === 15
      ? qty + (qty === 1 ? " display" : " displays")
      : i === 10 && sku?.cardCount
        ? sku.cardCount + " scene cards    •    " + packs
        : skin.hideInnerBoosterPacks
          ? kind
          : packs);
  return {
    name,
    qty,
    packTier,
    packType,
    theme,
    kind,
    deckName,
    count,
    contents,
    sku: sku ?? { hasSampler: false, setName: skin.title },
  };
}
export type Media = Awaited<ReturnType<typeof loadMedia>>;
export async function loadMedia(i: number, skin: SealedProductSkin) {
  const edition = await printEdition(
    i,
    skin.setCode,
    skin.retailBadgeOverride ?? "",
    skin.packTier,
  );
  const url = edition?.art ?? skin.artUrl;
  const faces = skin.revealedCardUrls?.length
    ? skin.revealedCardUrls
    : edition?.faces.length
      ? edition.faces
      : i === 6 && skin.commanderCardUrl
        ? [skin.commanderCardUrl]
        : (skin.dropCardUrls ?? []);
  const images = new Map<string, ReturnType<typeof fetchImageCors>>();
  function read(path?: string | null) {
    if (!path) return null;
    if (!images.has(path)) images.set(path, fetchImageCors(path));
    return images.get(path)!;
  }
  const [pic, alt, icon, prints] = await Promise.all([
    read(url),
    read(edition?.alt ?? skin.secondaryArtUrl ?? url),
    read(edition?.icon ?? skin.symbolUrl),
    Promise.all(faces.slice(0, 6).map(read)),
    loadPrintFonts(),
  ]);
  return {
    ...panelCopy(i, skin, edition),
    pic,
    alt,
    icon,
    faces: prints,
    edition,
    skin,
    dispose() {
      for (const image of new Set([pic, alt, icon, ...prints]))
        if (image && "close" in image) image.close();
    },
  };
}
