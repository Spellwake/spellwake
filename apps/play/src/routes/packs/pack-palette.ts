import { inferPackTier, type PackPrint } from "@spellwake/booster-pack";
import { stripLeadingSetName } from "../../data/sealed-product-name";

/**
 * Wrapper colours. A set always gets the same one, from an FNV-1a hash of its
 * name; the order puts the approved walkthrough's four sets in its colours.
 * The 2D wrapper and the 3D opening print from the same palette.
 */
const PALETTES = [
  { hue: "#4f8a3c", deep: "#122612", glow: "#d8f0a080" },
  { hue: "#b07a2c", deep: "#2c1806", glow: "#ffd98a80" },
  { hue: "#7a4fb8", deep: "#21123f", glow: "#c9a8ff80" },
  { hue: "#a3343c", deep: "#2a0a10", glow: "#ff9a8a80" },
  { hue: "#2f8a86", deep: "#08221f", glow: "#9ef0e080" },
  { hue: "#a8456f", deep: "#2a0c1c", glow: "#ffb0d080" },
  { hue: "#355fae", deep: "#0d1838", glow: "#9cc0ff80" },
] as const;

export type WrapperPalette = (typeof PALETTES)[number];

/** Verified official Scryfall key art crops per set for Pack Architecture v3 full-bleed foil wrappers. */
const SET_KEY_ART: Readonly<Record<string, string>> = {
  fdn: "https://cards.scryfall.io/art_crop/front/7/a/7a69a618-d588-4745-8ede-0ff0a9f356f1.jpg?1783909092",
  "fdn:collector":
    "https://cards.scryfall.io/art_crop/front/c/b/cb28d217-795e-4320-a032-cd713f7ecc8a.jpg?1783909073",
  mh3: "https://cards.scryfall.io/art_crop/front/b/9/b914bfd9-5be3-4459-a68a-9b3ea2747bbc.jpg?1783911308",
  blb: "https://cards.scryfall.io/art_crop/front/b/e/be6627fd-729d-44f2-b6bf-5299f49d1e3d.jpg?1783910794",
  dsk: "https://cards.scryfall.io/art_crop/front/7/7/7740ff55-67bb-409e-90f7-2c2c8b8c770a.jpg?1783909475",
  "2xm":
    "https://cards.scryfall.io/art_crop/front/d/0/d0d33d52-3d28-4635-b985-51e126289259.jpg?1783930136",
  dmr: "https://cards.scryfall.io/art_crop/front/8/9/89f612d6-7c59-4a7b-a87d-45f789e88ba5.jpg?1789015964",
  isd: "https://cards.scryfall.io/art_crop/front/e/f/efbb7256-9337-4183-8bda-a419f3f2c501.jpg?1783907977",
  ktk: "https://cards.scryfall.io/art_crop/front/9/0/9011126a-20bd-4c86-a63b-1691f79ac247.jpg?1783939053",
  khm: "https://cards.scryfall.io/art_crop/front/9/2/92613468-205e-488b-930d-11908477e9f8.jpg?1783928202",
  eld: "https://cards.scryfall.io/art_crop/front/3/4/3462a3d0-5552-49fa-9eb7-100960c55891.jpg?1791803810",
  thb: "https://cards.scryfall.io/art_crop/front/a/0/a0b6a71e-56cb-4d25-8f2b-7a4f1b60900d.jpg?1783931516",
  bro: "https://cards.scryfall.io/art_crop/front/8/a/8aefe8bd-216a-4ec1-9362-3f9dbf7fd083.jpg?1783920024",
};

const NAME_TO_CODE: Readonly<Record<string, string>> = {
  foundations: "fdn",
  "modern horizons 3": "mh3",
  bloomburrow: "blb",
  duskmourn: "dsk",
  "duskmourn: house of horror": "dsk",
  "double masters": "2xm",
  "dominaria remastered": "dmr",
  innistrad: "isd",
  "khans of tarkir": "ktk",
  kaldheim: "khm",
  "throne of eldraine": "eld",
  "theros beyond death": "thb",
  "the brothers' war": "bro",
  "the brothers’ war": "bro",
};

export function setKeyArt(
  setCode: string | null | undefined,
  setName: string,
  tier?: string,
): string | null {
  const resolvedCode =
    setCode?.toLowerCase() ??
    (() => {
      const normalized = setName.trim().toLowerCase();
      if (NAME_TO_CODE[normalized]) return NAME_TO_CODE[normalized];
      for (const [name, candidate] of Object.entries(NAME_TO_CODE)) {
        if (normalized.startsWith(name)) return candidate;
      }
      return undefined;
    })();
  if (!resolvedCode) return null;
  if (tier) {
    const tiered = SET_KEY_ART[`${resolvedCode}:${tier}`];
    if (tiered) return tiered;
  }
  return SET_KEY_ART[resolvedCode] ?? null;
}

export function paletteFor(name: string): WrapperPalette {
  let hash = 0x811c9dc5;
  for (let index = 0; index < name.length; index += 1) {
    hash ^= name.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return PALETTES[hash % PALETTES.length] ?? PALETTES[0];
}

/** The product kind under the set's name: "Foundations Play Booster" -> "Play Booster". */
export function productKind(setName: string, product: string): string {
  return stripLeadingSetName(setName, product);
}

/** Everything printed on a set's Pack Architecture v3 wrapper: colours, name, kind, key art, and official symbol. */
export function packPrint(
  setName: string,
  product: string,
  symbolUrl: string | null,
  artUrl?: string | null,
  setCode?: string | null,
): PackPrint {
  const kind = productKind(setName, product);
  const tier = setCode?.toLowerCase() === "3ed" ? "vintage" : inferPackTier(kind);
  return {
    setName,
    kind,
    ...(setCode ? { setCode } : {}),
    tier,
    palette: paletteFor(setName),
    symbolUrl,
    artUrl: artUrl ?? setKeyArt(setCode, setName, tier),
    serif: 'Cinzel, Georgia, "Times New Roman", serif',
  };
}
