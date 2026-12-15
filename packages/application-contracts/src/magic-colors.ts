import type { FoundationsHalfColor } from "./onboarding.ts";

/** Single-letter Magic: The Gathering color symbols in canonical WUBRG order. */
export const MAGIC_COLOR_WHEEL = ["W", "U", "B", "R", "G"] as const;
export type MagicColorSymbol = (typeof MAGIC_COLOR_WHEEL)[number];

export type MagicColorInput = MagicColorSymbol | FoundationsHalfColor;

const COLOR_TO_SYMBOL: Readonly<Record<string, MagicColorSymbol>> = {
  w: "W",
  white: "W",
  u: "U",
  blue: "U",
  b: "B",
  black: "B",
  r: "R",
  red: "R",
  g: "G",
  green: "G",
};

const SYMBOL_TO_HALF_COLOR: Readonly<
  Record<MagicColorSymbol, FoundationsHalfColor>
> = {
  W: "white",
  U: "blue",
  B: "black",
  R: "red",
  G: "green",
};

/**
 * Official Wizards of the Coast mana-pip color ordering keyed by WUBRG-sorted
 * canonical subset string.
 *
 * - 1 color: WUBRG
 * - 2 colors: shortest clockwise arc around the WUBRG wheel (WU, UB, BR, RG, GW; WB, UR, BG, RW, GU)
 * - 3 colors: shards (WUB, UBR, BRG, RGW, GWU) and modern wedges (WBG, URW, BGU, RWB, GUR)
 * - 4 colors: starting immediately clockwise after the omitted color
 * - 5 colors: WUBRG
 */
const CANONICAL_PIP_ORDER: Readonly<
  Record<string, readonly MagicColorSymbol[]>
> = {
  // 1-color
  W: ["W"],
  U: ["U"],
  B: ["B"],
  R: ["R"],
  G: ["G"],
  // 2-color allied
  WU: ["W", "U"],
  UB: ["U", "B"],
  BR: ["B", "R"],
  RG: ["R", "G"],
  WG: ["G", "W"],
  // 2-color enemy
  WB: ["W", "B"],
  UR: ["U", "R"],
  BG: ["B", "G"],
  WR: ["R", "W"],
  UG: ["G", "U"],
  // 3-color shards
  WUB: ["W", "U", "B"],
  UBR: ["U", "B", "R"],
  BRG: ["B", "R", "G"],
  WRG: ["R", "G", "W"],
  WUG: ["G", "W", "U"],
  // 3-color wedges (modern WotC pip order)
  WBG: ["W", "B", "G"],
  WUR: ["U", "R", "W"],
  UBG: ["B", "G", "U"],
  WBR: ["R", "W", "B"],
  URG: ["G", "U", "R"],
  // 4-color
  WUBR: ["W", "U", "B", "R"],
  UBRG: ["U", "B", "R", "G"],
  WBRG: ["B", "R", "G", "W"],
  WURG: ["R", "G", "W", "U"],
  WUBG: ["G", "W", "U", "B"],
  // 5-color
  WUBRG: ["W", "U", "B", "R", "G"],
};

/** Normalize a color letter (`"U"`) or color word (`"blue"`) into a canonical symbol. */
export function normalizeMagicColor(
  color: MagicColorInput | string,
): MagicColorSymbol | null {
  return COLOR_TO_SYMBOL[color.trim().toLowerCase()] ?? null;
}

/**
 * Sort any set of Magic: The Gathering colors into official Wizards of the Coast
 * mana-pip order (e.g. `["white", "green"]` -> `["G", "W"]`, `["blue", "black"]` -> `["U", "B"]`).
 */
export function sortMagicColors(
  colors: readonly (MagicColorInput | string)[],
): MagicColorSymbol[] {
  const present = new Set<MagicColorSymbol>();
  for (const raw of colors) {
    const sym = normalizeMagicColor(raw);
    if (sym) present.add(sym);
  }
  if (present.size === 0) return [];
  const wubrgKey = MAGIC_COLOR_WHEEL.filter((c) => present.has(c)).join("");
  const canonical = CANONICAL_PIP_ORDER[wubrgKey];
  return canonical ? [...canonical] : MAGIC_COLOR_WHEEL.filter((c) => present.has(c));
}

/** Convert a sorted symbol list back into `FoundationsHalfColor` names. */
export function sortFoundationsHalfColors(
  colors: readonly FoundationsHalfColor[],
): FoundationsHalfColor[] {
  return sortMagicColors(colors).map((sym) => SYMBOL_TO_HALF_COLOR[sym]);
}

/** Format a set of Magic colors as its canonical pip code (e.g. `"UB"`, `"GW"`, `"RW"`, `"GU"`). */
export function formatMagicColorCode(
  colors: readonly (MagicColorInput | string)[],
): string {
  return sortMagicColors(colors).join("");
}

/** Canonical starter deck name for any 2-color Foundations pair (e.g. `"UB Foundations"`). */
export function foundationsStarterDeckName(
  first: MagicColorInput,
  second: MagicColorInput,
): string {
  return `${formatMagicColorCode([first, second])} Foundations`;
}

/** Canonical starter deck name for any 2-color Crucible pair (e.g. `"UB Crucible"`). */
export function crucibleStarterDeckName(
  first: MagicColorInput,
  second: MagicColorInput,
): string {
  return `${formatMagicColorCode([first, second])} Crucible`;
}
