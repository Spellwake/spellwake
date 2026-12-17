import { z } from "zod";
import { toArtCropUrl } from "../../data/scryfall-images";
import type { EventCard, LimitedColor } from "./event-types";

const card = z.object({
  id: z.string().uuid(),
  name: z.string(),
  quantity: z.number().int().min(1).max(99),
  colors: z.array(z.string()),
  manaCost: z.string(),
  manaValue: z.number(),
  typeLine: z.string(),
  rarity: z.string(),
  faceUrl: z.string().nullish(),
});

function copies(row: z.infer<typeof card>): EventCard[] {
  const mono = row.colors[0] ?? "";
  const color: LimitedColor = row.typeLine.includes("Land") ? "L"
    : row.colors.length > 1 ? "M"
    : /^[WUBRG]$/.test(mono) ? mono as LimitedColor : "C";
  const rarity = row.rarity;
  const faceUrl = row.faceUrl ?? null;
  const artUrl = faceUrl ? (toArtCropUrl(faceUrl) ?? faceUrl) : null;
  return Array.from({ length: row.quantity }, (_, i) => ({
    id: i ? row.id + "/" + i : row.id,
    name: row.name,
    cost: Array.from(row.manaCost.matchAll(/\{([^}]+)\}/g), (m) => m[1]!),
    manaValue: row.manaValue,
    color,
    typeLine: row.typeLine,
    oracleText: "",
    rarity: rarity === "rare" || rarity === "mythic" || rarity === "uncommon" ? rarity : "common",
    faceUrl,
    artUrl,
  }));
}

const seatView = z.object({
  packId: z.string().uuid().nullable(),
  packNumber: z.number().nullable(),
  pickNumber: z.number().nullable(),
  pack: z.array(card).transform((rows) => rows.flatMap(copies)),
  pool: z.array(card).transform((rows) => rows.flatMap(copies)),
  label: z.string(),
});

export function phantomSeatView(value: unknown) {
  return seatView.safeParse(value).data;
}
