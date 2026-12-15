/**
 * Canonical Magic card symbol registry and runtime Scryfall SVG loader.
 *
 * No vector artwork is embedded in source; symbol graphics are loaded on demand
 * from Scryfall's public CDN (`https://svgs.scryfall.io/card-symbols/`).
 */

export const SCRYFALL_SYMBOL_BASE_URL = "https://svgs.scryfall.io/card-symbols";

/** Canonical Scryfall `{...}` token -> CDN SVG filename (84 standard card symbols). */
const SCRYFALL_SYMBOL_FILES: Readonly<Record<string, string>> = {
  "{0}": "0.svg",
  "{1}": "1.svg",
  "{2}": "2.svg",
  "{3}": "3.svg",
  "{4}": "4.svg",
  "{5}": "5.svg",
  "{6}": "6.svg",
  "{7}": "7.svg",
  "{8}": "8.svg",
  "{9}": "9.svg",
  "{10}": "10.svg",
  "{11}": "11.svg",
  "{12}": "12.svg",
  "{13}": "13.svg",
  "{14}": "14.svg",
  "{15}": "15.svg",
  "{16}": "16.svg",
  "{17}": "17.svg",
  "{18}": "18.svg",
  "{19}": "19.svg",
  "{20}": "20.svg",
  "{100}": "100.svg",
  "{1000000}": "1000000.svg",
  "{½}": "HALF.svg",
  "{∞}": "INFINITY.svg",
  "{2/B}": "2B.svg",
  "{2/G}": "2G.svg",
  "{2/R}": "2R.svg",
  "{2/U}": "2U.svg",
  "{2/W}": "2W.svg",
  "{A}": "A.svg",
  "{B}": "B.svg",
  "{B/G}": "BG.svg",
  "{B/G/P}": "BGP.svg",
  "{B/P}": "BP.svg",
  "{B/R}": "BR.svg",
  "{B/R/P}": "BRP.svg",
  "{C}": "C.svg",
  "{C/B}": "CB.svg",
  "{C/G}": "CG.svg",
  "{C/P}": "CP.svg",
  "{C/R}": "CR.svg",
  "{C/U}": "CU.svg",
  "{C/W}": "CW.svg",
  "{CHAOS}": "CHAOS.svg",
  "{D}": "D.svg",
  "{E}": "E.svg",
  "{G}": "G.svg",
  "{G/P}": "GP.svg",
  "{G/U}": "GU.svg",
  "{G/U/P}": "GUP.svg",
  "{G/W}": "GW.svg",
  "{G/W/P}": "GWP.svg",
  "{H}": "H.svg",
  "{HR}": "HR.svg",
  "{HW}": "HW.svg",
  "{L}": "L.svg",
  "{P}": "P.svg",
  "{PW}": "PW.svg",
  "{Q}": "Q.svg",
  "{R}": "R.svg",
  "{R/G}": "RG.svg",
  "{R/G/P}": "RGP.svg",
  "{R/P}": "RP.svg",
  "{R/W}": "RW.svg",
  "{R/W/P}": "RWP.svg",
  "{S}": "S.svg",
  "{T}": "T.svg",
  "{TK}": "TK.svg",
  "{U}": "U.svg",
  "{U/B}": "UB.svg",
  "{U/B/P}": "UBP.svg",
  "{U/P}": "UP.svg",
  "{U/R}": "UR.svg",
  "{U/R/P}": "URP.svg",
  "{W}": "W.svg",
  "{W/B}": "WB.svg",
  "{W/B/P}": "WBP.svg",
  "{W/P}": "WP.svg",
  "{W/U}": "WU.svg",
  "{W/U/P}": "WUP.svg",
  "{X}": "X.svg",
  "{Y}": "Y.svg",
  "{Z}": "Z.svg",
};

/** Canonical Scryfall `{...}` token -> live Scryfall SVG URL. */
export const SCRYFALL_SYMBOL_URLS: Readonly<Record<string, string>> = Object.freeze(
  Object.fromEntries(
    Object.entries(SCRYFALL_SYMBOL_FILES).map(([token, file]) => [
      token,
      `${SCRYFALL_SYMBOL_BASE_URL}/${file}`,
    ]),
  ),
);

const manaSymbolSvgCache = new Map<string, string>();
const manaSymbolInFlight = new Map<string, Promise<string | null>>();

/**
 * Normalizes any valid MTG symbol token (case-insensitive, with or without
 * braces, and accepting reversed hybrid / Phyrexian part orders like `{U/W}`,
 * `{P/W}`, `{W/2}`, `{W/C}`, or `{U/W/P}`) to its canonical Scryfall `{...}`
 * key, or `null` if unrecognized.
 */
export function normalizeManaSymbolToken(token: string): string | null {
  const bare = token.replace(/^\{|\}$/g, "").trim().toUpperCase();
  if (!bare) return null;

  if (bare === "1/2" || bare === "HALF" || bare === "½" || bare === "SYMBOL-13") {
    return "{½}";
  }
  if (bare === "INFINITY" || bare === "INF" || bare === "∞" || bare === "SYMBOL-36") {
    return "{∞}";
  }

  const direct = `{${bare}}`;
  if (SCRYFALL_SYMBOL_FILES[direct]) return direct;

  if (bare.includes("/")) {
    const parts = bare.split("/").map((p) => p.trim()).filter(Boolean);
    if (parts.length === 2) {
      const swapped = `{${parts[1]}/${parts[0]}}`;
      if (SCRYFALL_SYMBOL_FILES[swapped]) return swapped;
    } else if (parts.length === 3 && parts.includes("P")) {
      const colors = parts.filter((p) => p !== "P");
      if (colors.length === 2) {
        const first = `{${colors[0]}/${colors[1]}/P}`;
        if (SCRYFALL_SYMBOL_FILES[first]) return first;
        const second = `{${colors[1]}/${colors[0]}/P}`;
        if (SCRYFALL_SYMBOL_FILES[second]) return second;
      }
    }
  }

  return null;
}

/** Returns `true` when `token` resolves to a known canonical Scryfall card symbol. */
export function isKnownManaSymbolToken(token: string): boolean {
  return normalizeManaSymbolToken(token) !== null;
}

/** Returns the Scryfall CDN SVG URL for `token`, or `null` if unrecognized. */
export function manaSymbolUrl(token: string): string | null {
  const canonical = normalizeManaSymbolToken(token);
  return canonical ? (SCRYFALL_SYMBOL_URLS[canonical] ?? null) : null;
}

/**
 * Synchronously reads a previously fetched (or registered) raw SVG string for
 * `token` from the runtime cache. Call `preloadManaSymbols` before rendering to
 * populate the cache from Scryfall.
 */
export function lookupManaSymbolSvg(token: string): string | null {
  const canonical = normalizeManaSymbolToken(token);
  return canonical ? (manaSymbolSvgCache.get(canonical) ?? null) : null;
}

/** Registers a raw SVG string in the runtime symbol cache (primarily for tests). */
export function registerManaSymbolSvg(token: string, svgMarkup: string): void {
  const canonical = normalizeManaSymbolToken(token);
  if (canonical) {
    manaSymbolSvgCache.set(canonical, svgMarkup);
  }
}

/** Clears the runtime symbol SVG cache (primarily for tests). */
export function clearManaSymbolSvgCache(): void {
  manaSymbolSvgCache.clear();
  manaSymbolInFlight.clear();
}

/**
 * Returns an image URL for `token`: an inline `data:image/svg+xml` URL if the
 * SVG is already cached in memory, otherwise the live Scryfall CDN URL.
 */
export function manaSymbolDataUrl(token: string): string | null {
  const svg = lookupManaSymbolSvg(token);
  if (svg) {
    return "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
  }
  return manaSymbolUrl(token);
}

/** Extracts all unique canonical Scryfall `{...}` tokens referenced in `text`. */
export function extractManaSymbolTokens(text: string | null | undefined): string[] {
  if (!text) return [];
  const found = new Set<string>();
  const pattern = /\{[^{}]+\}/g;
  for (const match of text.matchAll(pattern)) {
    const canonical = normalizeManaSymbolToken(match[0]);
    if (canonical) found.add(canonical);
  }
  return Array.from(found);
}

/** Fetches and caches a single card symbol SVG from Scryfall's CDN. */
export function fetchManaSymbolSvg(token: string): Promise<string | null> {
  const canonical = normalizeManaSymbolToken(token);
  if (!canonical) return Promise.resolve(null);
  const cached = manaSymbolSvgCache.get(canonical);
  if (cached) return Promise.resolve(cached);
  const existing = manaSymbolInFlight.get(canonical);
  if (existing) return existing;
  const url = SCRYFALL_SYMBOL_URLS[canonical];
  if (!url || typeof fetch === "undefined") return Promise.resolve(null);

  const task = fetch(url)
    .then(async (response) => {
      if (!response.ok) return null;
      const text = (await response.text()).trim();
      if (!text.toLowerCase().includes("<svg")) return null;
      manaSymbolSvgCache.set(canonical, text);
      return text;
    })
    .catch(() => null)
    .finally(() => {
      manaSymbolInFlight.delete(canonical);
    });

  manaSymbolInFlight.set(canonical, task);
  return task;
}

/**
 * Ensures all recognized Scryfall symbols in `tokens` are fetched into the
 * runtime SVG cache. Resolves `true` if at least one new symbol was cached.
 */
export async function preloadManaSymbols(tokens: Iterable<string>): Promise<boolean> {
  const missing = new Set<string>();
  for (const raw of tokens) {
    const canonical = normalizeManaSymbolToken(raw);
    if (canonical && !manaSymbolSvgCache.has(canonical)) {
      missing.add(canonical);
    }
  }
  if (missing.size === 0) return false;
  const loaded = await Promise.all(Array.from(missing, (token) => fetchManaSymbolSvg(token)));
  return loaded.some((svg) => svg !== null);
}
