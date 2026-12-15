/** Standard Magic artwork. Other backs are rendered from their catalog specifications. */
export const MAGIC_CARD_BACK_URL =
  "https://backs.scryfall.io/normal/0/a/0aeebaf5-8c7d-4636-9e82-8c27447861f7.jpg";

/** Matches the free catalogue entry installed by the Magic card back migration. */
export const MAGIC_CARD_BACK_ID = "ffffffff-ffff-4fff-bfff-ffffffffffff";
/** Sleeves designed with a glossy, mirror, holographic, or rigid smooth shell (bypass matte grain). */
const SMOOTH_SLEEVE_IDS = new Set([
  "default-sleeve-midnight-gloss",
  "default-sleeve-charcoal-gloss",
  "store-sleeve-blood-red-orig-gloss",
  "store-sleeve-blood-ruby-lacquer",
  "store-sleeve-cathedral-stained",
  "store-sleeve-cathedral-rose",
  "store-sleeve-opaline-nacre",
  "store-sleeve-blood-ruby-mirror-gloss",
  "store-sleeve-prismatic-holo-film",
  "store-sleeve-clear-rigid-toploader",
  "patreon-03-mage-sleeve",
]);

/** Resolve whether an equipped sleeve uses textured matte micro-detail or a smooth gloss shell. */
export function resolveSleeveFinish(
  sleeveId: string | null | undefined,
): "matte" | "smooth" {
  if (!sleeveId) return "matte";
  if (SMOOTH_SLEEVE_IDS.has(sleeveId)) return "smooth";
  const lower = sleeveId.toLowerCase();
  if (
    lower.includes("gloss") ||
    lower.includes("smooth") ||
    lower.includes("mirror") ||
    lower.includes("holo-film") ||
    lower.includes("toploader")
  ) {
    return "smooth";
  }
  return "matte";
}
