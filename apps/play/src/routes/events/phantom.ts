import { z } from "zod";
import { toArtCropUrl } from "../../data/scryfall-images";
import type { EventCard, LimitedColor } from "./event-types";
import type { TableParticipantPreview } from "./tables-types";

// Both registration RPCs accept two decimal digits per added land.
export const MAX_BASIC_COPIES = 99;

export function canAddBasic(destination: string, betweenRounds: boolean) {
  return destination === "main" || (betweenRounds && destination === "sideboard");
}

export function viewerSubmittedDeck(
  participants: readonly Pick<TableParticipantPreview, "accountId" | "isSelf" | "deckSubmitted">[],
  accountId: string | undefined,
) {
  return Boolean(accountId && participants.some((seat) =>
    seat.deckSubmitted && (seat.accountId ? seat.accountId === accountId : seat.isSelf),
  ));
}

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
  packCount: z.number().int().positive().nullish(),
  pickNumber: z.number().nullable(),
  picksRequired: z.number().int().min(0).max(2).optional(),
  burnRequired: z.boolean().default(false),
  pack: z.array(card).transform((rows) => rows.flatMap(copies)),
  pool: z.array(card).transform((rows) => rows.flatMap(copies)),
  label: z.string(),
}).transform((view) => ({
  ...view,
  // A deployment can still have a cached ordinary one-pick response.
  picksRequired: view.picksRequired ?? Math.min(1, view.pack.length),
}));

export function phantomSeatView(value: unknown) {
  return seatView.safeParse(value).data;
}

type Pack = Pick<z.infer<typeof seatView>, "pack" | "picksRequired" | "burnRequired">;
export type DraftSelection = { itemIds: string[]; burnItemId?: string };

export function chooseDraftCard(
  pack: Pack,
  selection: DraftSelection,
  id: string,
  markBurn = false,
): DraftSelection {
  if (!pack.picksRequired || !pack.pack.some((c) => c.id === id)) return selection;
  const { itemIds, burnItemId } = selection;
  if (burnItemId === id) return { itemIds };
  if (markBurn && pack.burnRequired) {
    return { itemIds: itemIds.filter((pick) => pick !== id), burnItemId: id };
  }
  if (itemIds.includes(id)) {
    return { ...selection, itemIds: itemIds.filter((pick) => pick !== id) };
  }
  if (itemIds.length === pack.picksRequired && pack.burnRequired) {
    return { itemIds, burnItemId: id };
  }
  return { ...selection, itemIds: [...itemIds, id].slice(-pack.picksRequired) };
}

export function completeDraftPick(pack: Pack, { itemIds, burnItemId }: DraftSelection): boolean {
  if (!pack.picksRequired || itemIds.length !== pack.picksRequired ||
      pack.burnRequired !== Boolean(burnItemId)) return false;
  const selected = burnItemId ? [...itemIds, burnItemId] : itemIds;
  return new Set(selected).size === selected.length &&
    selected.every((id) => pack.pack.some((c) => c.id === id));
}

// History can preserve sideboard preferences, never the cards or proof of ownership.
export function partitionLimitedPool(pool: EventCard[], state: unknown) {
  const ids = z.object({ draftSideIds: z.array(z.string()) }).safeParse(state).data?.draftSideIds;
  const side = new Set(ids);
  return {
    mainboard: pool.filter((c) => !side.has(c.id)),
    sideboard: pool.filter((c) => side.has(c.id)),
  };
}
