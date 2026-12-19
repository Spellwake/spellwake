/** Shared by the synchronous card compositor and the match UI. */
export const cardTypes = [
  "creature", "instant", "sorcery", "artifact", "enchantment", "land", "planeswalker", "battle",
] as const;
export const keywordIcons = [
  "flying", "reach", "trample", "vigilance", "deathtouch", "lifelink", "first-strike",
  "double-strike", "haste", "flash", "hexproof", "ward", "indestructible", "defender", "menace", "toxic",
] as const;
export const counterIcons = ["shield", "stun", "lore", "charge", "time", "finality", "rad"] as const;
const names = [
  ...cardTypes, ...keywordIcons, ...counterIcons, "loyalty", "commander-dealt", "commander-taken",
] as const;
export type CardIconName = (typeof names)[number];
const digits = Array.from("012345678X+−"); // The 9 is the rotated 6.

interface Artwork {
  icons: Record<CardIconName, string>;
  numerals: Record<string, string>;
}

function hasPaths<K extends string>(value: unknown, keys: readonly K[]): value is Record<K, string> {
  if (!value || typeof value !== "object") return false;
  return keys.every((key) => {
    const path: unknown = Reflect.get(value, key);
    return typeof path === "string" && /^M[MLHVCSQTAZ0-9., -]+Z$/i.test(path);
  });
}

/** Validate the private package before any path enters generated SVG markup. */
export function parseCardIcons(input: unknown): Artwork {
  if (input && typeof input === "object" && "icons" in input && "numerals" in input &&
      hasPaths(input.icons, names) && hasPaths(input.numerals, digits)) {
    return { icons: input.icons, numerals: input.numerals };
  }
  throw new Error("Invalid card icon package");
}

declare const __SPELLWAKE_CARD_ICONS__: Artwork | null;
const artwork = typeof __SPELLWAKE_CARD_ICONS__ === "undefined" ? null : __SPELLWAKE_CARD_ICONS__;
export const cardIcons = artwork?.icons;

/** Cut a signed cost or a live count into the 80 × 64 plaque using even-odd fill.
 * Unsupported values remain visible as text at the call site. */
export function loyaltyPath(input: string, source = artwork): string | null {
  const value = input.trim().toUpperCase().replace("-", "−");
  if (!source || !/^[+−]?(?:[0-9]{1,2}|X)$/.test(value)) return null;
  const scale = value.length === 1 ? 1.52 : value.length === 2 ? 1.36 : 1.09;
  const start = 40 - 8 * scale * (value.length - 1);
  let path = source.icons.loyalty;
  for (const [index, symbol] of Array.from(value).entries()) {
    const glyph = source.numerals[symbol === "9" ? "6" : symbol];
    if (!glyph) return null;
    const factor = symbol === "9" ? -scale : scale;
    path += glyph.replace(/(-?[\d.]+) (-?[\d.]+)/g, (_, x: string, y: string) => {
      const left = start + index * 16 * scale + (Number(x) - 6) * factor;
      const top = 32 + (Number(y) - 9) * factor;
      return Number(left.toFixed(2)) + " " + Number(top.toFixed(2));
    });
  }
  return path;
}
