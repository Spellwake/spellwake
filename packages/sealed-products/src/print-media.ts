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
  "Preconstructed Deck",
  "Draft Pack",
  "Collector Tin",
  "Deck Builder's Toolkit",
  "Deck Display",
  "Secret Lair Bundle",
  "Tournament Pack",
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
export function cleanDeckLabel(label: string, fallback: string): string {
  const cleaned = label
    .trim()
    .replace(
      /^(?:(?:60-card|100-card)\s+)?(?:commander|planeswalker|starter|welcome|theme|event|challenger|intro|brawl)?\s*decks?\s*[:–-]?\s*/i,
      "",
    )
    .replace(/\s+minimal packaging$/i, "")
    .trim();
  return cleaned || fallback;
}

export function cleanSecretLairTitle(
  setName: string,
  label: string,
): { title: string; subtitle: string } {
  const rawLabel = label.trim();
  const isGenericSldSet = /^secret lair(?:\s+drop)?$/i.test(setName.trim());
  const isBundle = /\bbundle\b/i.test(rawLabel);
  if (
    isGenericSldSet &&
    rawLabel &&
    !/^secret lair(?:\s+(?:drop|bundle))?$/i.test(rawLabel)
  ) {
    const cleaned = rawLabel
      .replace(/^secret lair(?:\s+(?:drop|bundle|promo))?\s*(?:x\s*)?/i, "")
      .replace(
        /\s+(?:rainbow\s+foil|non\s*foil|foil(?:\s+edition)?|everything\s+bundle|bundle)$/i,
        "",
      )
      .trim();
    return {
      title: cleaned || rawLabel,
      subtitle: isBundle ? "Secret Lair Bundle" : "Drop Series",
    };
  }
  return {
    title: setName,
    subtitle: isBundle ? "Secret Lair Bundle" : "Drop Series",
  };
}

export function panelCopy(
  i: number,
  skin: SealedProductSkin,
  edition?: PrintEdition,
) {
  const sku = edition?.sku;
  const label = skin.retailBadgeOverride?.trim() || "";
  const rawName = edition?.title ?? skin.title;
  const secretLair =
    i === 21 || (i === 9 && !edition)
      ? cleanSecretLairTitle(
          rawName,
          i === 21 ? label.replace(/^bundle\s+/i, "") : label,
        )
      : null;
  const name = secretLair ? secretLair.title : rawName;
  const qty =
    sku?.quantity ??
    (i === 20
      ? Number(label.match(/\bset of (\d+)\b/i)?.[1]) || skin.packCount
      : undefined) ??
    ([2, 3, 4, 5, 10, 15].includes(i) ? skin.packCount : undefined) ??
    [1, 1, 6, 36, 12, 9, 1, 1, 2, 1, 3, 1, 4, 1, 5, 6, 1, 3, 2, 4, 6][i] ??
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
  const inferredPrereleaseKind =
    i === 2 && !edition
      ? /3[-\s]?booster|draft pack/i.test(label)
        ? "3-Booster Draft Pack"
        : /\bmultipack\b/i.test(label)
          ? "Multipack"
          : /\bblister\b/i.test(label)
            ? "Blister Pack"
            : "Prerelease"
      : null;
  const inferredBundleKind =
    i === 5 && !edition
      ? /deck builder(?:'s|s)?\s*(?:toolkit|box)|\btoolkit\b/i.test(label)
        ? "Deck Builder's Toolkit"
        : /\bfinish line\b/i.test(label)
          ? "Finish Line Bundle"
          : /\bgift bundle\b/i.test(label)
            ? "Gift Bundle"
            : /\bgift box\b/i.test(label)
              ? "Gift Box"
              : /\bgift pack\b/i.test(label)
                ? "Gift Pack"
                : /\bfat pack\b/i.test(label)
                  ? "Fat Pack"
                  : "Bundle"
      : null;
  const inferredTomeKind =
    i === 11 && !edition
      ? /from the vault/i.test(`${rawName} ${label}`)
        ? "From the Vault"
        : "Signature Spellbook"
      : null;
  const inferredDeckKind =
    (i === 13 || i === 16) && !edition
      ? /\bwelcome deck\b/i.test(label)
        ? "Welcome Deck"
        : /\btheme deck\b/i.test(label)
          ? "Theme Deck"
          : /\bevent deck\b/i.test(label)
            ? "Event Deck"
            : /\bchallenger deck\b/i.test(label)
              ? "Challenger Deck"
              : i === 13
                ? "Starter Deck"
                : null
      : null;
  const kind =
    i === 1
      ? (theme + " Theme Booster").trim()
      : i === 21 || i === 22
        ? labels[i]!
        : (secretLair?.subtitle ??
          inferredPrereleaseKind ??
          inferredBundleKind ??
          inferredTomeKind ??
          inferredDeckKind ??
          (edition && i < 16 ? labels[i]! : label || labels[i]!));
  const deckName = sku?.decks[0] ?? cleanDeckLabel(label, name);
  const cardCount = i === 22 ? 75 : sku?.cardCount;
  const count =
    skin.contentsLineOverride ||
    (cardCount
      ? cardCount + " cards"
      : i === 1
        ? "35 cards"
        : i === 6
          ? "100 cards"
          : "");
  const packs = qty + " " + packType + (qty === 1 ? "" : "s");
  const contents =
    skin.contentsLineOverride ||
    (i === 22
      ? count
      : i === 16 || i === 20 || i === 21
        ? kind
        : i === 15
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
