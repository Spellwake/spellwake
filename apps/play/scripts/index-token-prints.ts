/** Run with Bun and a Scryfall default-cards JSONL gzip export.
 * Only public printing IDs and matching keys are saved. Scans use the same
 * Scryfall CDN as all other match printings. */
import { createReadStream } from "node:fs";
import { createGunzip } from "node:zlib";
import { createInterface } from "node:readline";
import { tokenKey } from "../src/data/token-key";

const input = process.argv[2];
if (!input) throw Error("Pass a default-cards.jsonl.gz export");
const rows = createInterface({ input: createReadStream(input).pipe(createGunzip()) });
const entries = new Map<string, { id: string; rank: string }>();
const planar = new Map<string, { id: string; rank: string }>();
for await (const line of rows) {
  if (!line.includes('"token"') && !line.includes('"planar"')) continue;
  const card = JSON.parse(line);
  if (card.lang !== "en" || card.digital ||
      !card.image_uris?.normal || !card.games?.includes("paper") ||
      !["highres_scan", "lowres"].includes(card.image_status)) continue;
  // A shared planar deck has no collection printing IDs. Prefer a high-resolution,
  // non-promo printing of each plane or phenomenon, with stable tie breaking.
  if (card.layout === "planar" && /^(Plane|Phenomenon)\b/i.test(card.type_line)) {
    const key = card.name.trim().toLowerCase();
    const rank = [card.image_status === "highres_scan" ? 0 : 1, card.promo ? 1 : 0, card.id].join(":");
    const previous = planar.get(key);
    if (!previous || rank < previous.rank) planar.set(key, { rank, id: card.id });
    continue;
  }
  if (card.layout !== "token") continue;
  const key = tokenKey(card.name, card.type_line, card.colors ?? [], card.power ?? null, card.toughness ?? null);
  // Prefer plain templates to variants with extra rules, then full scans
  // and standard token sets. Break ties deterministically by printing ID.
  const rank = [card.oracle_text ? 1 : 0, card.image_status === "highres_scan" ? 0 : 1,
    card.set_type === "token" ? 0 : 1, card.id].join(":");
  const previous = entries.get(key);
  if (!previous || rank < previous.rank) entries.set(key, { rank, id: card.id });
}
if (!entries.size) throw Error("No token scans found");
const index = Object.fromEntries([...entries.keys()].sort().map(k => [k, entries.get(k)!.id]));
await Bun.write(new URL("../src/data/token-prints.json", import.meta.url), JSON.stringify(index, null, 2) + "\n");
console.log(`Indexed ${entries.size} token faces`);
if (!planar.size) throw Error("No planar scans found");
const planes = Object.fromEntries([...planar.keys()].sort().map(k => [k, planar.get(k)!.id]));
await Bun.write(new URL("../src/data/planar-prints.json", import.meta.url), JSON.stringify(planes, null, 2) + "\n");
console.log(`Indexed ${planar.size} planar faces`);
