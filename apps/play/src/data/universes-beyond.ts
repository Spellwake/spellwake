/**
 * Canonical Universes Beyond set & sealed-product detector used across
 * Supply, Packs, and Market sealed listings.
 *
 * Covers every official Universes Beyond set code synced in Spellwake's
 * Postgres catalogue (`app.printing.is_universes_beyond`) plus franchise name
 * fallbacks for UB Secret Lair drops and newly announced UB releases.
 */

const UNIVERSES_BEYOND_SET_CODES = new Set([
  "40K", // Warhammer 40,000 Commander
  "ACR", // Assassin's Creed
  "BOT", // Transformers
  "FCA", // Final Fantasy: Through the Ages
  "FIC", // Final Fantasy Commander
  "FIN", // Final Fantasy
  "HOB", // The Hobbit
  "HOC", // The Hobbit Eternal
  "LMAR", // Marvel Legends Series Inserts
  "LTC", // Tales of Middle-earth Commander
  "LTR", // The Lord of the Rings: Tales of Middle-earth
  "MAR", // Marvel Universe
  "MDC", // Darkhold Destiny Commander
  "MDD", // Marvel: Darkhold Destiny
  "MSC", // Marvel Super Heroes Commander
  "MSH", // Marvel Super Heroes
  "PFIN", // Final Fantasy Promos
  "PIP", // Fallout
  "PLTC", // Tales of Middle-earth Deluxe Commander Kit
  "PLTR", // Tales of Middle-earth Promos
  "PSPM", // Marvel's Spider-Man Promos
  "PSS5", // FIN Standard Showdown
  "PTLA", // Avatar: The Last Airbender Promos
  "PZA", // Teenage Mutant Ninja Turtles Source Material
  "REX", // Jurassic World Collection
  "RFIN", // Final Fantasy Regional Promos
  "SDS", // Stardates (Star Trek)
  "SPE", // Marvel's Spider-Man Eternal
  "SPM", // Marvel's Spider-Man
  "TLA", // Avatar: The Last Airbender
  "TLE", // Avatar: The Last Airbender Eternal
  "TMC", // Teenage Mutant Ninja Turtles Eternal
  "TMT", // Teenage Mutant Ninja Turtles
  "TRC", // Star Trek Commander
  "TRK", // Star Trek
  "WHO", // Doctor Who
]);

const UNIVERSES_BEYOND_NAME_PATTERNS: readonly RegExp[] = [
  /\buniverses beyond\b/i,
  /\bfinal fantasy\b/i,
  /\blord of the rings\b/i,
  /\btales of middle-earth\b/i,
  /\bthe hobbit\b/i,
  /\bdoctor who\b/i,
  /\bfallout\b/i,
  /\bwarhammer 40,?000\b/i,
  /\bassassin'?s creed\b/i,
  /\bmarvel\b/i,
  /\bspider-man\b/i,
  /\bdarkhold destiny\b/i,
  /\bavatar:?\s+the last airbender\b/i,
  /\bteenage mutant ninja turtles\b/i,
  /\bstar trek\b/i,
  /\bjurassic world\b/i,
  /\btransformers\b/i,
  /\bstranger things\b/i,
  /\bwalking dead\b/i,
  /\bstreet fighter\b/i,
  /\bfortnite\b/i,
  /\bprincess bride\b/i,
  /\bhatsune miku\b/i,
  /\bmonty python\b/i,
  /\bspongebob\b/i,
  /\bdeadpool\b/i,
  /\bwolverine\b/i,
  /\biron man\b/i,
  /\bcaptain america\b/i,
  /\bblack panther\b/i,
  /\bghostbusters\b/i,
  /\bchucky\b/i,
  /\btomb raider\b/i,
  /\bmy little pony\b/i,
  /\bmonster hunter\b/i,
  /\bsonic the hedgehog\b/i,
  /\bgodzilla\b/i,
];

/**
 * Determine whether a Magic set or sealed product belongs to Universes Beyond.
 * Prefers an explicit `isUniversesBeyond` flag when provided by the server.
 */
export function isUniversesBeyondSet(entry: {
  code?: string | null | undefined;
  name?: string | null | undefined;
  product?: string | null | undefined;
  isUniversesBeyond?: boolean | null | undefined;
}): boolean {
  if (typeof entry.isUniversesBeyond === "boolean") {
    return entry.isUniversesBeyond;
  }
  const code = entry.code?.trim().toUpperCase();
  if (code && UNIVERSES_BEYOND_SET_CODES.has(code)) {
    return true;
  }
  const text = [entry.name ?? "", entry.product ?? ""].join(" ").trim();
  if (!text) return false;
  return UNIVERSES_BEYOND_NAME_PATTERNS.some((pattern) => pattern.test(text));
}
