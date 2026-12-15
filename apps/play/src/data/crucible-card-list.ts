import type { CrucibleManifest } from "./crucible-manifest";

/** Match any active set, then exclude exact banned names across all printings. */
export function crucibleCardListUrl({
  activeSetCodes,
  banlist,
}: Pick<CrucibleManifest, "activeSetCodes" | "banlist">): string {
  const sets = activeSetCodes.map((code) => `set:${code}`).join(" or ");
  const bans = banlist.entries.map(
    ({ cardName }) =>
      `-!${JSON.stringify(cardName.trim().replaceAll("’", "'"))}`,
  );
  const params = new URLSearchParams({
    q: [`(${sets})`, ...bans].join(" "),
    unique: "cards",
  });
  return `https://scryfall.com/search?${params}`;
}
